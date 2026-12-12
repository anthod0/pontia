use jsonc_parser::cst::CstRootNode;
use pontia_core::{Error, Result, private_fs};
use std::{fs, path::Path};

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
    Ok(document(path)?
        .object_value()
        .and_then(|o| o.get("model"))
        .and_then(|p| p.value())
        .and_then(|v| v.as_string_lit())
        .and_then(|s| s.decoded_value().ok()))
}

pub fn write_json(path: &Path, model: &str) -> Result<()> {
    let root = document(path)?;
    let object = root
        .object_value_or_create()
        .ok_or_else(|| Error::Domain(format!("Expected an object in {}", path.display())))?;
    if let Some(prop) = object.get("model") {
        prop.set_value(model.into())
    } else {
        object.append("model", model.into());
    }
    private_fs::atomic_write(path, root.to_string().as_bytes()).map_err(Error::Domain)
}

#[cfg(test)]
mod tests {
    use super::*;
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
