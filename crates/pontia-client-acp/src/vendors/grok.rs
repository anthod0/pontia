pub(crate) mod auth;
pub(super) mod compaction;
mod install;
mod interjection;
mod models;
mod quota;
mod settings;
#[cfg(test)]
mod tests;
mod tools;

use crate::{AcpAgentDefinition, AcpLaunch, InternalExecution, vendor::VendorHooks};
use crate::{AgentProfile, CompactionProtocol, InterjectionProtocol};
use pontia_agent_control::{ClientControlStore, client_contract::install_launch_file};
use pontia_core::{Error, Result};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) use interjection::Promotions;

const VERSION_PREFIX: &str = "grok ";

pub(super) fn vendor() -> super::AcpVendor {
    super::AcpVendor {
        id: "grok",
        definition,
        hooks: hooks(),
    }
}

// Probe before attaching the runtime. Each probe closes its native session and
// exits, so a failed refresh can be retried without replaying any session input.
pub(crate) async fn preflight(launch: &AcpLaunch, cwd: &Path, model: &str) -> Result<()> {
    let Some(home) = auth::grok_home(|key| {
        launch
            .env
            .get(key)
            .cloned()
            .or_else(|| std::env::var(key).ok())
    }) else {
        return Ok(());
    };
    let home = cwd.join(home);
    let mut delays = [500, 1000].into_iter();
    while auth::access_token(&home).is_some() {
        let mut command = tokio::process::Command::new(&launch.command);
        command
            .args(&launch.args)
            .envs(&launch.env)
            .current_dir(cwd);
        let catalog = crate::models::probe::list_command(command, cwd).await?;
        if catalog.models.is_empty() || catalog.models.iter().any(|entry| entry.id == model) {
            return Ok(());
        }
        let failure = match auth::access_token(&home) {
            Some(auth::AccessToken::ExpiredRefreshable) => {
                "Grok token refresh failed after 3 attempts. Check your connection and run `grok login` to sign in again."
            }
            Some(auth::AccessToken::Valid)
                if catalog
                    .models
                    .iter()
                    .all(|entry| matches!(entry.id.as_str(), "grok-4.6" | "grok-4.5")) =>
            {
                "Grok model catalog refresh timed out or remained incomplete after 3 attempts."
            }
            _ => return Err(Error::Domain(format!("ACP model is unavailable: {model}"))),
        };
        let Some(delay) = delays.next() else {
            return Err(Error::Unavailable(format!(
                "{failure} Model {model} is unavailable."
            )));
        };
        tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
    }
    Ok(())
}

fn definition() -> AcpAgentDefinition {
    AcpAgentDefinition {
        name: "Grok Build".into(),
        launch: AcpLaunch {
            command: "grok".into(),
            args: vec!["agent".into(), "stdio".into()],
            env: BTreeMap::new(),
        },
        new_session_instructions_meta_key: Some("rules".into()),
        capabilities: crate::ACP_MAX_CAPABILITIES,
        compaction: Some(CompactionProtocol::Grok),
        interjection: Some(&InterjectionProtocol {
            method: "_x.ai/interject",
            echo: "_x.ai/session/interjection",
            queue: "_x.ai/queue/changed",
            terminal: "_x.ai/session_notification",
            promoted_prefix: "interject-fallback-",
            interjection_marker: "/_meta/interjection",
            display_text: "/content/_meta/displayText",
            prompt_index: "/_meta/promptIndex",
        }),
        internal_execution: Some(&InternalExecution::AgentProfile(&GROK_MEMORY)),
    }
}

fn hooks() -> VendorHooks {
    VendorHooks {
        bot_profile: Some(&GROK_BOT),
        configure_bot: Some(|store, cwd, launch| Box::pin(configure_bot(store, cwd, launch))),
        trust_directory: Some(|launch, cwd| Box::pin(trust_directory(launch, cwd))),
        // Grok saves command grants in the project's permission.toml, leaving
        // allow_bash_execute false even when this ACP label suggests otherwise.
        permission_label: Some(|id, label| {
            if id == "always-allow" && label == "Yes, and don't ask again for bash commands" {
                "Yes, and remember this command for this project".into()
            } else {
                label
            }
        }),
        tools: tools::schema(),
        models: crate::vendor::ModelProbe {
            capability: "x.ai/capabilities",
            enrich: models::read_efforts,
            ..Default::default()
        },
        auth: Some(&auth::AUTH),
        version_prefix: Some(VERSION_PREFIX),
        installer: Some(install::installer),
        quota: Some(|mut command, args, timeout| {
            command.args(args);
            Box::pin(quota::query(command, timeout))
        }),
        write_settings: Some(|launch, model, effort, cwd| {
            Box::pin(settings::write(launch, model, effort, cwd))
        }),
        read_settings: Some(|launch, models, cwd| Box::pin(settings::read(launch, models, cwd))),
        ..Default::default()
    }
}

async fn configure_bot(
    store: &ClientControlStore,
    cwd: &Path,
    launch: &mut AcpLaunch,
) -> Result<()> {
    if cwd.canonicalize()? != cwd {
        return Err(Error::Domain(
            "Grok Bot launch directory no longer matches its binding".into(),
        ));
    }
    store.require_managed_launch_directory(cwd)?;
    GROK_BOT.configure_launch(launch);
    let command = install_bot_files(cwd)?;
    trust_directory(launch, cwd).await?;
    let report: Value =
        serde_json::from_slice(&inspect(launch, cwd, &["inspect", "--json"]).await?)?;
    verify_hook(&report, cwd, &command)
}

fn verify_hook(report: &Value, cwd: &Path, command: &str) -> Result<()> {
    let source = cwd.join(".grok/hooks");
    if report["projectTrusted"] != true
        || !report["hooks"].as_array().is_some_and(|hooks| {
            hooks.iter().any(|hook| {
                hook["event"] == "pre_tool_use"
                    && hook["hookType"] == "command"
                    && hook["matcher"] == Value::Null
                    && hook["target"] == command
                    && hook["source"]["type"] == "project"
                    && hook["source"]["path"].as_str().map(Path::new) == Some(source.as_path())
            })
        })
    {
        return Err(Error::Domain(
            "Grok did not load the trusted Bot PreToolUse hook".into(),
        ));
    }
    Ok(())
}

fn install_bot_files(cwd: &Path) -> Result<String> {
    const SCRIPT: &str = ".grok/check-files.py";
    let path = cwd.join(SCRIPT);
    let path = path
        .to_str()
        .ok_or_else(|| Error::Domain("Bot hook path must be UTF-8".into()))?;
    let command = format!(
        "python3 -I '{}' || printf '%s\\n' '{{\"decision\":\"deny\",\"reason\":\"Bot hook unavailable\"}}'",
        path.replace('\'', "'\\''")
    );
    let hooks = include_str!("grok/bot-files.json")
        .replace("\"PONTIA_HOOK_COMMAND\"", &serde_json::to_string(&command)?);
    install_launch_file(
        cwd,
        SCRIPT,
        concat!(
            include_str!("bot-write-path.py"),
            include_str!("grok/check-files.py")
        )
        .as_bytes(),
    )?;
    install_launch_file(cwd, ".grok/config.toml", include_bytes!("grok/config.toml"))?;
    install_launch_file(cwd, ".grok/hooks/bot-files.json", hooks.as_bytes())?;
    Ok(command)
}

async fn inspect(launch: &AcpLaunch, directory: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut command = tokio::process::Command::new(&launch.command);
    command
        .args(args)
        .current_dir(directory)
        .envs(&launch.env)
        .kill_on_drop(true);
    pontia_runtime::clear_session_environment(command.as_std_mut());
    let output = command.output().await?;
    if !output.status.success() {
        return Err(Error::Domain(format!(
            "Grok {} failed ({}): {}",
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output.stdout)
}

async fn trust_directory(launch: &AcpLaunch, directory: &Path) -> Result<()> {
    let report: Value =
        serde_json::from_slice(&inspect(launch, directory, &["inspect", "--json"]).await?)?;
    match report.get("projectRoot") {
        Some(Value::String(root)) if Path::new(root) != directory => {
            return Err(Error::Domain(format!(
                "Grok trusts the entire Git repository. Pass its root directory: {root}"
            )));
        }
        Some(Value::Null | Value::String(_)) => {}
        _ => {
            return Err(Error::Domain(
                "Grok inspect did not report its project root".into(),
            ));
        }
    }
    inspect(launch, directory, &["--trust", "inspect", "--json"]).await?;
    Ok(())
}

const GROK_MEMORY: AgentProfile = AgentProfile {
    profile_key: "agentProfile",
    profile_name: ("name", "pontia-memory"),
    profile_description: ("description", "Pontia Memory Session"),
    disabled_env_flags: &[
        "GROK_CLAUDE_MCPS_ENABLED",
        "GROK_CURSOR_MCPS_ENABLED",
        "GROK_MANAGED_MCPS_ENABLED",
        "GROK_MANAGED_MCP_GATEWAY_TOOLS_ENABLED",
    ],
    allow_key: "tools",
    allowed_tools: &["read_file", "run_terminal_cmd"],
    // Grok keeps the two MCP dispatch tools even with an explicit allowlist.
    deny_key: "disallowedTools",
    disabled_tools: &["search_tool", "use_tool"],
    discover_skills_key: "discoverSkills",
    yolo_key: "yoloMode",
    startup_model_key: "modelId",
    list_method: "_x.ai/models/list",
    catalog_path: "/result",
    agent_type_path: "/_meta/agentType",
    allowed_types: &["grok-build-plan"],
    info_method: "_x.ai/session/info",
    profile_path: "/result/agentName",
    model_path: "/result/model",
};

const GROK_BOT: AgentProfile = AgentProfile {
    profile_name: ("name", "pontia-bot"),
    profile_description: ("description", "Pontia Bot Session"),
    allowed_tools: &["read_file", "run_terminal_cmd", "search_replace"],
    ..GROK_MEMORY
};
