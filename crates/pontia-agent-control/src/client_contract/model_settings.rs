use jsonc_parser::cst::CstRootNode;
use pontia_core::{Error, Result, private_fs};
use std::{fs, path::Path};

#[derive(serde::Serialize, serde::Deserialize)]
pub struct NativeEffort {
    pub configured: Option<String>,
    pub choices: Vec<String>,
}

pub type NativeEfforts = std::collections::BTreeMap<String, NativeEffort>;

pub fn native_efforts(
    models: &[crate::sessions::SessionModel],
    configured: impl Fn(&str) -> Option<String>,
    persistent: impl Fn(&str) -> bool,
) -> NativeEfforts {
    models
        .iter()
        .map(|model| {
            let choices: Vec<_> = model
                .reasoning_efforts
                .iter()
                .filter(|option| persistent(&option.id))
                .map(|option| option.id.clone())
                .collect();
            let configured = configured(&model.id).filter(|value| choices.contains(value));
            (
                model.id.clone(),
                NativeEffort {
                    configured,
                    choices,
                },
            )
        })
        .collect()
}

fn document(path: &Path) -> Result<CstRootNode> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "{}\n".into(),
        Err(e) => return Err(e.into()),
    };
    CstRootNode::parse(&text, &Default::default())
        .map_err(|_| Error::Domain(format!("Invalid settings in {}", path.display())))
}

pub fn read_json(path: &Path) -> Result<Option<String>> {
    read_string(path, "model")
}

pub fn read_string(path: &Path, key: &str) -> Result<Option<String>> {
    Ok(document(path)?
        .object_value()
        .and_then(|o| o.get(key))
        .and_then(|p| p.value())
        .and_then(|v| v.as_string_lit())
        .and_then(|s| s.decoded_value().ok()))
}

pub fn write_json(path: &Path, model: &str) -> Result<()> {
    write_settings(path, model, None)
}

pub fn write_settings(
    path: &Path,
    model: &str,
    effort: Option<(&str, Option<&str>)>,
) -> Result<()> {
    update_strings(path, std::iter::once(("model", Some(model))).chain(effort))
}

pub fn update_strings<'a>(
    path: &Path,
    settings: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
) -> Result<()> {
    update_strings_with(path, settings, |_| {})
}

pub fn update_strings_with<'a>(
    path: &Path,
    settings: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
    edit: impl FnOnce(&jsonc_parser::cst::CstObject),
) -> Result<()> {
    let root = document(path)?;
    let object = root
        .object_value_or_create()
        .ok_or_else(|| Error::Domain(format!("Expected an object in {}", path.display())))?;
    for (key, value) in settings {
        match (object.get(key), value) {
            (Some(prop), Some(value)) => prop.set_value(value.into()),
            (None, Some(value)) => {
                object.append(key, value.into());
            }
            (Some(prop), None) => prop.remove(),
            (None, None) => {}
        }
    }
    edit(&object);
    private_fs::write_user_settings(path, root.to_string().as_bytes()).map_err(Error::Domain)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn updates_the_linked_file_with_its_original_permissions() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("dotfile");
        let path = dir.path().join("settings.json");
        symlink("dotfile", &path).unwrap();
        assert!(write_json(&path, "new").is_err());
        fs::write(&target, "{}").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        write_json(&path, "new").unwrap();
        assert_eq!(fs::read_link(path).unwrap(), Path::new("dotfile"));
        assert_eq!(read_json(&target).unwrap().as_deref(), Some("new"));
        assert_eq!(
            target.metadata().unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[test]
    fn preserves_jsonc_and_rejects_invalid_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.jsonc");
        let original = "{\n// keep\n\"other\":{\"model\":1},\"model\":\"old\", // tail\n}";
        fs::write(&path, original).unwrap();
        write_json(&path, "new").unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            original.replace("old", "new")
        );
        assert_eq!(read_json(&path).unwrap().as_deref(), Some("new"));
        for text in ["[]", "{invalid"] {
            fs::write(&path, text).unwrap();
            assert!(write_json(&path, "new").is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
    }
}
