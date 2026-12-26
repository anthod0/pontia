use serde::Deserialize;
use std::{fs, io::ErrorKind, path::Path};
use toml_edit::{DocumentMut, Item, Table, Value};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CoworkConfig {
    pub enabled: bool,
}

pub fn set_cowork_enabled(home: &Path, enabled: bool) -> Result<(), String> {
    set_system_settings(home, Some(enabled), None)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct MemoryConfig {
    pub semantic: MemorySemanticConfig,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct MemorySemanticConfig {
    pub enabled: bool,
}

pub fn set_system_settings(
    home: &Path,
    cowork: Option<bool>,
    semantic: Option<bool>,
) -> Result<(), String> {
    let path = super::paths::config_path(home);
    let mut document = match fs::read_to_string(&path) {
        Ok(text) => text
            .parse::<DocumentMut>()
            .map_err(|err| format!("failed to parse {}: {err}", path.display()))?,
        Err(err) if err.kind() == ErrorKind::NotFound => DocumentMut::new(),
        Err(err) => return Err(format!("failed to read {}: {err}", path.display())),
    };
    for (keys, enabled) in [
        (&["cowork"][..], cowork),
        (&["memory", "semantic"][..], semantic),
    ] {
        let Some(enabled) = enabled else { continue };
        let mut table = document.as_table_mut() as &mut dyn toml_edit::TableLike;
        for key in keys {
            table = table
                .entry(key)
                .or_insert(Item::Table(Table::new()))
                .as_table_like_mut()
                .ok_or_else(|| format!("{key} must be a table"))?;
        }
        let value = table
            .entry("enabled")
            .or_insert(toml_edit::value(enabled))
            .as_value_mut()
            .ok_or("enabled must be a boolean")?;
        let decor = value.decor().clone();
        *value = Value::from(enabled);
        *value.decor_mut() = decor;
    }
    pontia_core::private_fs::atomic_write(&path, document.to_string().as_bytes())
}
