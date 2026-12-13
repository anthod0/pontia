pub(crate) mod auth;
#[cfg(test)]
mod bot_tests;
pub(crate) mod install;
mod quota;
mod settings;
mod steering;
mod tools;

use crate::vendor::Workspace;
use crate::{AcpAgentDefinition, AcpLaunch, RestrictedExecution, vendor::VendorHooks};
use agent_client_protocol::v1::schema::Meta;
use pontia_agent_control::{
    ClientControlStore,
    client_contract::{LaunchFile, install_launch_file},
};
use pontia_core::SessionMode;
use pontia_core::client_capabilities::AgentClientCapabilities;
use serde_json::json;
use std::collections::BTreeMap;
use std::{fs, io, os::unix::fs::symlink, path::Path};

const VERSION_PREFIX: &str = "";

pub(super) fn vendor() -> super::AcpVendor {
    super::AcpVendor {
        id: "antigravity",
        definition,
        hooks: hooks(),
    }
}

fn definition() -> AcpAgentDefinition {
    AcpAgentDefinition {
        name: "Antigravity".into(),
        launch: AcpLaunch {
            command: "agy".into(),
            args: vec!["acp".into()],
            env: BTreeMap::new(),
        },
        new_session_instructions_meta_key: None,
        capabilities: AgentClientCapabilities {
            manual_compaction: false,
            compaction_events: false,
            compaction_history: false,
            ..crate::ACP_MAX_CAPABILITIES
        },
        compaction: None,
        interjection: None,
        restricted_execution: Some(&RestrictedExecution::Antigravity),
    }
}

fn hooks() -> VendorHooks {
    VendorHooks {
        prompt_meta: Some(&PROMPT),
        prompt_steering: Some(|peer, state, target, turn, input| {
            Box::pin(steering::send(peer, state, target, turn, input))
        }),
        unpositioned_tools: true,
        tools: tools::schema(),
        models: crate::vendor::ModelProbe {
            capability: "antigravity",
            rotate: true,
            enrich: |catalog, _| settings::resolve_label(catalog),
            ..Default::default()
        },
        auth: Some(&auth::AUTH),
        version_prefix: Some(VERSION_PREFIX),
        installer: Some(install::installer),
        quota: Some(|command, _, timeout| Box::pin(quota::query(command, timeout))),
        write_settings: Some(|launch, model, effort, cwd| {
            Box::pin(settings::write(launch, model, effort, cwd))
        }),
        ..Default::default()
    }
}

pub(super) const WORKSPACE: Workspace = Workspace {
    files: FILES,
    configure: Some(configure_launch),
    ..Workspace::EMPTY
};
const FILES: &[LaunchFile] = &[LaunchFile {
    path: ".agents/agents/pontia-restricted.md",
    contents: "---
name: pontia-restricted
description: Pontia restricted Session
tools: [read_file, run_command]
inheritMcp: false
inheritCustomizations: false
mainAgent: true
subagent: false
---
",
}];

fn configure_launch(
    store: &ClientControlStore,
    home: &Path,
    cwd: &Path,
    mode: SessionMode,
    launch: &mut AcpLaunch,
) -> pontia_core::Result<()> {
    if mode == SessionMode::Bot {
        store.require_managed_launch_directory(cwd)?;
        install_bot_files(cwd)?;
    }
    if matches!(mode, SessionMode::Restricted | SessionMode::Bot) {
        let data = home.join("clients/antigravity");
        fs::create_dir_all(&data)?;
        if let Some(user_home) = std::env::home_dir() {
            link_default_token(&data, &user_home)?;
        }
        launch.args.extend([
            "--gemini-dir".into(),
            data.to_string_lossy().into_owned(),
            "--agent".into(),
            if mode == SessionMode::Bot {
                "pontia-bot"
            } else {
                "pontia-restricted"
            }
            .into(),
        ]);
        if mode == SessionMode::Restricted {
            launch
                .args
                .push("--include-default-customizations=false".into());
        }
    }
    if mode.bypasses_approvals() {
        launch.args.push("--dangerously-skip-permissions".into());
    }
    Ok(())
}

fn install_bot_files(cwd: &Path) -> pontia_core::Result<()> {
    const SCRIPT: &str = ".agents/pontia-check-files.py";
    let path = cwd.canonicalize()?.join(SCRIPT);
    let path = path
        .to_str()
        .ok_or_else(|| pontia_core::Error::Domain("Bot hook path must be UTF-8".into()))?;
    let command = format!(
        "python3 -I '{}' || printf '%s\\n' '{{\"decision\":\"deny\",\"reason\":\"Bot hook unavailable\"}}'",
        path.replace('\'', "'\\''")
    );
    let hooks = include_str!("antigravity/bot-hooks.json")
        .replace("\"PONTIA_HOOK_COMMAND\"", &serde_json::to_string(&command)?);
    install_launch_file(
        cwd,
        SCRIPT,
        concat!(
            include_str!("bot-write-path.py"),
            include_str!("antigravity/check-files.py")
        )
        .as_bytes(),
    )?;
    install_launch_file(cwd, ".agents/hooks.json", hooks.as_bytes())?;
    install_launch_file(
        cwd,
        ".agents/agents/pontia-bot.md",
        include_bytes!("antigravity/pontia-bot.md"),
    )
}

fn link_default_token(data: &Path, user_home: &Path) -> io::Result<()> {
    const TOKEN: &str = "antigravity-cli/antigravity-oauth-token";
    let token = data.join(TOKEN);
    if token.try_exists()? {
        return Ok(());
    }
    let source = user_home.join(".gemini").join(TOKEN);
    match fs::metadata(&source) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }

    fs::create_dir_all(token.parent().unwrap())?;
    // agy 1.5.15 refreshes this file in place, preserving the link. Concurrent
    // refreshes by the TUI and restricted sessions have no cross-process lock.
    match symlink(source, token) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

const APPEND: &str = "antigravity.systemPrompt.append";
pub(super) const PROMPT: crate::vendor::PromptMeta = crate::vendor::PromptMeta {
    key: APPEND,
    supported: |meta| {
        meta.get("antigravity")
            .is_some_and(|caps| caps["systemPrompt"]["append"] == true)
    },
    encode: |text| {
        Meta::from_iter([(
            "antigravity".into(),
            json!({"systemPrompt":{"append":text}}),
        )])
    },
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_only_the_default_token() {
        let root = tempfile::tempdir().unwrap();
        let cli = root.path().join(".gemini/antigravity-cli");
        fs::create_dir_all(&cli).unwrap();
        let source = cli.join("antigravity-oauth-token");
        fs::write(&source, "token").unwrap();
        fs::write(cli.join("settings.json"), "{}").unwrap();
        let data = root.path().join("restricted");

        link_default_token(&data, root.path()).unwrap();

        let restricted_cli = data.join("antigravity-cli");
        assert!(!data.is_symlink());
        assert!(!restricted_cli.is_symlink());
        assert_eq!(
            fs::read_link(restricted_cli.join("antigravity-oauth-token")).unwrap(),
            source
        );
        assert!(!restricted_cli.join("settings.json").exists());
    }

    #[test]
    fn preserves_independent_credentials_and_existing_links() {
        let root = tempfile::tempdir().unwrap();
        let cli = root.path().join(".gemini/antigravity-cli");
        fs::create_dir_all(&cli).unwrap();
        fs::write(cli.join("antigravity-oauth-token"), "default").unwrap();
        let other = root.path().join("other-token");
        fs::write(&other, "other").unwrap();

        for (directory, linked) in [("independent", false), ("linked", true)] {
            let data = root.path().join(directory);
            let restricted_cli = data.join("antigravity-cli");
            fs::create_dir_all(&restricted_cli).unwrap();
            let token = restricted_cli.join("antigravity-oauth-token");
            if linked {
                symlink(&other, &token).unwrap();
            } else {
                fs::write(&token, "other").unwrap();
            }

            link_default_token(&data, root.path()).unwrap();

            assert_eq!(token.is_symlink(), linked);
            assert_eq!(fs::read_to_string(token).unwrap(), "other");
        }
    }

    #[test]
    fn skips_a_missing_or_non_file_default_token() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("restricted");
        let token = data.join("antigravity-cli/antigravity-oauth-token");

        link_default_token(&data, root.path()).unwrap();
        assert!(!token.is_symlink());

        fs::create_dir_all(
            root.path()
                .join(".gemini/antigravity-cli/antigravity-oauth-token"),
        )
        .unwrap();
        link_default_token(&data, root.path()).unwrap();
        assert!(!token.is_symlink());
    }
}
