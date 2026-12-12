use pontia_core::{Error, Result};
use pontia_storage_sqlite::repositories::sessions::SqliteSessionRepository;
use sqlx::SqlitePool;
use std::{
    fs::File,
    io::{Read, Seek},
    path::{Path, PathBuf},
};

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
    #[error("Image exceeds the 5 MiB preview limit")]
    ImageTooLarge,
    #[error("Unsupported preview image")]
    UnsupportedImage,
    #[error(transparent)]
    Internal(#[from] Error),
}

pub struct FileContent {
    pub file: File,
    pub size: u64,
    pub media_type: &'static str,
    pub name: String,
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

    async fn ensure_session(&self, session_id: &str) -> Result<()> {
        if !self.sessions.exists(session_id).await? {
            return Err(Error::NotFound(format!("Session {session_id} not found")));
        }
        Ok(())
    }

    pub async fn markdown_image(
        &self,
        session_id: &str,
        document: PathBuf,
        path: PathBuf,
    ) -> std::result::Result<FileContent, FileContentError> {
        let session = self
            .sessions
            .get_session(session_id)
            .await?
            .ok_or(FileContentError::NotFound)?;
        // Unregistered launch directories can also have a workspace_ref.
        let root = session
            .workspace_ref
            .filter(|_| session.workspace_id.is_some())
            .ok_or(FileContentError::Forbidden)?;
        let pontia_home = self.pontia_home.clone();
        tokio::task::spawn_blocking(move || {
            read_markdown_image(Path::new(&root), &document, &path, &pontia_home)
        })
        .await
        .map_err(|e| Error::Io(std::io::Error::other(e)))?
    }

    pub async fn path_content(
        &self,
        session_id: &str,
        path: PathBuf,
    ) -> std::result::Result<FileContent, FileContentError> {
        self.ensure_session(session_id).await?;
        if !path.is_absolute() {
            return Err(Error::Domain("An absolute file path is required".into()).into());
        }
        let pontia_home = self.pontia_home.clone();
        tokio::task::spawn_blocking(move || {
            read_content(&path, &pontia_home, std::env::home_dir().as_deref())
        })
        .await
        .map_err(|e| FileContentError::Internal(Error::Io(std::io::Error::other(e))))?
    }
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
    if let Ok(requested) = requested_relative {
        if requested != relative {
            return true;
        }
        if crate::uploads::is_completed_upload_file(&canonical_home, relative) {
            return !resolved.is_file();
        }
    }
    let mut parts = relative.iter();
    !(parts.next() == Some("bot".as_ref())
        && parts.next().is_some()
        && parts.next() == Some("AGENTS.md".as_ref())
        && parts.next().is_none())
}

fn sensitive_env_file(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        let name = name.to_string_lossy().to_ascii_lowercase();
        name == ".env"
            || (name.starts_with(".env.")
                && !matches!(
                    name.as_str(),
                    ".env.example" | ".env.sample" | ".env.template"
                ))
    })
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
                ".claude/.credentials.json",
                ".claude.json",
                ".claude/settings.json",
                ".claude/settings.local.json",
                ".codex/auth.json",
                ".codex/config.toml",
                ".pi/agent/auth.json",
                ".pi/agent/models.json",
                ".local/share/opencode/auth.json",
                ".config/opencode/opencode.json",
                ".config/opencode/opencode.jsonc",
                ".gemini/settings.json",
                ".gemini/oauth_creds.json",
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
    root: &Path,
    document: &Path,
    path: &Path,
    pontia_home: &Path,
) -> std::result::Result<FileContent, FileContentError> {
    if !document.is_absolute() || root.canonicalize().map_err(content_io_error)? != root {
        return Err(FileContentError::Forbidden);
    }
    let home = std::env::home_dir();
    let resolve = |path: &Path| {
        let resolved = resolve_content(path, pontia_home, home.as_deref())?;
        if !resolved.starts_with(root) {
            return Err(FileContentError::Forbidden);
        }
        Ok(resolved)
    };
    let markdown = resolve(document)?;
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
    let image = resolve(&markdown.with_file_name(path))?;
    let content = opened_content(&image, &image)?;
    if content.size > 5 * 1024 * 1024 {
        return Err(FileContentError::ImageTooLarge);
    }
    if !matches!(
        content.media_type,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp"
    ) {
        return Err(FileContentError::UnsupportedImage);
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
    let resolved = path.canonicalize().map_err(|error| match error.kind() {
        std::io::ErrorKind::PermissionDenied => FileContentError::Forbidden,
        _ => content_io_error(error),
    })?;
    if sensitive_env_file(path)
        || sensitive_env_file(&resolved)
        || protected_pontia_path(path, &resolved, pontia_home)
        || sensitive_path(&resolved, home)
    {
        return Err(FileContentError::Forbidden);
    }
    Ok(resolved)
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
    let (file, media_type) = open_file(resolved).map_err(content_io_error)?;
    let size = file.metadata().map_err(content_io_error)?.len();
    if size > MAX_FILE_SIZE {
        return Err(FileContentError::TooLarge);
    }
    Ok(FileContent {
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
        std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidInput => {
            FileContentError::NotFound
        }
        _ => FileContentError::Internal(error.into()),
    }
}

fn open_file(path: &Path) -> std::io::Result<(File, &'static str)> {
    use rustix::fs::{Mode, OFlags, open, openat};
    let directory_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut directory = open("/", directory_flags, Mode::empty())?;
    for component in path.parent().unwrap_or(path).components() {
        if let std::path::Component::Normal(name) = component {
            directory = openat(&directory, name, directory_flags, Mode::empty())?;
        }
    }
    let mut file = File::from(openat(
        &directory,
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
    let media_type = if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if head.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        "image/gif"
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        "application/octet-stream"
    };
    Ok((file, media_type))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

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
            ".claude/.credentials.json",
            ".claude.json",
            ".claude/settings.json",
            ".claude/settings.local.json",
            ".codex/auth.json",
            ".codex/config.toml",
            ".pi/agent/auth.json",
            ".pi/agent/models.json",
            ".local/share/opencode/auth.json",
            ".config/opencode/opencode.json",
            ".config/opencode/opencode.jsonc",
            ".gemini/settings.json",
            ".gemini/oauth_creds.json",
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
    fn protects_env_files_and_allows_examples_without_a_home_directory() {
        let root = tempfile::tempdir().unwrap();
        let runtime = root.path().join("runtime");
        for name in [
            ".env",
            ".env.local",
            ".env.production.local",
            ".ENV",
            ".env.sample.local",
        ] {
            let path = root.path().join(name);
            fs::write(&path, "secret").unwrap();
            assert!(
                matches!(
                    read_content(&path, &runtime, None),
                    Err(FileContentError::Forbidden)
                ),
                "{name}"
            );
        }
        for name in [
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
        for (name, target) in [("alias", ".env"), (".env.test", ".env.example")] {
            let path = root.path().join(name);
            symlink(target, &path).unwrap();
            assert!(matches!(
                read_content(&path, &runtime, None),
                Err(FileContentError::Forbidden)
            ));
        }
    }

    #[test]
    fn protects_bot_files_except_instructions() {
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
            "bot/example/notes.md",
            "bot/example/subdir/AGENTS.md",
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
