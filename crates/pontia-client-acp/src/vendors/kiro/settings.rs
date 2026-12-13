use crate::AcpLaunch;
use pontia_agent_control::{client_contract::model_settings, sessions::SessionModel};
use pontia_core::Error;
use pontia_core::Result;
use std::path::Path;
use std::time::Duration;

pub(crate) async fn read(
    launch: &AcpLaunch,
    models: &[SessionModel],
    cwd: &Path,
) -> Result<model_settings::NativeEfforts> {
    let defaults = kiro_defaults(launch, cwd).await?;
    Ok(model_settings::native_efforts(
        models,
        |id| {
            defaults.get(id)?["output_config"]["effort"]
                .as_str()
                .map(str::to_owned)
        },
        |_| true,
    ))
}

pub(crate) async fn write(
    launch: &AcpLaunch,
    model: &SessionModel,
    effort: Option<&str>,
    cwd: &Path,
) -> Result<()> {
    let mut defaults = kiro_defaults(launch, cwd).await?;
    if merge_effort(&mut defaults, &model.id, effort)? {
        kiro(
            launch,
            cwd,
            &["chat.modelDefaults", &serde_json::to_string(&defaults)?],
        )
        .await?;
    }
    kiro(launch, cwd, &["chat.defaultModel", &model.id]).await?;
    Ok(())
}

type Object = serde_json::Map<String, serde_json::Value>;

fn merge_effort(defaults: &mut Object, id: &str, effort: Option<&str>) -> Result<bool> {
    let invalid = || Error::Domain("Invalid Kiro model defaults".into());
    if let Some(value) = effort {
        let model = defaults
            .entry(id)
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
            .ok_or_else(invalid)?;
        let output = model
            .entry("output_config")
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
            .ok_or_else(invalid)?;
        if output.get("effort").and_then(|v| v.as_str()) == Some(value) {
            return Ok(false);
        }
        output.insert("effort".into(), value.into());
    } else {
        let Some(model) = defaults.get_mut(id).and_then(|v| v.as_object_mut()) else {
            return Ok(false);
        };
        let Some(output) = model
            .get_mut("output_config")
            .and_then(|v| v.as_object_mut())
        else {
            return Ok(false);
        };
        if output.remove("effort").is_none() {
            return Ok(false);
        }
        if output.is_empty() {
            model.remove("output_config");
        }
        if model.is_empty() {
            defaults.remove(id);
        }
    }
    Ok(true)
}

async fn kiro_defaults(launch: &AcpLaunch, cwd: &Path) -> Result<Object> {
    let bytes = kiro(launch, cwd, &["--format", "json", "chat.modelDefaults"]).await?;
    Ok(serde_json::from_slice::<Option<Object>>(&bytes)?.unwrap_or_default())
}

async fn kiro(launch: &AcpLaunch, cwd: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let resolved = crate::peer::resolve_command(launch, cwd)?;
    let mut command = tokio::process::Command::new(resolved.command);
    command
        .env_clear()
        .envs(resolved.env)
        .current_dir(cwd)
        .args(["settings", "--global"])
        .args(args)
        .kill_on_drop(true);
    pontia_runtime::clear_session_environment(command.as_std_mut());
    let output = tokio::time::timeout(Duration::from_secs(15), command.output())
        .await
        .map_err(|_| Error::Unavailable("Kiro settings timed out".into()))??;
    if !output.status.success() {
        return Err(Error::Unavailable("Kiro settings command failed".into()));
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kiro_keeps_other_models_and_nested_settings() {
        let original = serde_json::json!({"a":{"output_config":{"other":1},"keep":true},"b":{"output_config":{"effort":"low"}}});
        let mut defaults = original.as_object().unwrap().clone();
        for id in ["a", "c"] {
            assert!(merge_effort(&mut defaults, id, Some("high")).unwrap());
            assert_eq!(defaults[id]["output_config"]["effort"], "high");
            assert!(merge_effort(&mut defaults, id, None).unwrap());
            assert_eq!(&defaults, original.as_object().unwrap());
        }
    }
}
