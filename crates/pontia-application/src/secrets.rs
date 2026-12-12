use pontia_core::{Error, Result, private_fs};
use serde::Serialize;
use std::{fs, io, path::Path};
use std::{io::Read, sync::Mutex, time::SystemTime};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const MAX_SECRET_BYTES: usize = 64 * 1024;

#[derive(Serialize)]
pub struct Secret {
    pub name: String,
    pub masked_preview: String,
    pub created_at: String,
    pub updated_at: String,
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

static MUTATIONS: Mutex<()> = Mutex::new(());

fn names(dir: &Path) -> Result<Vec<String>> {
    if dir.is_symlink() {
        return Err(io::Error::other("Secret directory must not be a symlink").into());
    }
    let entries = match fs::read_dir(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        result => result?,
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if validated_name(&name).is_ok_and(|valid| valid == name) && entry.file_type()?.is_file() {
            names.push(name);
        }
    }
    Ok(names)
}

fn find(dir: &Path, name: &str) -> Result<Option<String>> {
    Ok(names(dir)?
        .into_iter()
        .filter(|candidate| candidate.eq_ignore_ascii_case(name))
        .min_by_key(|candidate| (candidate != name, candidate.clone())))
}

fn existing(dir: &Path, input: &str) -> Result<String> {
    find(dir, validated_name(input)?)?.ok_or_else(|| Error::NotFound("Secret not found".into()))
}

fn read(dir: &Path, name: &str) -> Result<(fs::Metadata, Vec<u8>)> {
    use rustix::fs::{Mode, OFlags, open, openat};
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let directory = open(dir, flags | OFlags::DIRECTORY, Mode::empty()).map_err(io::Error::from)?;
    let fd = openat(directory, name, flags | OFlags::NONBLOCK, Mode::empty())
        .map_err(io::Error::from)?;
    let file = fs::File::from(fd);
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(Error::Domain("Expected a regular secret file".into()));
    }
    let mut bytes = Vec::new();
    file.take(MAX_SECRET_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_SECRET_BYTES {
        return Err(Error::Domain("Secret exceeds 64 KiB".into()));
    }
    Ok((metadata, bytes))
}

fn describe(dir: &Path, name: String, metadata: fs::Metadata, bytes: &[u8]) -> Result<Secret> {
    let timestamp = |time: SystemTime| {
        OffsetDateTime::from(time)
            .format(&Rfc3339)
            .map_err(io::Error::other)
    };
    let modified = metadata.modified()?;
    Ok(Secret {
        path: dir.join(&name).display().to_string(),
        name,
        masked_preview: preview(bytes),
        created_at: timestamp(metadata.created().unwrap_or(modified))?,
        updated_at: timestamp(modified)?,
    })
}

pub fn list(dir: &Path) -> Result<Vec<Secret>> {
    let mut secrets = Vec::new();
    for name in names(dir)? {
        if let Ok((metadata, bytes)) = read(dir, &name) {
            secrets.push(describe(dir, name, metadata, &bytes)?);
        }
    }
    secrets.sort_by_cached_key(|secret| (secret.name.to_ascii_lowercase(), secret.name.clone()));
    Ok(secrets)
}

pub fn read_value(dir: &Path, input: &str) -> Result<Vec<u8>> {
    let name = existing(dir, input)?;
    Ok(read(dir, &name)?.1)
}

pub fn save(dir: &Path, input: &str, value: &[u8], overwrite: bool) -> Result<Secret> {
    if value.is_empty() || value.len() > MAX_SECRET_BYTES {
        return Err(Error::Domain("Secret must contain 1 to 65536 bytes".into()));
    }
    let input = validated_name(input)?;
    let _guard = MUTATIONS.lock().unwrap();
    let name = find(dir, input)?.unwrap_or_else(|| input.to_owned());
    let path = dir.join(&name);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
        Ok(metadata) if overwrite && metadata.is_file() => {}
        Ok(_) => {
            return Err(Error::Conflict {
                code: "secret_exists",
                message: "A secret with this name already exists".into(),
            });
        }
    }
    private_fs::directory(dir)?;
    private_fs::atomic_write(&path, value).map_err(io::Error::other)?;
    describe(dir, name, fs::symlink_metadata(path)?, value)
}

pub fn delete(dir: &Path, input: &str) -> Result<()> {
    let _guard = MUTATIONS.lock().unwrap();
    let name = existing(dir, input)?;
    fs::remove_file(dir.join(name))?;
    fs::File::open(dir)?.sync_all()?;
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

    #[test]
    fn lists_live_files_with_metadata_and_bounded_previews() {
        let home = tempfile::tempdir().unwrap();
        let dir = &home.path().join("secrets");
        assert!(list(dir).unwrap().is_empty());
        fs::create_dir(dir).unwrap();
        for name in [".hidden", ".write.tmp", "a..b", " spaced ", "Zoo", "alpha"] {
            fs::write(dir.join(name), b"123456789").unwrap();
        }
        fs::create_dir(dir.join("Folder")).unwrap();
        fs::write(dir.join("Large"), vec![1; MAX_SECRET_BYTES + 1]).unwrap();
        assert!(matches!(read_value(dir, "large"), Err(Error::Domain(_))));
        let path = dir.join("alpha");
        fs::File::open(&path)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH)
            .unwrap();
        let rows = list(dir).unwrap();
        assert_eq!(
            rows.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["alpha", "Zoo"]
        );
        assert_eq!(rows[0].updated_at, "1970-01-01T00:00:00Z");
        assert_eq!(rows[0].masked_preview, "12••••89");
        fs::write(&path, b"987654321").unwrap();
        assert_eq!(list(dir).unwrap()[0].masked_preview, "98••••21");
        fs::remove_file(path).unwrap();
        assert!(matches!(read_value(dir, "alpha"), Err(Error::NotFound(_))));
        assert_eq!(list(dir).unwrap().len(), 1);
    }

    #[test]
    fn replaces_atomically_and_preserves_the_original_name() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path();
        fs::write(dir.join("Token"), b"original").unwrap();
        let mut original = fs::File::open(dir.join("Token")).unwrap();
        assert!(matches!(
            save(dir, "TOKEN", b"other", false),
            Err(Error::Conflict { .. })
        ));
        let bytes = vec![42; MAX_SECRET_BYTES];
        assert_eq!(save(dir, "token", &bytes, true).unwrap().name, "Token");
        let mut old = String::new();
        original.read_to_string(&mut old).unwrap();
        assert_eq!(old, "original");
        assert_eq!(read_value(dir, "TOKEN").unwrap(), bytes);
        delete(dir, "tOKen").unwrap();
        assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
    }

    #[test]
    fn rejects_symlinks_and_traversal() {
        use std::os::unix::fs::symlink;
        let home = tempfile::tempdir().unwrap();
        let dir = &home.path().join("secrets");
        fs::create_dir(dir).unwrap();
        let target = home.path().join("target");
        fs::write(&target, b"original").unwrap();
        symlink(&target, dir.join("Link")).unwrap();
        assert!(list(dir).unwrap().is_empty());
        for name in ["Link", "../target"] {
            assert!(read_value(dir, name).is_err());
            assert!(delete(dir, name).is_err());
            assert!(save(dir, name, b"replacement", true).is_err());
        }
        assert!(dir.join("Link").is_symlink());
        let linked_dir = home.path().join("linked");
        symlink(home.path(), &linked_dir).unwrap();
        assert!(list(&linked_dir).is_err());
        assert!(read_value(&linked_dir, "target").is_err());
        assert!(delete(&linked_dir, "target").is_err());
        assert!(save(&linked_dir, "target", b"replacement", true).is_err());
        assert_eq!(fs::read(target).unwrap(), b"original");
    }
}
