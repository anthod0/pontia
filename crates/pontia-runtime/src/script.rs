use std::{
    fs::OpenOptions,
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use pontia_core::error::{Error, Result};

use super::RuntimeStartRequest;

pub(super) struct RuntimePaths<'a> {
    pub(super) log_path: &'a Path,
}

pub(super) fn write_ephemeral_launch_script(
    pontia_home: &Path,
    runtime_paths: &RuntimePaths<'_>,
    request: &RuntimeStartRequest,
    launch_id: &str,
) -> Result<PathBuf> {
    let launch_dir = pontia_home.join("state/launch");
    std::fs::create_dir_all(&launch_dir)?;
    let path = launch_dir.join(format!("{launch_id}.sh"));
    write_launch_script(&path, pontia_home, runtime_paths, request, launch_id)?;
    let mut permissions = std::fs::metadata(&path)?.permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(&path, permissions)?;
    Ok(path)
}

pub(super) fn write_launch_script(
    path: &Path,
    pontia_home: &Path,
    runtime_paths: &RuntimePaths<'_>,
    request: &RuntimeStartRequest,
    launch_id: &str,
) -> Result<()> {
    let runtime_environment = render_runtime_environment(request)?;
    let command = request
        .start_command
        .as_deref()
        .ok_or_else(|| Error::Domain("tmux launch requires a command".into()))?;
    let log_setup = format!(
        "echo {} >> {}",
        shell_quote(&format!(
            "session={} launch={} pontia runtime started",
            request.session_id, launch_id
        )),
        shell_quote_path(runtime_paths.log_path)
    );
    let runtime_body = format!("exec sh -c {}\n", shell_quote(command));
    let session_environment = crate::SESSION_ENVIRONMENT_VARIABLES.join(" ");
    let content = format!(
        r#"#!/usr/bin/env sh
unset {session_environment}
export PONTIA_HOME={}
{}PONTIA_LAUNCH_SCRIPT=${{0:-}}
cleanup_pontia_launch_script() {{
  if [ -n "$PONTIA_LAUNCH_SCRIPT" ]; then
    rm -f "$PONTIA_LAUNCH_SCRIPT"
  fi
}}
trap cleanup_pontia_launch_script EXIT HUP INT TERM
{}
cleanup_pontia_launch_script
{}
"#,
        shell_quote(&pontia_home.display().to_string()),
        runtime_environment,
        log_setup,
        runtime_body,
    );
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o700)
        .open(path)?;
    file.write_all(content.as_bytes())?;
    Ok(())
}

fn render_runtime_environment(request: &RuntimeStartRequest) -> Result<String> {
    validate_runtime_environment(request)?;
    let mut rendered = String::new();
    for (name, value) in &request.environment {
        rendered.push_str(&format!("export {name}={}\n", shell_quote(value)));
    }
    Ok(rendered)
}

pub(super) fn validate_runtime_environment(request: &RuntimeStartRequest) -> Result<()> {
    for name in request.environment.keys() {
        let valid_name = name.bytes().enumerate().all(|(index, byte)| {
            byte == b'_' || byte.is_ascii_alphabetic() || (index > 0 && byte.is_ascii_digit())
        });
        if name.is_empty() || !valid_name || name == "PONTIA_HOME" {
            return Err(Error::Domain(format!(
                "invalid runtime environment variable name: {name}"
            )));
        }
    }
    Ok(())
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

pub(super) fn shell_quote_path(path: &Path) -> String {
    shell_quote(&path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_script_uses_exact_project_session_id() {
        let tempdir = tempfile::tempdir().expect("tempdir");
        let script_path = tempdir.path().join("launch.sh");
        let log_path = tempdir.path().join("runtime.log");
        let paths = RuntimePaths {
            log_path: &log_path,
        };
        let request = RuntimeStartRequest {
            reasoning_effort: None,
            launch_mode: Default::default(),
            mode: Default::default(),
            model: None,
            runtime_id: None,
            session_id: "sess_resume_1".to_string(),
            client_type: "pi".to_string(),
            workspace: Some(tempdir.path().display().to_string()),
            workspace_name: None,
            handle: None,
            start_command: Some("test-agent --approve --session-id sess_resume_1".into()),
            environment: [("CUSTOM_VAR".to_string(), "custom value".to_string())]
                .into_iter()
                .collect(),
        };

        write_launch_script(&script_path, tempdir.path(), &paths, &request, "launch_1")
            .expect("write script");

        let script = std::fs::read_to_string(script_path).expect("script");
        assert!(
            script.contains("test-agent --approve --session-id"),
            "script was:\n{script}"
        );
        assert!(script.contains("sess_resume_1"), "script was:\n{script}");
        assert!(script.contains("export PONTIA_HOME="));
        assert!(script.contains("export CUSTOM_VAR='custom value'"));
        let unset: Vec<_> = script
            .lines()
            .find_map(|line| line.strip_prefix("unset "))
            .unwrap()
            .split_whitespace()
            .collect();
        for name in [
            "PONTIA_SESSION_ID",
            "PONTIA_SESSION_TOKEN",
            "PONTIA_BOT_ID",
            "PONTIA_BOT_TOPIC_ID",
            "PONTIA_BOT_API_ADDR",
            "PONTIA_WORKFLOW_ID",
            "PONTIA_EXTERNAL_API_TOKEN",
        ] {
            assert!(unset.contains(&name));
        }
        for name in [
            "PONTIA_SESSION_ID",
            "PONTIA_CLIENT_TYPE",
            "PONTIA_RUNTIME_INSTANCE_ID",
            "PONTIA_WORKSPACE",
            "PONTIA_RUNTIME_LOG",
        ] {
            assert!(
                !script.contains(&format!("export {name}=")),
                "script unexpectedly exported {name}:\n{script}"
            );
        }
        assert!(
            script.contains("session=sess_resume_1 launch=launch_1"),
            "script was:\n{script}"
        );
    }

    #[test]
    fn runtime_script_prefers_explicit_start_command() {
        let tempdir = tempfile::tempdir().expect("tempdir");
        let paths = RuntimePaths {
            log_path: &tempdir.path().join("runtime.log"),
        };
        let request = RuntimeStartRequest {
            reasoning_effort: None,
            launch_mode: Default::default(),
            mode: Default::default(),
            model: None,
            runtime_id: None,
            session_id: "sess_explicit_start".to_string(),
            client_type: "pi".to_string(),
            workspace: Some(tempdir.path().display().to_string()),
            workspace_name: None,
            handle: None,
            start_command: Some("pi --resume-user-command".to_string()),
            environment: Default::default(),
        };
        let script_path = tempdir.path().join("launch.sh");

        write_launch_script(
            &script_path,
            tempdir.path(),
            &paths,
            &request,
            "launch_explicit",
        )
        .expect("write launch script");

        let content = std::fs::read_to_string(script_path).expect("launch script");
        assert!(content.contains("pi --resume-user-command"));
        assert!(!content.contains("--session-id sess_explicit_start"));
    }

    #[test]
    fn runtime_script_clears_inherited_bot_id_before_applying_session_environment() {
        let root = tempfile::tempdir().unwrap();
        let log_path = root.path().join("runtime.log");
        let paths = RuntimePaths {
            log_path: &log_path,
        };
        let script = root.path().join("launch.sh");
        for bot_id in [None, Some("current-bot")] {
            let environment: std::collections::BTreeMap<_, _> =
                bot_id.map(|id| ("PONTIA_BOT_ID", id)).into_iter().collect();
            let request = serde_json::from_value(serde_json::json!({
                "session_id": "session",
                "client_type": "pi",
                "start_command": r#"printf '%s' "${PONTIA_BOT_ID-unset}""#,
                "environment": environment,
            }))
            .unwrap();
            write_launch_script(&script, root.path(), &paths, &request, "launch").unwrap();
            let output = std::process::Command::new("sh")
                .arg(&script)
                .env("PONTIA_BOT_ID", "parent-bot")
                .output()
                .unwrap();
            assert!(output.status.success());
            assert_eq!(output.stdout, bot_id.unwrap_or("unset").as_bytes());
        }
    }
}
