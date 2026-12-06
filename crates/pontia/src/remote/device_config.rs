use std::{fs, io::ErrorKind, path::Path};

use pontia_core::private_fs::atomic_write;
use toml_edit::{DocumentMut, Item};
use uuid::Uuid;

fn read_document(path: &Path) -> Result<DocumentMut, String> {
    let original = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("failed to read {}: {error}", path.display())),
    };
    if original.trim().is_empty() {
        Ok(DocumentMut::new())
    } else {
        original
            .parse::<DocumentMut>()
            .map_err(|_| format!("failed to parse {}", path.display()))
    }
}

fn device_id(document: &DocumentMut, path: &Path) -> Result<Option<String>, String> {
    let item = document
        .get("remote")
        .and_then(Item::as_table_like)
        .and_then(|remote| remote.get("device_id"));
    let Some(item) = item else {
        return Ok(None);
    };
    let Some(value) = item.as_str() else {
        return Err(format!(
            "remote.device_id in {} must be a UUIDv7 string",
            path.display()
        ));
    };
    if !uuid_v7(value) {
        return Err(format!(
            "remote.device_id in {} must be a UUIDv7",
            path.display()
        ));
    }
    Ok(Some(value.to_string()))
}

pub(super) fn read_device_id(path: &Path) -> Result<Option<String>, String> {
    device_id(&read_document(path)?, path)
}

pub(crate) fn planned_device_id(path: &Path) -> Result<String, String> {
    Ok(read_device_id(path)?.unwrap_or_else(|| Uuid::now_v7().to_string()))
}

pub(super) fn ensure_device_id(path: &Path, planned_id: Option<String>) -> Result<String, String> {
    let mut document = read_document(path)?;
    if let Some(device_id) = device_id(&document, path)? {
        return Ok(device_id);
    }

    let device_id = planned_id.unwrap_or_else(|| Uuid::now_v7().to_string());
    document["remote"]["device_id"] = toml_edit::value(&device_id);
    atomic_write(path, document.to_string().as_bytes())?;
    Ok(device_id)
}

pub(super) fn remove_device_id(path: &Path, expected_device_id: &str) -> Result<(), String> {
    let mut document = read_document(path)?;
    match device_id(&document, path)? {
        None => return Ok(()),
        Some(device_id) if device_id != expected_device_id => {
            return Err(format!(
                "remote.device_id in {} changed while remote access was being disabled; the new value was preserved",
                path.display()
            ));
        }
        Some(_) => {}
    }
    let remote_is_empty = {
        let remote = document
            .get_mut("remote")
            .and_then(Item::as_table_like_mut)
            .expect("validated remote table");
        remote.remove("device_id");
        remote.is_empty()
    };
    if remote_is_empty {
        document.remove("remote");
    }
    atomic_write(path, document.to_string().as_bytes())
}

pub(super) fn uuid_v7(value: &str) -> bool {
    Uuid::parse_str(value)
        .is_ok_and(|parsed| parsed.get_version_num() == 7 && parsed.to_string() == value)
}

#[cfg(test)]
mod tests {
    use super::super::planned_device_id;
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn device_id_is_written_once_without_replacing_other_configuration() {
        let root = tempdir().unwrap();
        let path = root.path().join("config.toml");
        fs::write(&path, "bind_addr = '127.0.0.1:9000'\n").unwrap();

        let planned = planned_device_id(&path).unwrap();
        assert!(read_device_id(&path).unwrap().is_none());
        let first = ensure_device_id(&path, Some(planned.clone())).unwrap();
        assert_eq!(first, planned);
        let second = ensure_device_id(&path, None).unwrap();
        let contents = fs::read_to_string(path).unwrap();

        assert_eq!(first, second);
        assert!(uuid_v7(&first));
        assert!(contents.contains("bind_addr = '127.0.0.1:9000'"));
        assert!(contents.contains(&format!("device_id = \"{first}\"")));
    }

    #[test]
    fn invalid_stored_device_id_is_not_replaced() {
        let root = tempdir().unwrap();
        let path = root.path().join("config.toml");
        let original = "[remote]\ndevice_id = 'not-a-uuid'\n";
        fs::write(&path, original).unwrap();

        assert!(
            ensure_device_id(&path, None)
                .unwrap_err()
                .contains("UUIDv7")
        );
        assert_eq!(fs::read_to_string(path).unwrap(), original);
    }

    #[test]
    fn removing_device_id_preserves_other_configuration() {
        let root = tempdir().unwrap();
        let path = root.path().join("config.toml");
        let device_id = "0195e7c1-1b22-7c33-9d44-123456789abc";
        fs::write(
            &path,
            format!(
                "bind_addr = '127.0.0.1:9000'\n[remote]\ndevice_id = '{device_id}'\nfuture = true\n"
            ),
        )
        .unwrap();

        remove_device_id(&path, device_id).unwrap();

        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "bind_addr = '127.0.0.1:9000'\n[remote]\nfuture = true\n"
        );
    }

    #[test]
    fn removing_the_only_remote_setting_removes_the_table() {
        let root = tempdir().unwrap();
        let path = root.path().join("config.toml");
        let device_id = "0195e7c1-1b22-7c33-9d44-123456789abc";
        fs::write(&path, format!("[remote]\ndevice_id = '{device_id}'\n")).unwrap();

        remove_device_id(&path, device_id).unwrap();

        assert_eq!(fs::read_to_string(path).unwrap(), "");
    }
}
