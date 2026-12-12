use pontia_core::{Error, Result, private_fs};
use serde::Serialize;
use sqlx::{Sqlite, SqlitePool, Transaction};
use std::{fs, io, path::Path};

const MAX_SECRET_BYTES: usize = 64 * 1024;

#[derive(Serialize, sqlx::FromRow)]
pub struct Secret {
    pub name: String,
    pub masked_preview: String,
    pub created_at: String,
    pub updated_at: String,
    #[sqlx(skip)]
    pub path: String,
}

fn validated_name(input: &str) -> Result<&str> {
    let name = input.trim();
    if name.is_empty()
        || name.len() > 255
        || name.starts_with('.')
        || name.contains("..")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    {
        return Err(Error::Domain("Invalid secret name".into()));
    }
    Ok(name)
}

fn preview(bytes: &[u8]) -> String {
    const MASK: &str = "••••";
    let Ok(value) = std::str::from_utf8(bytes) else {
        return MASK.into();
    };
    if value.contains(['\n', '\r']) {
        let normalized = value.replace("\r\n", "\n").replace('\r', "\n");
        let count = normalized.lines().count();
        if let Some(kind) = normalized
            .lines()
            .next()
            .and_then(|line| line.strip_prefix("-----BEGIN ")?.strip_suffix("-----"))
            .filter(|kind| {
                (1..=40).contains(&kind.len())
                    && kind
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b' ')
            })
        {
            return format!("PEM({kind}, {MASK}, {count} lines)");
        }
        return format!("{MASK} ({count} lines)");
    }
    let chars: Vec<_> = value.chars().collect();
    if chars.len() <= 8 || chars.iter().any(|c| c.is_control()) {
        return MASK.into();
    }
    let visible = if chars.len() < 16 { 2 } else { 4 };
    format!(
        "{}{MASK}{}",
        chars[..visible].iter().collect::<String>(),
        chars[chars.len() - visible..].iter().collect::<String>()
    )
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

// Finish any committed file operation before another request reuses the private staging file.
// Both rename and deletion can be replayed after interruption.
async fn transaction<'a>(pool: &'a SqlitePool, dir: &Path) -> Result<Transaction<'a, Sqlite>> {
    loop {
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        if dir.is_symlink() {
            return Err(io::Error::other("Secret directory must not be a symlink").into());
        }
        let pending: Option<(String, String)> =
            sqlx::query_as("SELECT name,pending FROM device_secrets WHERE pending IS NOT NULL")
                .fetch_optional(&mut *tx)
                .await?;
        let Some((name, op)) = pending else {
            // A crash before the metadata commit can leave an unclaimed staging file.
            remove_if_present(&dir.join(".pending"))?;
            return Ok(tx);
        };
        let path = dir.join(&name);
        if op == "write" {
            let stage = dir.join(".pending");
            if stage.try_exists()? {
                fs::rename(stage, &path)?;
            } else {
                fs::metadata(&path)?;
            }
            sqlx::query("UPDATE device_secrets SET pending=NULL WHERE name=?")
                .bind(name)
                .execute(&mut *tx)
                .await?;
        } else {
            remove_if_present(&path)?;
            sqlx::query("DELETE FROM device_secrets WHERE name=?")
                .bind(name)
                .execute(&mut *tx)
                .await?;
        }
        fs::File::open(dir)?.sync_all()?;
        tx.commit().await?;
    }
}

pub async fn list(pool: &SqlitePool, dir: &Path) -> Result<Vec<Secret>> {
    let mut tx = transaction(pool, dir).await?;
    let mut rows: Vec<Secret> = sqlx::query_as(
        "SELECT name,masked_preview,created_at,updated_at FROM device_secrets ORDER BY name",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    for row in &mut rows {
        row.path = dir.join(&row.name).display().to_string();
    }
    Ok(rows)
}

pub async fn read_value(pool: &SqlitePool, dir: &Path, input: &str) -> Result<Vec<u8>> {
    use rustix::fs::{Mode, OFlags, open, openat};
    use std::io::Read;

    let mut tx = transaction(pool, dir).await?;
    let name: String = sqlx::query_scalar("SELECT name FROM device_secrets WHERE name=?")
        .bind(validated_name(input)?)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Error::NotFound("Secret not found".into()))?;
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let directory = open(dir, flags | OFlags::DIRECTORY, Mode::empty()).map_err(io::Error::from)?;
    let fd = openat(
        directory,
        name.as_str(),
        flags | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    let file = fs::File::from(fd);
    if !file.metadata()?.is_file() {
        return Err(Error::Domain("Expected a regular secret file".into()));
    }
    let mut bytes = Vec::new();
    file.take(MAX_SECRET_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_SECRET_BYTES {
        return Err(Error::Domain("Secret exceeds 64 KiB".into()));
    }
    tx.commit().await?;
    Ok(bytes)
}

pub async fn save(
    pool: &SqlitePool,
    dir: &Path,
    input: &str,
    value: &[u8],
    overwrite: bool,
) -> Result<Secret> {
    let name = validated_name(input)?;
    if value.is_empty() || value.len() > MAX_SECRET_BYTES {
        return Err(Error::Domain("Secret must contain 1 to 65536 bytes".into()));
    }
    let mut tx = transaction(pool, dir).await?;
    let mut row: Secret = sqlx::query_as(
        "INSERT INTO device_secrets(name, masked_preview, created_at, updated_at, pending)
         VALUES (?, ?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now'), 'write')
         ON CONFLICT(name) DO UPDATE SET
             masked_preview = excluded.masked_preview, updated_at = excluded.updated_at, pending = 'write'
         WHERE ?
         RETURNING name, masked_preview, created_at, updated_at"
    )
    .bind(name)
    .bind(preview(value))
    .bind(overwrite)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::Conflict {
        code: "secret_exists",
        message: "A secret with this name already exists".into(),
    })?;
    private_fs::directory(dir)?;
    private_fs::atomic_write(&dir.join(".pending"), value).map_err(io::Error::other)?;
    tx.commit().await?;
    transaction(pool, dir).await?.commit().await?;
    row.path = dir.join(&row.name).display().to_string();
    Ok(row)
}

pub async fn delete(pool: &SqlitePool, dir: &Path, input: &str) -> Result<()> {
    let mut tx = transaction(pool, dir).await?;
    let result = sqlx::query("UPDATE device_secrets SET pending='delete' WHERE name=?")
        .bind(validated_name(input)?)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() == 0 {
        return Err(Error::NotFound("Secret not found".into()));
    }
    tx.commit().await?;
    transaction(pool, dir).await?.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_tokens_and_multiline_values() {
        for (value, expected) in [
            ("x", "••••"),
            ("12345678", "••••"),
            ("123456789", "12••••89"),
            ("123456789012345", "12••••45"),
            ("1234567890123456", "1234••••3456"),
            ("密钥测试12345678结尾🔒🔓", "密钥测试••••结尾🔒🔓"),
            ("密钥测试结尾🔒🔓", "••••"),
            ("🗝🔑12345🔒🔓", "🗝🔑••••🔒🔓"),
            ("ab1234567890\x7f", "••••"),
            (
                "-----BEGIN PRIVATE KEY-----\r\nabc\r\n",
                "PEM(PRIVATE KEY, ••••, 2 lines)",
            ),
            ("abc\rdef\r\r", "•••• (3 lines)"),
        ] {
            assert_eq!(preview(value.as_bytes()), expected);
        }
    }

    #[test]
    fn rejects_ambiguous_names_and_path_components() {
        for invalid in [
            "", "  ", "../foo", "a..b", "a/b", "a\\b", ".abc", "a b", "a\0b",
        ] {
            assert!(validated_name(invalid).is_err());
        }
        assert_eq!(
            validated_name("  Dev_1-key.json ").unwrap(),
            "Dev_1-key.json"
        );
    }
}
