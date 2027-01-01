use pontia_core::{Error, Result};
use pontia_storage_sqlite::repositories::sessions::SqliteSessionRepository;
use sqlx::SqlitePool;
use std::{
    fs::File,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
};

const EDIT_LIMIT: u64 = 1024 * 1024;

pub const MAX_FILE_SIZE: u64 = 1 << 30;

#[derive(Debug, thiserror::Error)]
pub enum FileContentError {
    #[error("File no longer exists")]
    NotFound,
    #[error("Access to this file is forbidden")]
    Forbidden,
    #[error("File path has changed")]
    PathChanged,
    #[error("File exceeds the 1 GiB download limit")]
    TooLarge,
    #[error("File exceeds the 1 MiB edit limit")]
    EditTooLarge,
    #[error("Only UTF-8 text without NUL bytes can be edited")]
    InvalidText,
    #[error("The file has changed since it was read")]
    Conflict,
    #[error("Image exceeds the 25 MiB preview limit")]
    ImageTooLarge,
    #[error("Unsupported preview image")]
    UnsupportedImage,
    #[error(transparent)]
    Internal(#[from] Error),
}

pub struct FileContent {
    pub file: File,
    pub snapshot: Option<FileSnapshot>,
    pub size: u64,
    pub media_type: &'static str,
    pub name: String,
}

pub struct FileSnapshot {
    pub bytes: Vec<u8>,
    pub version: String,
}

const DIRECTORY_LIMIT: usize = 500;

#[derive(Debug, serde::Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PathInspection {
    File {
        media_type: &'static str,
        binary: bool,
        writable: bool,
    },
    Directory {
        entries: Vec<DirectoryEntry>,
        truncated: bool,
    },
}

#[derive(Debug, serde::Serialize)]
pub struct DirectoryEntry {
    name: String,
    path: PathBuf,
    kind: EntryKind,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum EntryKind {
    Directory,
    File,
}

#[derive(Clone)]
pub struct SessionFileService {
    sessions: SqliteSessionRepository,
    pontia_home: PathBuf,
}

impl SessionFileService {
    pub fn new(pool: SqlitePool, pontia_home: PathBuf) -> Self {
        Self {
            sessions: SqliteSessionRepository::new(pool),
            pontia_home,
        }
    }

    async fn validate_path(&self, session_id: &str, path: &Path) -> Result<Option<PathBuf>> {
        let session = self
            .sessions
            .get_session(session_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Session {session_id} not found")))?;
        if !path.is_absolute() {
            return Err(Error::Domain("An absolute file path is required".into()));
        }
        Ok(session
            .workspace_id
            .and(session.workspace_ref)
            .map(PathBuf::from))
    }

    pub async fn write_content(
        &self,
        session_id: &str,
        path: PathBuf,
        text: String,
        expected_version: String,
    ) -> std::result::Result<String, FileContentError> {
        let workspace = self
            .validate_path(session_id, &path)
            .await?
            .ok_or(FileContentError::Forbidden)?;
        let pontia_home = self.pontia_home.clone();
        tokio::task::spawn_blocking(move || {
            let home = std::env::home_dir();
            let resolved = resolve_content(&path, &pontia_home, home.as_deref())?;
            check_edit_path(&path, &resolved, &workspace, &pontia_home)?;
            replace_text(&resolved, &text, &expected_version)
        })
        .await
        .map_err(|e| Error::Io(std::io::Error::other(e)))?
    }

    pub async fn markdown_image(
        &self,
        session_id: &str,
        document: PathBuf,
        path: PathBuf,
    ) -> std::result::Result<FileContent, FileContentError> {
        if !self.sessions.exists(session_id).await? {
            return Err(FileContentError::NotFound);
        }
        if !document.is_absolute() {
            return Err(FileContentError::Forbidden);
        }
        let pontia_home = self.pontia_home.clone();
        tokio::task::spawn_blocking(move || read_markdown_image(&document, &path, &pontia_home))
            .await
            .map_err(|e| Error::Io(std::io::Error::other(e)))?
    }

    pub async fn inspect(
        &self,
        session_id: &str,
        path: PathBuf,
    ) -> std::result::Result<PathInspection, FileContentError> {
        let workspace = self.validate_path(session_id, &path).await?;
        let pontia_home = self.pontia_home.clone();
        tokio::task::spawn_blocking(move || {
            inspect_path(
                &path,
                &pontia_home,
                std::env::home_dir().as_deref(),
                workspace.as_deref(),
            )
        })
        .await
        .map_err(|e| Error::Io(std::io::Error::other(e)))?
    }

    pub async fn path_content(
        &self,
        session_id: &str,
        path: PathBuf,
    ) -> std::result::Result<FileContent, FileContentError> {
        let workspace = self.validate_path(session_id, &path).await?;
        let pontia_home = self.pontia_home.clone();
        tokio::task::spawn_blocking(move || {
            let resolved = resolve_content(&path, &pontia_home, std::env::home_dir().as_deref())?;
            let mut content = opened_content(&path, &resolved)?;
            if content.size <= EDIT_LIMIT
                && workspace.is_some_and(|root| resolved.starts_with(root))
            {
                let bytes = read_bounded(&content.file)?;
                content.size = bytes.len() as u64;
                content.snapshot = Some(FileSnapshot {
                    version: version(&bytes),
                    bytes,
                });
            }
            Ok(content)
        })
        .await
        .map_err(|e| FileContentError::Internal(Error::Io(std::io::Error::other(e))))?
    }
}

fn version(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("\"{:x}\"", Sha256::digest(bytes))
}

fn sensitive_edit_path(path: &Path) -> bool {
    private_key(path)
        || path.iter().any(|part| {
            matches!(
                part.to_str(),
                Some(".git" | ".ssh" | ".gnupg" | ".aws" | ".kube" | ".npmrc" | ".netrc")
            )
        })
        || path
            .file_name()
            .is_some_and(|name| name == ".env" || name.to_string_lossy().starts_with(".env."))
}

fn check_edit_path(
    path: &Path,
    resolved: &Path,
    workspace: &Path,
    pontia_home: &Path,
) -> std::result::Result<(), FileContentError> {
    use rustix::fs::{Access, access};
    if !workspace.is_absolute()
        || !resolved.starts_with(workspace)
        || resolved == workspace
        || sensitive_edit_path(path)
        || sensitive_edit_path(resolved)
        || resolved.starts_with(pontia_home)
        || pontia_home
            .canonicalize()
            .is_ok_and(|home| resolved.starts_with(home))
        || access(resolved, Access::WRITE_OK).is_err()
        || access(
            resolved.parent().unwrap(),
            Access::WRITE_OK | Access::EXEC_OK,
        )
        .is_err()
    {
        return Err(FileContentError::Forbidden);
    }
    Ok(())
}

fn read_bounded(file: &File) -> std::result::Result<Vec<u8>, FileContentError> {
    let mut bytes = Vec::new();
    file.take(EDIT_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(content_io_error)?;
    if bytes.len() as u64 > EDIT_LIMIT {
        return Err(FileContentError::EditTooLarge);
    }
    Ok(bytes)
}

fn editable_bytes(file: &File) -> std::result::Result<Vec<u8>, FileContentError> {
    let metadata = file.metadata().map_err(content_io_error)?;
    if metadata.len() > EDIT_LIMIT {
        return Err(FileContentError::EditTooLarge);
    }
    if metadata.permissions().readonly() {
        return Err(FileContentError::Forbidden);
    }
    let bytes = read_bounded(file)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| FileContentError::InvalidText)?;
    if text.contains('\0') {
        return Err(FileContentError::InvalidText);
    }
    if text
        .lines()
        .any(|line| line.starts_with("-----BEGIN ") && line.contains("PRIVATE KEY-----"))
    {
        return Err(FileContentError::Forbidden);
    }
    Ok(bytes)
}

fn replace_text(
    path: &Path,
    text: &str,
    expected: &str,
) -> std::result::Result<String, FileContentError> {
    use rustix::fs::{AtFlags, Mode, OFlags, openat, renameat, unlinkat};
    use std::os::unix::fs::MetadataExt;
    if text.len() as u64 > EDIT_LIMIT {
        return Err(FileContentError::EditTooLarge);
    }
    if text.contains('\0') {
        return Err(FileContentError::InvalidText);
    }
    let directory = open_directory(path.parent().unwrap()).map_err(content_io_error)?;
    let file = open_file_at(&directory, path).map_err(content_io_error)?;
    // Serialize saves to the same inode, including through symlink aliases.
    file.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => FileContentError::Conflict,
        std::fs::TryLockError::Error(error) => content_io_error(error),
    })?;
    let original = file.metadata().map_err(content_io_error)?;
    if version(&editable_bytes(&file)?) != expected {
        return Err(FileContentError::Conflict);
    }

    let temp = format!(".pontia-{}.tmp", uuid::Uuid::now_v7());
    let replacement = File::from(
        openat(
            &directory,
            &temp,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|e| content_io_error(e.into()))?,
    );
    let result = (|| {
        (&replacement)
            .write_all(text.as_bytes())
            .map_err(content_io_error)?;
        replacement
            .set_permissions(original.permissions())
            .map_err(content_io_error)?;
        replacement.sync_all().map_err(content_io_error)?;
        let current = open_file_at(&directory, path).map_err(content_io_error)?;
        let metadata = current.metadata().map_err(content_io_error)?;
        if metadata.dev() != original.dev()
            || metadata.ino() != original.ino()
            || metadata.ctime() != original.ctime()
            || metadata.ctime_nsec() != original.ctime_nsec()
        {
            return Err(FileContentError::Conflict);
        }
        renameat(&directory, &temp, &directory, path.file_name().unwrap())
            .map_err(|e| content_io_error(e.into()))
    })();
    if result.is_err()
        && let Err(error) = unlinkat(&directory, &temp, AtFlags::empty())
    {
        tracing::warn!(%error, %temp, "failed to remove temporary edit file");
    }
    result?;
    Ok(version(text.as_bytes()))
}

fn protected_pontia_path(requested: &Path, resolved: &Path, pontia_home: &Path) -> bool {
    let canonical_home = match pontia_home.canonicalize() {
        Ok(home) => home,
        Err(_) => return requested.starts_with(pontia_home) || resolved.starts_with(pontia_home),
    };
    let requested_relative = requested
        .strip_prefix(pontia_home)
        .or_else(|_| requested.strip_prefix(&canonical_home));
    let Ok(relative) = resolved.strip_prefix(&canonical_home) else {
        return requested_relative.is_ok() || resolved.starts_with(pontia_home);
    };
    if requested_relative != Ok(relative) {
        return true;
    }
    if crate::uploads::is_completed_upload_file(&canonical_home, relative) {
        return !resolved.is_file();
    }
    let mut parts = relative.iter();
    let managed = match (parts.next(), parts.next()) {
        (Some(root), Some(id)) if root == "bot" => id != "readonly",
        (Some(root), Some(_)) => root == "workspace",
        _ => false,
    };
    !managed || parts.next().is_none() || !resolved.is_file()
}

fn sensitive_path(path: &Path, home: Option<&Path>) -> bool {
    let matches = |entry: &Path| {
        path.starts_with(entry)
            || entry
                .canonicalize()
                .is_ok_and(|resolved| path.starts_with(resolved))
    };
    [
        "/etc/shadow",
        "/etc/gshadow",
        "/etc/sudoers",
        "/proc",
        "/sys",
    ]
    .iter()
    .any(|entry| matches(Path::new(entry)))
        || home.is_some_and(|home| {
            [
                ".ssh",
                ".gnupg",
                ".aws",
                ".kube",
                ".docker",
                ".azure",
                ".config/gcloud",
                ".config/gh",
                ".cargo/credentials.toml",
                ".cargo/credentials",
                ".config/git/credentials",
                ".config/glab-cli/config.yml",
                ".pgpass",
                ".my.cnf",
                ".terraform.d/credentials.tfrc.json",
                ".npmrc",
                ".netrc",
                ".pypirc",
                ".git-credentials",
                "Library/Keychains",
            ]
            .iter()
            .any(|entry| matches(&home.join(entry)))
        })
}

fn read_markdown_image(
    document: &Path,
    path: &Path,
    pontia_home: &Path,
) -> std::result::Result<FileContent, FileContentError> {
    let home = std::env::home_dir();
    let markdown = resolve_content(document, pontia_home, home.as_deref())?;
    if !markdown
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "md" | "markdown" | "mdx" | "svx"
            )
        })
    {
        return Err(FileContentError::Forbidden);
    }
    open_file(&markdown).map_err(content_io_error)?;
    let mut content = read_content(&markdown.with_file_name(path), pontia_home, home.as_deref())?;
    if content.size > IMAGE_PREVIEW_LIMIT {
        return Err(FileContentError::ImageTooLarge);
    }
    if content.media_type == "application/octet-stream" {
        if !content.name.to_ascii_lowercase().ends_with(".svg") {
            return Err(FileContentError::UnsupportedImage);
        }
        content.media_type = "image/svg+xml";
    }
    Ok(content)
}

fn read_content(
    path: &Path,
    pontia_home: &Path,
    home: Option<&Path>,
) -> std::result::Result<FileContent, FileContentError> {
    let resolved = resolve_content(path, pontia_home, home)?;
    opened_content(path, &resolved)
}

fn resolve_content(
    path: &Path,
    pontia_home: &Path,
    home: Option<&Path>,
) -> std::result::Result<PathBuf, FileContentError> {
    let resolved = path.canonicalize().map_err(content_io_error)?;
    if protected_pontia_path(path, &resolved, pontia_home) || sensitive_path(&resolved, home) {
        return Err(FileContentError::Forbidden);
    }
    Ok(resolved)
}

fn private_key(path: &Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    let name = name.to_string_lossy().to_ascii_lowercase();
    matches!(
        name.as_str(),
        "id_rsa" | "id_ed25519" | "id_dsa" | "id_ecdsa" | "id_ecdsa_sk" | "id_ed25519_sk"
    ) || [".key", ".p12", ".pfx", ".ppk"]
        .iter()
        .any(|ext| name.ends_with(ext))
}

fn inspect_path(
    path: &Path,
    pontia_home: &Path,
    home: Option<&Path>,
    workspace: Option<&Path>,
) -> std::result::Result<PathInspection, FileContentError> {
    use rustix::fs::Dir;
    let resolve = |path: &Path| {
        let resolved = resolve_content(path, pontia_home, home)?;
        if private_key(path) || private_key(&resolved) {
            return Err(FileContentError::Forbidden);
        }
        Ok(resolved)
    };
    let resolved = resolve(path)?;
    let meta = resolved.symlink_metadata().map_err(content_io_error)?;
    if meta.is_file() {
        let (file, media_type, binary) = open_file(&resolved).map_err(content_io_error)?;
        let writable = workspace.is_some_and(|root| {
            check_edit_path(path, &resolved, root, pontia_home).is_ok()
                && editable_bytes(&file).is_ok()
        });
        return Ok(PathInspection::File {
            media_type,
            binary,
            writable,
        });
    }
    if !meta.is_dir() {
        return Err(FileContentError::NotFound);
    }

    let directory = open_directory(&resolved).map_err(content_io_error)?;
    let listing = Dir::read_from(&directory).map_err(|e| content_io_error(e.into()))?;
    let mut entries = Vec::new();
    let mut truncated = false;
    for item in listing {
        let item = item.map_err(|e| content_io_error(e.into()))?;
        let Ok(name) = item.file_name().to_str() else {
            continue;
        };
        if matches!(name, "." | "..") {
            continue;
        }
        let child = path.join(name);
        let Ok(canonical) = resolve(&child) else {
            continue;
        };
        let Ok(metadata) = canonical.symlink_metadata() else {
            continue;
        };
        let kind = if metadata.is_dir() {
            EntryKind::Directory
        } else if metadata.is_file() {
            EntryKind::File
        } else {
            continue;
        };
        if entries.len() == DIRECTORY_LIMIT {
            truncated = true;
            break;
        }
        entries.push(DirectoryEntry {
            name: name.to_owned(),
            path: child,
            kind,
        });
    }
    entries.sort_unstable_by(|a, b| (&a.kind, &a.name).cmp(&(&b.kind, &b.name)));
    Ok(PathInspection::Directory { entries, truncated })
}

fn opened_content(
    path: &Path,
    resolved: &Path,
) -> std::result::Result<FileContent, FileContentError> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(FileContentError::NotFound)?
        .to_owned();
    let (file, media_type, _) = open_file(resolved).map_err(content_io_error)?;
    let size = file.metadata().map_err(content_io_error)?.len();
    if size > MAX_FILE_SIZE {
        return Err(FileContentError::TooLarge);
    }
    Ok(FileContent {
        snapshot: None,
        file,
        size,
        media_type,
        name,
    })
}

fn content_io_error(error: std::io::Error) -> FileContentError {
    if matches!(error.raw_os_error(), Some(code) if code == rustix::io::Errno::LOOP.raw_os_error() || code == rustix::io::Errno::NOTDIR.raw_os_error())
    {
        return FileContentError::PathChanged;
    }
    match error.kind() {
        std::io::ErrorKind::PermissionDenied => FileContentError::Forbidden,
        std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidInput => {
            FileContentError::NotFound
        }
        _ => FileContentError::Internal(error.into()),
    }
}

fn open_directory(path: &Path) -> std::io::Result<std::os::fd::OwnedFd> {
    use rustix::fs::{Mode, OFlags, open, openat};
    let directory_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut directory = open("/", directory_flags, Mode::empty())?;
    for component in path.components() {
        if let std::path::Component::Normal(name) = component {
            directory = openat(&directory, name, directory_flags, Mode::empty())?;
        }
    }
    Ok(directory)
}

fn open_file_at(directory: &std::os::fd::OwnedFd, path: &Path) -> std::io::Result<File> {
    use rustix::fs::{Mode, OFlags, openat};
    let file = File::from(openat(
        directory,
        path.file_name().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "Path is not a file")
        })?,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Path is not a regular file",
        ));
    }
    Ok(file)
}

fn open_file(path: &Path) -> std::io::Result<(File, &'static str, bool)> {
    let directory = open_directory(path.parent().unwrap_or(path))?;
    let mut file = open_file_at(&directory, path)?;
    let mut head = [0; 16];
    let mut read = 0;
    while read < head.len() {
        let count = file.read(&mut head[read..])?;
        if count == 0 {
            break;
        }
        read += count;
    }
    file.rewind()?;
    let head = &head[..read];
    let media_type = raster_type(head).unwrap_or("application/octet-stream");
    Ok((
        file,
        media_type,
        media_type.starts_with("image/") || head.contains(&0),
    ))
}

pub(crate) const IMAGE_PREVIEW_LIMIT: u64 = 25 * 1024 * 1024;

pub(crate) fn raster_type(head: &[u8]) -> Option<&'static str> {
    Some(if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if head.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        "image/gif"
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else if head.get(4..8) == Some(b"ftyp") && matches!(head.get(8..12), Some(b"avif" | b"avis"))
    {
        "image/avif"
    } else if head.starts_with(b"BM") {
        "image/bmp"
    } else if head.starts_with(b"\0\0\x01\0") {
        "image/x-icon"
    } else {
        return None;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    async fn editing_service(root: &Path) -> SessionFileService {
        let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
            .await
            .unwrap();
        pontia_storage_sqlite::run_migrations(&pool).await.unwrap();
        sqlx::query("INSERT INTO workspaces (workspace_id, canonical_path, display_path) VALUES ('w', ?, 'test')")
            .bind(root.to_str().unwrap()).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO sessions (session_id, client_type, state, workspace_id) VALUES ('s', 'generic', 'idle', 'w')")
            .execute(&pool).await.unwrap();
        SessionFileService::new(pool, root.join("runtime"))
    }

    #[tokio::test]
    async fn competing_edits_replace_once_and_preserve_mode() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let service = editing_service(&root).await;
        let path = root.join("script");
        fs::write(&path, "before").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o751)).unwrap();
        let mut old = File::open(&path).unwrap();
        let token = service
            .path_content("s", path.clone())
            .await
            .unwrap()
            .snapshot
            .unwrap()
            .version;
        let save =
            |text: &str| service.write_content("s", path.clone(), text.into(), token.clone());
        let results = tokio::join!(save("first"), save("second"));
        let winner = match results {
            (Ok(_), Err(FileContentError::Conflict)) => "first",
            (Err(FileContentError::Conflict), Ok(_)) => "second",
            other => panic!("unexpected save results {other:?}"),
        };
        assert_eq!(fs::read_to_string(&path).unwrap(), winner);
        assert_eq!(
            path.metadata().unwrap().permissions().mode() & 0o7777,
            0o751
        );
        let mut previous = String::new();
        old.read_to_string(&mut previous).unwrap();
        assert_eq!(previous, "before");
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn read_exceptions_and_sensitive_files_cannot_be_edited() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let service = editing_service(&root).await;
        symlink("config", root.join(".env")).unwrap();
        for (name, text) in [
            (".env", "sensitive alias"),
            ("runtime/bot/example/AGENTS.md", "instructions"),
            ("runtime/bot/example/output/report.md", "bot output"),
            ("runtime/workspace/task/output/report.md", "task output"),
            (".ssh/config", "config"),
            (".env.local", "secret"),
            ("credentials.pem", "-----BEGIN OPENSSH PRIVATE KEY-----"),
            ("readonly", "text"),
        ] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            if name == "readonly" {
                let mut permissions = path.metadata().unwrap().permissions();
                permissions.set_readonly(true);
                fs::set_permissions(&path, permissions).unwrap();
            }
            assert!(
                matches!(
                    service.inspect("s", path.clone()).await.unwrap(),
                    PathInspection::File {
                        writable: false,
                        ..
                    }
                ),
                "{name}"
            );
            let token = service
                .path_content("s", path.clone())
                .await
                .unwrap()
                .snapshot
                .unwrap()
                .version;
            assert!(
                matches!(
                    service
                        .write_content("s", path.clone(), "new".into(), token)
                        .await,
                    Err(FileContentError::Forbidden)
                ),
                "{name}"
            );
            assert_eq!(fs::read_to_string(path).unwrap(), text);
        }
    }

    #[test]
    fn inspection_lists_safe_dotfiles_and_links() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let runtime = home.join("runtime");
        for dir in ["runtime", "keys", ".hidden", "z.png", "b"] {
            fs::create_dir(home.join(dir)).unwrap();
        }
        for file in [
            "a",
            "c",
            "b/child",
            ".env.local",
            ".hidden.txt",
            "private.key",
            "id_rsa",
            "cert.PEM",
        ] {
            fs::write(home.join(file), "text").unwrap();
        }
        for (from, to) in [
            ("keys", ".ssh"),
            ("runtime", "private"),
            ("a", "link"),
            (".env.local", "env"),
            ("id_rsa", "key"),
            ("..", "outside"),
        ] {
            symlink(from, home.join(to)).unwrap();
        }
        let _socket = std::os::unix::net::UnixListener::bind(home.join("socket")).unwrap();
        let inspect = |path: &Path| inspect_path(path, &runtime, Some(home), None);
        let PathInspection::Directory { entries, truncated } = inspect(home).unwrap() else {
            panic!()
        };
        assert!(!truncated);
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            [
                ".hidden",
                "b",
                "outside",
                "z.png",
                ".env.local",
                ".hidden.txt",
                "a",
                "c",
                "cert.PEM",
                "env",
                "link"
            ]
        );
        for name in ["keys", "private", "key", "runtime", "id_rsa"] {
            assert!(
                matches!(inspect(&home.join(name)), Err(FileContentError::Forbidden)),
                "{name}"
            );
        }
        assert!(matches!(
            inspect(&home.join("socket")),
            Err(FileContentError::NotFound)
        ));
        assert!(
            matches!(inspect(&home.join("z.png")), Ok(PathInspection::Directory { entries, truncated: false }) if entries.is_empty())
        );
    }

    #[test]
    fn inspection_truncates_only_after_an_extra_visible_item() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path();
        for i in 0..DIRECTORY_LIMIT - 1 {
            fs::write(path.join(i.to_string()), "").unwrap();
        }
        for (name, expected) in [(".hidden", false), ("extra", true)] {
            fs::write(path.join(name), "").unwrap();
            let PathInspection::Directory { entries, truncated } =
                inspect_path(path, &path.join("runtime"), None, None).unwrap()
            else {
                panic!()
            };
            assert_eq!(entries.len(), DIRECTORY_LIMIT);
            assert_eq!(truncated, expected);
        }
    }

    #[test]
    fn protects_credentials_and_keeps_preview_paths_readable() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("user");
        let runtime = home.join(".pontia");
        for relative in [
            ".pontia/state/runtime.log",
            ".pontia/secrets/Dev.json",
            ".ssh/id_ed25519",
            ".gnupg/key",
            ".aws/config",
            ".kube/config",
            ".docker/config.json",
            ".azure/token",
            ".config/gcloud/token",
            ".config/gh/hosts.yml",
            "Library/Keychains/login.keychain-db",
            ".cargo/credentials.toml",
            ".cargo/credentials",
            ".config/git/credentials",
            ".config/glab-cli/config.yml",
            ".pgpass",
            ".my.cnf",
            ".terraform.d/credentials.tfrc.json",
            ".npmrc",
            ".netrc",
            ".pypirc",
            ".git-credentials",
        ] {
            let path = home.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"secret").unwrap();
            assert!(
                matches!(
                    read_content(&path, &runtime, Some(&home)),
                    Err(FileContentError::Forbidden)
                ),
                "{relative}"
            );
        }
        for path in [
            home.join("Pontia/report.md"),
            home.join(".claude/.credentials.json"),
            home.join(".claude.json"),
            home.join(".claude/settings.json"),
            home.join(".claude/settings.local.json"),
            home.join(".codex/auth.json"),
            home.join(".codex/config.toml"),
            home.join(".pi/agent/auth.json"),
            home.join(".pi/agent/models.json"),
            home.join(".local/share/opencode/auth.json"),
            home.join(".config/opencode/opencode.json"),
            home.join(".config/opencode/opencode.jsonc"),
            home.join(".gemini/settings.json"),
            home.join(".gemini/oauth_creds.json"),
            home.join(".ssh-backup/report"),
            root.path().join("ordinary"),
        ] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"preview").unwrap();
            let mut preview = read_content(&path, &runtime, Some(&home)).unwrap();
            let mut bytes = Vec::new();
            preview.file.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, b"preview");
        }
    }

    #[test]
    fn allows_workspace_env_files() {
        let root = tempfile::tempdir().unwrap();
        let runtime = root.path().join("runtime");
        for name in [
            ".env",
            ".env.production.local",
            ".env.example",
            ".env.sample",
            ".env.template",
            ".environment",
        ] {
            let path = root.path().join(name);
            fs::write(&path, "example").unwrap();
            let preview = read_content(&path, &runtime, None).unwrap();
            assert_eq!(preview.name, name);
        }
    }

    #[test]
    fn restricts_managed_reads_to_files_inside_each_bot_or_task() {
        let root = tempfile::tempdir().unwrap();
        let runtime = root.path().join("runtime");
        let alias = root.path().join("pontia-home");
        symlink(&runtime, &alias).unwrap();
        let bot = runtime.join("bot/example");
        fs::create_dir_all(&bot).unwrap();
        fs::write(bot.join("AGENTS.md"), "bot preferences").unwrap();
        let mut preview = read_content(&alias.join("bot/example/AGENTS.md"), &alias, None).unwrap();
        let mut text = String::new();
        preview.file.read_to_string(&mut text).unwrap();
        assert_eq!(text, "bot preferences");

        for relative in [
            "state/control-plane.db",
            "private.key",
            "config.toml",
            "credentials.json",
            "bot/USER.md",
            "bot/AGENTS.md",
            "bot/readonly/data",
            "workspace/report.md",
            "workspace-other/task/report.md",
            "secrets/token",
            "other/example/AGENTS.md",
        ] {
            let path = runtime.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "private").unwrap();
            assert!(
                matches!(
                    read_content(&path, &alias, None),
                    Err(FileContentError::Forbidden)
                ),
                "{relative}"
            );
        }
        for parent in ["bot", "workspace"] {
            let directory = runtime.join(parent).join("first");
            let other = runtime.join(parent).join("second");
            fs::create_dir_all(&directory).unwrap();
            fs::create_dir_all(&other).unwrap();
            fs::write(other.join("report.md"), "other").unwrap();
            symlink(&other, directory.join("link")).unwrap();
            symlink(runtime.join("secrets"), directory.join("private")).unwrap();
            symlink(runtime.join("state/control-plane.db"), directory.join("db")).unwrap();
            symlink(&other, runtime.join(parent).join("alias")).unwrap();
            for path in [
                directory.clone(),
                directory.join("../second/report.md"),
                directory.join("link/report.md"),
                directory.join("private/token"),
                directory.join("db"),
                runtime.join(parent).join("alias/report.md"),
            ] {
                assert!(
                    matches!(
                        inspect_path(&path, &alias, None, None),
                        Err(FileContentError::Forbidden)
                    ),
                    "{path:?}"
                );
                assert!(
                    matches!(
                        read_content(&path, &alias, None),
                        Err(FileContentError::Forbidden)
                    ),
                    "{path:?}"
                );
            }
        }
        let outside = root.path().join("outside");
        fs::write(&outside, "outside").unwrap();
        for (id, target) in [
            ("internal-link", runtime.join("private.key")),
            ("external-link", outside),
        ] {
            let directory = runtime.join("bot").join(id);
            fs::create_dir(&directory).unwrap();
            let link = directory.join("AGENTS.md");
            symlink(target, &link).unwrap();
            assert!(
                matches!(
                    read_content(&link, &alias, None),
                    Err(FileContentError::Forbidden)
                ),
                "{id}"
            );
        }
        assert!(matches!(
            read_content(&bot.join("../../private.key"), &alias, None),
            Err(FileContentError::Forbidden)
        ));
    }

    #[test]
    fn only_completed_direct_upload_files_are_readable_under_state() {
        use sha2::{Digest, Sha256};

        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("runtime");
        let uploads = home.join("state/uploads");
        let id = uuid::Uuid::new_v4();
        let upload = uploads.join(id.to_string());
        let files = upload.join("files");
        fs::create_dir(&home).unwrap();
        let service = crate::uploads::UploadService::new(home.clone());
        let key = id.to_string();
        service
            .create(
                &key,
                "笔记.md".into(),
                5,
                format!("{:x}", Sha256::digest(b"notes")),
            )
            .unwrap();
        service.append(&key, 0, b"notes").unwrap();
        let file = files.join("笔记.md");
        assert!(matches!(
            read_content(&file, &home, None),
            Err(FileContentError::Forbidden)
        ));
        service.complete(&key).unwrap();
        let mut preview = read_content(&file, &home, None).unwrap();
        let mut text = String::new();
        preview.file.read_to_string(&mut text).unwrap();
        assert_eq!(text, "notes");

        let record = upload.join("record.json");
        let nested = files.join("nested/notes.md");
        let invalid = uploads.join("not-a-uuid/files/notes.md");
        let compact = uploads.join(id.simple().to_string()).join("files/notes.md");
        let outside = root.path().join("outside");
        let sibling = files.join("other.md");
        for path in [&sibling, &nested, &invalid, &compact, &outside] {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "private").unwrap();
        }
        let alias = root.path().join("alias");
        symlink(&file, &alias).unwrap();
        symlink(&file, files.join("link")).unwrap();
        symlink(&outside, files.join("external")).unwrap();
        symlink(&record, files.join("metadata")).unwrap();
        for path in [
            upload,
            files.clone(),
            files.join("nested"),
            record.clone(),
            sibling,
            nested,
            invalid,
            compact,
            alias,
            files.join("link"),
            files.join("external"),
            files.join("metadata"),
            files.join("../record.json"),
            files.join("nested/../笔记.md"),
        ] {
            assert!(
                matches!(
                    read_content(&path, &home, None),
                    Err(FileContentError::Forbidden)
                ),
                "{}",
                path.display()
            );
        }
        fs::write(&record, "invalid").unwrap();
        assert!(matches!(
            read_content(&file, &home, None),
            Err(FileContentError::Forbidden)
        ));
        fs::remove_file(record).unwrap();
        assert!(matches!(
            read_content(&file, &home, None),
            Err(FileContentError::Forbidden)
        ));
        assert!(matches!(
            read_content(&files.join("gone"), &home, None),
            Err(FileContentError::NotFound)
        ));
    }

    #[test]
    fn protects_system_paths() {
        for path in [
            "/etc/shadow",
            "/etc/gshadow",
            "/etc/sudoers",
            "/proc/cpuinfo",
            "/sys/kernel/uevent_seqnum",
        ] {
            assert!(sensitive_path(Path::new(path), None), "{path}");
        }
    }

    #[test]
    fn checks_resolved_paths_and_symlinked_sensitive_directories() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let runtime = home.join(".pontia");
        let keys = home.join("keys");
        fs::create_dir(&keys).unwrap();
        fs::write(keys.join("key"), b"secret").unwrap();
        symlink(&keys, home.join(".ssh")).unwrap();
        symlink(home.join(".ssh"), home.join("shortcut")).unwrap();
        fs::create_dir(home.join("project")).unwrap();
        for path in [
            home.join("shortcut/key"),
            home.join("project/../.ssh/key"),
            keys.join("key"),
        ] {
            assert!(
                matches!(
                    read_content(&path, &runtime, Some(home)),
                    Err(FileContentError::Forbidden)
                ),
                "{}",
                path.display()
            );
        }
    }
}
