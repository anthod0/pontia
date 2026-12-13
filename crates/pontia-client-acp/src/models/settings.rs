use crate::AcpLaunch;
use pontia_agent_control::{client_contract::model_settings, sessions::SessionModel};
use pontia_core::{Error, Result};
use std::path::{Path, PathBuf};

pub(crate) fn dir(launch: &AcpLaunch, name: &str) -> Option<PathBuf> {
    launch
        .env
        .get(name)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os(name).map(PathBuf::from))
        .filter(|path| !path.as_os_str().is_empty())
}

pub(crate) fn home(launch: &AcpLaunch) -> Result<PathBuf> {
    dir(launch, "HOME").ok_or_else(|| Error::Domain("Cannot locate user home".into()))
}

pub(crate) async fn read(
    vendor: &crate::vendor::VendorHooks,
    launch: &AcpLaunch,
    models: &[SessionModel],
    cwd: &Path,
) -> Result<model_settings::NativeEfforts> {
    match vendor.read_settings {
        Some(read) => read(launch, models, cwd).await,
        None => Ok(Default::default()),
    }
}

pub(crate) async fn write(
    vendor: &crate::vendor::VendorHooks,
    launch: &AcpLaunch,
    model: &SessionModel,
    effort: Option<&str>,
    cwd: &Path,
) -> Result<()> {
    let write = vendor
        .write_settings
        .ok_or_else(|| Error::Unsupported("ACP default model settings unavailable".into()))?;
    write(launch, model, effort, cwd).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vendors::hooks;
    use pontia_agent_control::agent_clients::AgentClientModels;
    use std::fs;
    #[tokio::test]
    async fn acp_settings_use_native_ids_or_labels_and_reject_custom_peers() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("kiro-cli");
        crate::test_executable::write_script(
            &cli,
            r#"if [ "$3" = "--format" ]; then
  if [ -f defaults ]; then cat defaults; else echo null; fi
  exit 0
fi
if [ "$3" = "chat.modelDefaults" ]; then printf '%s' "$4" > defaults; exit 0; fi
printf '%s\n' "$@" > args"#,
        )
        .unwrap();
        let mut launch = AcpLaunch {
            command: cli.display().to_string(),
            args: vec!["acp".into()],
            env: Default::default(),
        };
        let model = SessionModel {
            id: "native-id".into(),
            name: "Display label".into(),
            reasoning_efforts: vec![pontia_agent_control::sessions::ReasoningEffortOption {
                id: "high".into(),
                name: "High".into(),
                description: String::new(),
            }],
            default_reasoning_effort: None,
            description: String::new(),
        };
        assert!(matches!(
            write(hooks("custom"), &launch, &model, None, dir.path()).await,
            Err(Error::Unsupported(_))
        ));
        assert!(!dir.path().join("args").exists());
        write(hooks("kiro"), &launch, &model, None, dir.path())
            .await
            .unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("args")).unwrap(),
            "settings\n--global\nchat.defaultModel\nnative-id\n"
        );
        for value in [Some("high"), None] {
            write(hooks("kiro"), &launch, &model, value, dir.path())
                .await
                .unwrap();
            let efforts = read(
                hooks("kiro"),
                &launch,
                std::slice::from_ref(&model),
                dir.path(),
            )
            .await
            .unwrap();
            assert_eq!(efforts[&model.id].configured.as_deref(), value);
        }
        launch
            .env
            .insert("HOME".into(), dir.path().display().to_string());
        write(hooks("antigravity"), &launch, &model, None, dir.path())
            .await
            .unwrap();
        let label =
            model_settings::read_json(&dir.path().join(".gemini/antigravity-cli/settings.json"))
                .unwrap();
        assert_eq!(label.as_deref(), Some("Display label"));
        let mut catalog = AgentClientModels {
            models: vec![model],
            default_model: label,
        };
        (hooks("antigravity").models.enrich)(&mut catalog, &serde_json::Value::Null);
        assert_eq!(catalog.default_model.as_deref(), Some("native-id"));
    }
}
