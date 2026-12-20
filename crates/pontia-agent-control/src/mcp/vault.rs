use pontia_core::{Error, Result, private_fs};
use serde::{Deserialize, Serialize, Serializer};
use sqlx::{Sqlite, Transaction};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use uuid::Uuid;

use super::{FieldInput, Fields};

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum StoredValue {
    Plain(String),
    Secret {
        secret_id: Option<Uuid>,
        #[serde(skip)]
        is_set: bool,
    },
}

impl StoredValue {
    pub(super) fn check_file(&mut self, dir: &Path) {
        if let Self::Secret {
            secret_id: Some(secret_id),
            is_set,
        } = self
        {
            *is_set = check_directory(dir).is_ok()
                && dir
                    .join(secret_id.to_string())
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file() && m.len() > 0);
        }
    }

    fn id(&self) -> Option<Uuid> {
        match self {
            Self::Secret { secret_id, .. } => *secret_id,
            Self::Plain(_) => None,
        }
    }
}

pub(super) fn redact<S: Serializer>(
    values: &Option<Fields<StoredValue>>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.collect_map(values.iter().flatten().map(|(k, v)| {
        (
            k,
            match v {
                StoredValue::Plain(value) => serde_json::json!({"kind":"plain","value":value}),
                StoredValue::Secret { is_set, .. } => {
                    serde_json::json!({"kind":"secret","is_set":is_set})
                }
            },
        )
    }))
}

fn check_directory(dir: &Path) -> io::Result<()> {
    if dir.is_symlink() {
        return Err(io::Error::other("Invalid MCP secret directory"));
    }
    Ok(())
}

pub(super) fn secret(dir: &Path, id: &str) -> Result<String> {
    check_directory(dir)?;
    read(&dir.join(secret_uuid(id)?.to_string()))
        .map_err(|_| Error::Domain("MCP credential unavailable".into()))
}

fn secret_uuid(id: &str) -> Result<Uuid> {
    Uuid::parse_str(id).map_err(|_| Error::Domain("Invalid MCP credential reference".into()))
}

fn read(path: &Path) -> io::Result<String> {
    if !path.symlink_metadata()?.is_file() {
        return Err(io::Error::other("Invalid MCP secret file"));
    }
    fs::read_to_string(path)
}

pub(super) fn resolve(
    dir: &Path,
    values: Option<Fields<StoredValue>>,
) -> io::Result<Fields<String>> {
    values
        .into_iter()
        .flatten()
        .map(|(k, v)| {
            let value = match v {
                StoredValue::Plain(value) => value,
                StoredValue::Secret { secret_id, .. } => {
                    let secret_id =
                        secret_id.ok_or_else(|| io::Error::other("Missing MCP secret"))?;
                    check_directory(dir)?;
                    read(&dir.join(secret_id.to_string()))?
                }
            };
            Ok((k, value))
        })
        .collect()
}

pub(super) struct SecretChanges {
    dir: PathBuf,
    entries: Vec<(Uuid, Option<String>)>,
}

impl SecretChanges {
    pub(super) fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_owned(),
            entries: vec![],
        }
    }

    pub(super) fn replace(
        &mut self,
        slot: &mut Option<String>,
        value: Option<String>,
    ) -> Result<()> {
        if let Some(id) = slot.take() {
            self.entries.push((secret_uuid(&id)?, None));
        }
        if let Some(value) = value {
            let id = Uuid::now_v7();
            self.entries.push((id, Some(value)));
            *slot = Some(id.to_string());
        }
        Ok(())
    }

    pub(super) fn fill(
        &mut self,
        fields: &mut Option<Fields<StoredValue>>,
        values: Fields<String>,
    ) -> Result<()> {
        for (key, value) in values {
            let Some(StoredValue::Secret { secret_id, is_set }) =
                fields.as_mut().and_then(|f| f.get_mut(&key))
            else {
                return Err(Error::Domain("Unknown MCP secret slot".into()));
            };
            if value.is_empty() {
                return Err(Error::Domain("Empty MCP secret".into()));
            }
            let id = Uuid::now_v7();
            *is_set = true;
            if let Some(old) = secret_id.replace(id) {
                self.entries.push((old, None));
            }
            self.entries.push((id, Some(value)));
        }
        Ok(())
    }

    pub(super) fn prepare(
        &mut self,
        input: Fields<FieldInput>,
        old: Option<&Fields<StoredValue>>,
    ) -> Result<Fields<StoredValue>> {
        let mut result = Fields::new();
        for (key, field) in input {
            if key.trim().is_empty() {
                return Err(Error::Domain("Empty MCP field name".into()));
            }
            let stored = match field {
                FieldInput::Clear => continue,
                FieldInput::Plain { value } => StoredValue::Plain(value),
                FieldInput::Placeholder => StoredValue::Secret {
                    secret_id: None,
                    is_set: false,
                },
                FieldInput::Keep => {
                    let Some(StoredValue::Secret { secret_id, .. }) =
                        old.and_then(|fields| fields.get(&key))
                    else {
                        return Err(Error::Domain("No existing MCP secret to keep".into()));
                    };
                    StoredValue::Secret {
                        secret_id: *secret_id,
                        is_set: false,
                    }
                }
                FieldInput::Secret { value } => {
                    if value.is_empty() {
                        return Err(Error::Domain("Empty MCP secret".into()));
                    }
                    let secret_id = Uuid::now_v7();
                    self.entries.push((secret_id, Some(value)));
                    StoredValue::Secret {
                        secret_id: Some(secret_id),
                        is_set: false,
                    }
                }
            };
            result.insert(key, stored);
        }
        for (key, field) in old.into_iter().flatten() {
            if let Some(id) = field.id()
                && result.get(key).and_then(StoredValue::id) != Some(id)
            {
                self.entries.push((id, None));
            }
        }
        Ok(result)
    }

    pub(super) async fn commit(self, tx: Transaction<'static, Sqlite>) -> Result<()> {
        if self.entries.is_empty() {
            return Ok(tx.commit().await?);
        }
        // Finish the file changes and SQL commit even if the HTTP request is cancelled.
        tokio::spawn(async move {
            let undo = tokio::task::spawn_blocking(move || self.apply())
                .await
                .map_err(io::Error::other)??;
            if let Err(error) = tx.commit().await {
                restore(undo)?;
                return Err(Error::from(error));
            }
            Ok(())
        })
        .await
        .map_err(io::Error::other)?
    }

    fn apply(self) -> io::Result<Vec<(PathBuf, Option<String>)>> {
        check_directory(&self.dir)?;
        private_fs::directory(&self.dir)?;
        let mut undo = Vec::new();
        for (id, value) in self.entries {
            let path = self.dir.join(id.to_string());
            let previous = match read(&path) {
                Ok(value) => Some(value),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => {
                    restore(undo)?;
                    return Err(error);
                }
            };
            undo.push((path.clone(), previous));
            if let Err(error) = write(&path, value) {
                restore(undo)?;
                return Err(error);
            }
        }
        Ok(undo)
    }
}

fn restore(undo: Vec<(PathBuf, Option<String>)>) -> io::Result<()> {
    let mut result = Ok(());
    for (path, value) in undo.into_iter().rev() {
        result = result.and(write(&path, value));
    }
    result
}

fn write(path: &Path, value: Option<String>) -> io::Result<()> {
    match value {
        Some(value) => private_fs::atomic_write(path, value.as_bytes())
            .map_err(|_| io::Error::other("Failed to save MCP secret")),
        None => match fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        },
    }
}
