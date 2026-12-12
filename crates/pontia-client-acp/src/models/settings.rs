use crate::AcpLaunch;
use pontia_agent_control::{
    agent_clients::AgentClientModels, client_contract::model_settings, sessions::SessionModel,
};
use pontia_core::{Error, Result, private_fs};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

pub(crate) fn resolve_label(catalog: &mut AgentClientModels) {
    if let Some(value) = &catalog.default_model
        && let Some(model) = catalog.models.iter().find(|model| model.name == *value)
    {
        catalog.default_model = Some(model.id.clone());
    }
}

pub(crate) async fn write(
    key: &str,
    launch: &AcpLaunch,
    model: &SessionModel,
    cwd: &Path,
) -> Result<()> {
    let dir = |name: &str| {
        launch
            .env
            .get(name)
            .map(PathBuf::from)
            .or_else(|| std::env::var_os(name).map(PathBuf::from))
            .filter(|path| !path.as_os_str().is_empty())
    };
    let home = || dir("HOME").ok_or_else(|| Error::Domain("Cannot locate user home".into()));
    match key {
        "antigravity" => model_settings::write_json(
            &home()?.join(".gemini/antigravity-cli/settings.json"),
            &model.name,
        ),
        "grok" => {
            let root = match dir("GROK_HOME") {
                Some(path) => path,
                None => home()?.join(".grok"),
            };
            write_grok(&root.join("config.toml"), &model.id)
        }
        "kiro" => {
            let resolved = crate::peer::resolve_command(launch, cwd)?;
            let mut command = tokio::process::Command::new(resolved.command);
            command
                .envs(resolved.env)
                .current_dir(cwd)
                .args(["settings", "--global", "chat.defaultModel", &model.id])
                .kill_on_drop(true);
            let output = tokio::time::timeout(Duration::from_secs(15), command.output())
                .await
                .map_err(|_| Error::Unavailable("Kiro settings write timed out".into()))??;
            if !output.status.success() {
                return Err(Error::Unavailable(
                    "Could not save Kiro default model".into(),
                ));
            }
            Ok(())
        }
        _ => Err(Error::Domain(format!(
            "Cannot change the default model for {key}"
        ))),
    }
}

fn write_grok(path: &Path, id: &str) -> Result<()> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let mut doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| Error::Domain("Invalid Grok configuration".into()))?;
    let models = doc
        .entry("models")
        .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
        .as_table_like_mut()
        .ok_or_else(|| Error::Domain("Expected a Grok models table".into()))?;
    let mut value = toml_edit::Value::from(id);
    if let Some(previous) = models
        .get_mut("default")
        .and_then(|item| item.as_value_mut())
    {
        *value.decor_mut() = previous.decor().clone();
        *previous = value;
    } else {
        models.insert("default", toml_edit::Item::Value(value));
    }
    private_fs::atomic_write(path, doc.to_string().as_bytes()).map_err(Error::Domain)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn acp_settings_use_native_ids_or_labels_and_reject_custom_peers() {
        let dir = tempfile::tempdir().unwrap();
        let cli = dir.path().join("kiro-cli");
        crate::test_executable::write_script(&cli, r#"printf '%s\n' "$@" > args"#).unwrap();
        let launch = AcpLaunch {
            command: cli.display().to_string(),
            args: vec!["acp".into()],
            env: [("HOME".into(), dir.path().display().to_string())].into(),
        };
        let model = SessionModel {
            id: "native-id".into(),
            name: "Display label".into(),
            reasoning_efforts: vec![],
            default_reasoning_effort: None,
            description: String::new(),
        };
        assert!(write("custom", &launch, &model, dir.path()).await.is_err());
        assert!(!dir.path().join("args").exists());
        write("kiro", &launch, &model, dir.path()).await.unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("args")).unwrap(),
            "settings\n--global\nchat.defaultModel\nnative-id\n"
        );
        write("antigravity", &launch, &model, dir.path())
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
        resolve_label(&mut catalog);
        assert_eq!(catalog.default_model.as_deref(), Some("native-id"));
    }

    #[test]
    fn grok_updates_only_models_default() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("config.toml");
        let original = "model = 'other'\n[models]\n# keep\ndefault = \"old\" # tail\nfast = 'x'\n";
        fs::write(&path, original).unwrap();
        write_grok(&path, "new").unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original.replace("old", "new")
        );
    }
}
