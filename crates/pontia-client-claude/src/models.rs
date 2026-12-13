use pontia_agent_control::client_contract::{ModelContext, client_command};
use std::{path::Path, process::Stdio, time::Duration};

use pontia_agent_control::agent_clients::AgentClientModels;
use pontia_core::{Error, Result};

pub(crate) fn settings_path(context: ModelContext<'_>) -> Result<std::path::PathBuf> {
    context
        .vars
        .get("CLAUDE_CONFIG_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            context
                .vars
                .get("HOME")
                .map(|home| Path::new(home).join(".claude"))
        })
        .map(|dir| dir.join("settings.json"))
        .ok_or_else(|| Error::Domain("Cannot locate Claude settings".into()))
}

pub(crate) async fn list(script: &Path, context: ModelContext<'_>) -> Result<AgentClientModels> {
    let operation = async {
        let output = client_command(
            context
                .vars
                .get("PONTIA_CLAUDE_NODE_PATH")
                .map_or("node", String::as_str),
            context.vars,
        )
        .arg(script)
        .arg("models")
        .current_dir(context.cwd())
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
        if !output.status.success() {
            return Err(Error::Unavailable(
                "Claude Code model listing failed".into(),
            ));
        }
        Ok(AgentClientModels {
            models: serde_json::from_slice(&output.stdout)?,
            default_model: pontia_agent_control::client_contract::model_settings::read_json(
                &settings_path(context)?,
            )?,
        })
    };
    tokio::time::timeout(Duration::from_secs(30), operation)
        .await
        .map_err(|_| Error::Unavailable("Claude Code model listing timed out".into()))?
}

#[tokio::test]
async fn workspace_query_runs_the_managed_host_from_pontia_home() {
    use crate::Configuration;
    use pontia_agent_control::client_contract::ClientConfiguration;
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    let script = crate::setup::host_path(root.path());
    std::fs::create_dir_all(script.parent().unwrap()).unwrap();
    std::fs::write(
        script,
        r#"[ -z "${PONTIA_SESSION_ID+x}" ] && [ "$PONTIA_CLAUDE_NODE_PATH" = /bin/sh ] &&
[ "$1" = models ] && [ "$PWD" = "$WORKSPACE" ] && echo '[]'"#,
    )
    .unwrap();
    let vars = std::collections::HashMap::from([
        ("PONTIA_SESSION_ID".into(), "parent".into()),
        ("PONTIA_CLAUDE_NODE_PATH".into(), "/bin/sh".into()),
        ("HOME".into(), root.path().display().to_string()),
        ("WORKSPACE".into(), workspace.display().to_string()),
    ]);
    let context = ModelContext {
        pontia_home: root.path(),
        workspace_dir: Some(&workspace),
        vars: &vars,
    };
    Configuration { host: None }
        .list_models(&serde_json::json!({}), context)
        .await
        .unwrap();
}
