use crate::AcpLaunch;
use crate::models::settings::{dir, home};
use pontia_agent_control::{client_contract::model_settings, sessions::SessionModel};
use pontia_core::Result;
use pontia_core::{Error, private_fs};
use std::path::Path;
use std::{fs, path::PathBuf};

fn grok_path(launch: &AcpLaunch) -> Result<PathBuf> {
    let root = match dir(launch, "GROK_HOME") {
        Some(path) => path,
        None => home(launch)?.join(".grok"),
    };
    Ok(root.join("config.toml"))
}

pub(crate) async fn read(
    launch: &AcpLaunch,
    models: &[SessionModel],
    _cwd: &Path,
) -> Result<model_settings::NativeEfforts> {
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

pub(crate) async fn write(
    launch: &AcpLaunch,
    model: &SessionModel,
    effort: Option<&str>,
    _cwd: &Path,
) -> Result<()> {
    write_grok(&grok_path(launch)?, &model.id, effort)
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
    private_fs::write_user_settings(path, doc.to_string().as_bytes()).map_err(Error::Domain)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grok_updates_only_models_default() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("config.toml");
        let original = "model = 'other'\n[models]\n# keep\ndefault = \"old\" # tail\nfast = 'x'\n";
        let target = root.path().join("dotfile");
        fs::write(&target, original).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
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
        assert_eq!(fs::read_link(&path).unwrap(), target);
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
    }
}
