use crate::{AcpLaunch, agents::GROK_BOT};
use pontia_agent_control::{ClientControlStore, client_contract::install_launch_file};
use pontia_core::{Error, Result};
use serde_json::Value;
use std::path::Path;

pub(crate) async fn configure_bot(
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
    let output = tokio::process::Command::new(&launch.command)
        .args(args)
        .current_dir(directory)
        .envs(&launch.env)
        .kill_on_drop(true)
        .output()
        .await?;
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

pub(crate) async fn trust_directory(launch: &AcpLaunch, directory: &Path) -> Result<()> {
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

#[cfg(test)]
mod tests;
