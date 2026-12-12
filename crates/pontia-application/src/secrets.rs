use pontia_core::{Error, Result};
use rustix::{
    fs::{self as at, AtFlags, Dir, FileType, Mode, OFlags},
    io::Errno,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BinaryHeap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path},
    sync::Mutex,
    time::SystemTime,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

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

const OPEN: OFlags = OFlags::NOFOLLOW.union(OFlags::CLOEXEC);

// NOFOLLOW protects only the last component of each open. Keep the final
// directory pinned through lookup, mutation and sync.
fn directory(path: &Path, create: bool) -> io::Result<File> {
    if path.as_os_str().is_empty() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let flags = OPEN | OFlags::RDONLY | OFlags::DIRECTORY;
    let mut dir = at::open(
        if path.is_absolute() { "/" } else { "." },
        flags,
        Mode::empty(),
    )?;
    for component in path.components() {
        if matches!(component, Component::RootDir | Component::CurDir) {
            continue;
        }
        let name = component.as_os_str();
        dir = match at::openat(&dir, name, flags, Mode::empty()) {
            Err(Errno::NOENT) if create => {
                match at::mkdirat(&dir, name, Mode::RWXU) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(error) => return Err(error.into()),
                }
                at::openat(&dir, name, flags, Mode::empty())?
            }
            result => result?,
        };
    }
    Ok(dir.into())
}

fn file_type(dir: &File, name: &str) -> io::Result<Option<FileType>> {
    match at::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => Ok(Some(FileType::from_raw_mode(stat.st_mode))),
        Err(Errno::NOENT) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn visit_names(dir: &File, filter: Option<&str>, mut visit: impl FnMut(&str)) -> io::Result<()> {
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if filter.is_none_or(|filter| name.eq_ignore_ascii_case(filter))
            && validated_name(name).is_ok_and(|valid| valid == name)
            && file_type(dir, name)? == Some(FileType::RegularFile)
        {
            visit(name);
        }
    }
    Ok(())
}

fn find(dir: &File, name: &str) -> Result<Option<String>> {
    let mut best = None;
    visit_names(dir, Some(name), |candidate| {
        let key = (candidate != name, candidate.to_owned());
        if best.as_ref().is_none_or(|old| &key < old) {
            best = Some(key);
        }
    })?;
    Ok(best.map(|(_, name)| name))
}

fn existing(path: &Path, input: &str) -> Result<(File, String)> {
    let input = validated_name(input)?;
    let missing = || Error::NotFound("Secret not found".into());
    let dir = match directory(path, false) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(missing()),
        result => result?,
    };
    let name = find(&dir, input)?.ok_or_else(missing)?;
    Ok((dir, name))
}

fn read(dir: &File, name: &str) -> Result<(fs::Metadata, Vec<u8>)> {
    let fd = at::openat(
        dir,
        name,
        OPEN | OFlags::RDONLY | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    let file = File::from(fd);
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

#[derive(Default, Deserialize)]
pub struct ListOptions {
    pub limit: Option<usize>,
    pub cursor: Option<String>,
    pub name: Option<String>,
}

#[derive(Default, Serialize)]
pub struct SecretPage {
    pub secrets: Vec<Secret>,
    pub next_cursor: Option<String>,
}

pub fn list(dir: &Path, options: ListOptions) -> Result<SecretPage> {
    let limit = options.limit.unwrap_or(50);
    if !(1..=200).contains(&limit) {
        return Err(Error::Domain("limit must be from 1 to 200".into()));
    }
    let cursor = options
        .cursor
        .map(|name| {
            if validated_name(&name)? != name {
                return Err(Error::Domain("Invalid secret cursor".into()));
            }
            Ok((name.to_ascii_lowercase(), name))
        })
        .transpose()?;
    let filter = options.name.as_deref().map(validated_name).transpose()?;
    let directory = match directory(dir, false) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(SecretPage::default()),
        result => result?,
    };
    // Directory order is arbitrary. Keep only this page and one lookahead name.
    let mut candidates = BinaryHeap::new();
    visit_names(&directory, filter, |name| {
        let key = (name.to_ascii_lowercase(), name.to_owned());
        if cursor.as_ref().is_none_or(|after| &key > after) {
            candidates.push(key);
            if candidates.len() > limit + 1 {
                candidates.pop();
            }
        }
    })?;
    // Advance past unreadable files too, even if the entire page was skipped.
    let next_cursor = if candidates.len() > limit {
        candidates.pop();
        candidates.peek().map(|(_, name)| name.clone())
    } else {
        None
    };
    let mut secrets = Vec::new();
    for (_, name) in candidates.into_sorted_vec() {
        if let Ok((metadata, bytes)) = read(&directory, &name) {
            secrets.push(describe(dir, name, metadata, &bytes)?);
        }
    }
    Ok(SecretPage {
        secrets,
        next_cursor,
    })
}

pub fn read_value(dir: &Path, input: &str) -> Result<Vec<u8>> {
    let (directory, name) = existing(dir, input)?;
    Ok(read(&directory, &name)?.1)
}

pub fn save(dir: &Path, input: &str, value: &[u8], overwrite: bool) -> Result<Secret> {
    if value.is_empty() || value.len() > MAX_SECRET_BYTES {
        return Err(Error::Domain("Secret must contain 1 to 65536 bytes".into()));
    }
    let input = validated_name(input)?;
    let _guard = MUTATIONS.lock().unwrap();
    let directory = directory(dir, true)?;
    let name = find(&directory, input)?.unwrap_or_else(|| input.to_owned());
    match file_type(&directory, &name)? {
        None => {}
        Some(FileType::RegularFile) if overwrite => {}
        Some(_) => {
            return Err(Error::Conflict {
                code: "secret_exists",
                message: "A secret with this name already exists".into(),
            });
        }
    }
    let metadata = atomic_write(&directory, &name, value)?;
    describe(dir, name, metadata, value)
}

fn atomic_write(dir: &File, name: &str, value: &[u8]) -> io::Result<fs::Metadata> {
    at::fchmod(dir, Mode::RWXU)?;
    let temp = format!(".secret-{}", Uuid::now_v7());
    let mut file = File::from(at::openat(
        dir,
        &temp,
        OPEN | OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY,
        Mode::RUSR | Mode::WUSR,
    )?);
    let result = (|| -> io::Result<()> {
        file.write_all(value)?;
        file.sync_all()?;
        at::renameat(dir, &temp, dir, name)?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = at::unlinkat(dir, &temp, AtFlags::empty());
        return Err(error);
    }
    dir.sync_all()?;
    file.metadata()
}

pub fn delete(dir: &Path, input: &str) -> Result<()> {
    let _guard = MUTATIONS.lock().unwrap();
    let (directory, name) = existing(dir, input)?;
    remove(&directory, &name)?;
    Ok(())
}

fn remove(dir: &File, name: &str) -> io::Result<()> {
    at::unlinkat(dir, name, AtFlags::empty())?;
    dir.sync_all()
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
        assert!(
            list(dir, ListOptions::default())
                .unwrap()
                .secrets
                .is_empty()
        );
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
        let rows = list(dir, ListOptions::default()).unwrap().secrets;
        assert_eq!(
            rows.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["alpha", "Zoo"]
        );
        assert_eq!(rows[0].updated_at, "1970-01-01T00:00:00Z");
        assert_eq!(rows[0].masked_preview, "12••••89");
        fs::write(&path, b"987654321").unwrap();
        assert_eq!(
            list(dir, ListOptions::default()).unwrap().secrets[0].masked_preview,
            "98••••21"
        );
        fs::remove_file(path).unwrap();
        assert!(matches!(read_value(dir, "alpha"), Err(Error::NotFound(_))));
        assert_eq!(list(dir, ListOptions::default()).unwrap().secrets.len(), 1);
    }

    #[test]
    fn pages_past_unreadable_files_and_deleted_cursors() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        for name in ["Zoo", "Apple"] {
            fs::write(dir.join(name), b"value").unwrap();
        }
        fs::write(dir.join("A"), vec![0; MAX_SECRET_BYTES + 1]).unwrap();
        let page = |cursor| {
            list(
                dir,
                ListOptions {
                    limit: Some(1),
                    cursor,
                    name: None,
                },
            )
            .unwrap()
        };
        let first = page(None);
        assert!(first.secrets.is_empty());
        assert_eq!(first.next_cursor.as_deref(), Some("A"));
        let second = page(first.next_cursor);
        assert_eq!(second.secrets[0].name, "Apple");
        fs::remove_file(dir.join("Apple")).unwrap();
        fs::write(dir.join("apple"), b"value").unwrap();
        let third = page(second.next_cursor);
        assert_eq!(third.secrets[0].name, "apple");
        let last = page(third.next_cursor);
        assert_eq!(last.secrets[0].name, "Zoo");
        assert!(last.next_cursor.is_none());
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
    fn refuses_symlinked_ancestors_even_when_creating_directories() {
        use std::os::unix::fs::symlink;
        let home = tempfile::tempdir().unwrap();
        let outside = home.path().join("outside");
        fs::create_dir(&outside).unwrap();
        let link = home.path().join("link");
        symlink(&outside, &link).unwrap();
        let dir = link.join("secrets");
        assert!(save(&dir, "Token", b"new", false).is_err());
        assert!(!outside.join("secrets").exists());

        let real = outside.join("secrets");
        save(&real, "Token", b"original", false).unwrap();
        assert!(list(&dir, ListOptions::default()).is_err());
        assert!(read_value(&dir, "Token").is_err());
        assert!(save(&dir, "Token", b"new", true).is_err());
        assert!(delete(&dir, "Token").is_err());
        assert_eq!(fs::read(real.join("Token")).unwrap(), b"original");
    }

    #[test]
    fn mutations_stay_in_open_directory_after_symlink_swap() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("nested/secrets");
        let moved = home.path().join("moved");
        let outside = home.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::set_permissions(&outside, fs::Permissions::from_mode(0o750)).unwrap();
        fs::write(outside.join("Token"), b"untouched").unwrap();
        assert!(matches!(delete(&dir, "Token"), Err(Error::NotFound(_))));
        save(&dir, "Token", b"original", false).unwrap();
        let (handle, name) = existing(&dir, "token").unwrap();

        fs::rename(&dir, &moved).unwrap();
        symlink(&outside, &dir).unwrap();
        let metadata = atomic_write(&handle, &name, b"new").unwrap();
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        assert_eq!(
            fs::metadata(&moved).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(fs::read(moved.join("Token")).unwrap(), b"new");
        remove(&handle, &name).unwrap();
        assert_eq!(fs::read_dir(moved).unwrap().count(), 0);
        assert_eq!(
            fs::metadata(&outside).unwrap().permissions().mode() & 0o777,
            0o750
        );
        assert_eq!(fs::read(outside.join("Token")).unwrap(), b"untouched");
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
        assert!(
            list(dir, ListOptions::default())
                .unwrap()
                .secrets
                .is_empty()
        );
        for name in ["Link", "../target"] {
            assert!(read_value(dir, name).is_err());
            assert!(delete(dir, name).is_err());
            assert!(save(dir, name, b"replacement", true).is_err());
        }
        assert!(dir.join("Link").is_symlink());
        let linked_dir = home.path().join("linked");
        symlink(home.path(), &linked_dir).unwrap();
        assert!(list(&linked_dir, ListOptions::default()).is_err());
        assert!(read_value(&linked_dir, "target").is_err());
        assert!(delete(&linked_dir, "target").is_err());
        assert!(save(&linked_dir, "target", b"replacement", true).is_err());
        assert_eq!(fs::read(target).unwrap(), b"original");
    }
}
