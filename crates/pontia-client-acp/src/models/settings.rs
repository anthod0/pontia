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

fn dir(launch: &AcpLaunch, name: &str) -> Option<PathBuf> {
    launch
        .env
        .get(name)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os(name).map(PathBuf::from))
        .filter(|path| !path.as_os_str().is_empty())
}

fn home(launch: &AcpLaunch) -> Result<PathBuf> {
    dir(launch, "HOME").ok_or_else(|| Error::Domain("Cannot locate user home".into()))
}

fn grok_path(launch: &AcpLaunch) -> Result<PathBuf> {
    let root = match dir(launch, "GROK_HOME") {
        Some(path) => path,
        None => home(launch)?.join(".grok"),
    };
    Ok(root.join("config.toml"))
}

pub(crate) async fn read(
    key: &str,
    launch: &AcpLaunch,
    models: &[SessionModel],
    cwd: &Path,
) -> Result<model_settings::NativeEfforts> {
    match key {
        "grok" => {
            let doc = read_grok(&grok_path(launch)?)?;
            let value = doc
                .get("models")
                .and_then(|m| m.get("default_reasoning_effort"))
                .and_then(|v| v.as_str());
            Ok(model_settings::native_efforts(
                models,
                |_| value.map(str::to_owned),
                |_| true,
            ))
        }
        "kiro" => {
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
        _ => Ok(Default::default()),
    }
}

pub(crate) async fn write(
    key: &str,
    launch: &AcpLaunch,
    model: &SessionModel,
    effort: Option<&str>,
    cwd: &Path,
) -> Result<()> {
    match key {
        "antigravity" => model_settings::write_json(
            &home(launch)?.join(".gemini/antigravity-cli/settings.json"),
            &model.name,
        ),
        "grok" => write_grok(&grok_path(launch)?, &model.id, effort),
        "kiro" => {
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
        _ => Err(Error::Domain(format!(
            "Cannot change the default model for {key}"
        ))),
    }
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
        .envs(resolved.env)
        .current_dir(cwd)
        .args(["settings", "--global"])
        .args(args)
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(15), command.output())
        .await
        .map_err(|_| Error::Unavailable("Kiro settings timed out".into()))??;
    if !output.status.success() {
        return Err(Error::Unavailable("Kiro settings command failed".into()));
    }
    Ok(output.stdout)
}

fn read_grok(path: &Path) -> Result<toml_edit::DocumentMut> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    text.parse::<toml_edit::DocumentMut>()
        .map_err(|_| Error::Domain("Invalid Grok configuration".into()))
}

fn write_grok(path: &Path, id: &str, effort: Option<&str>) -> Result<()> {
    let mut doc = read_grok(path)?;
    let models = doc
        .entry("models")
        .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
        .as_table_like_mut()
        .ok_or_else(|| Error::Domain("Expected a Grok models table".into()))?;
    for (key, value) in [("default", Some(id)), ("default_reasoning_effort", effort)] {
        let Some(value) = value else {
            models.remove(key);
            continue;
        };
        let mut value = toml_edit::Value::from(value);
        if let Some(previous) = models.get_mut(key).and_then(|item| item.as_value_mut()) {
            *value.decor_mut() = previous.decor().clone();
            *previous = value;
        } else {
            models.insert(key, toml_edit::Item::Value(value));
        }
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
        let launch = AcpLaunch {
            command: cli.display().to_string(),
            args: vec!["acp".into()],
            env: [("HOME".into(), dir.path().display().to_string())].into(),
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
        assert!(
            write("custom", &launch, &model, None, dir.path())
                .await
                .is_err()
        );
        assert!(!dir.path().join("args").exists());
        write("kiro", &launch, &model, None, dir.path())
            .await
            .unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("args")).unwrap(),
            "settings\n--global\nchat.defaultModel\nnative-id\n"
        );
        for value in [Some("high"), None] {
            write("kiro", &launch, &model, value, dir.path())
                .await
                .unwrap();
            let efforts = read("kiro", &launch, std::slice::from_ref(&model), dir.path())
                .await
                .unwrap();
            assert_eq!(efforts[&model.id].configured.as_deref(), value);
        }
        write("antigravity", &launch, &model, None, dir.path())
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

    #[test]
    fn grok_updates_only_models_default() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("config.toml");
        let original = "model = 'other'\n[models]\n# keep\ndefault = \"old\" # tail\nfast = 'x'\n";
        fs::write(&path, original).unwrap();
        write_grok(&path, "new", None).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original.replace("old", "new")
        );
        write_grok(&path, "new", Some("high")).unwrap();
        assert_eq!(
            read_grok(&path).unwrap()["models"]["default_reasoning_effort"].as_str(),
            Some("high")
        );
        write_grok(&path, "old", None).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }
}
