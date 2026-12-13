use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Write},
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

pub fn directory(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    builder.mode(0o700);
    builder.recursive(true).create(path)?;
    #[cfg(unix)]
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

pub fn open(path: &Path, options: &mut OpenOptions) -> io::Result<File> {
    #[cfg(unix)]
    options.mode(0o600);
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        if !file.metadata()?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a regular file",
            ));
        }
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

pub fn append_log(path: &Path) -> io::Result<File> {
    open(path, OpenOptions::new().create(true).append(true))
}

static TEMP_SEQUENCE: AtomicUsize = AtomicUsize::new(0);

pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<(), String> {
    replace(path, contents, None)
}

pub fn write_user_settings(path: &Path, contents: &[u8]) -> Result<(), String> {
    let target = match path.symlink_metadata() {
        Ok(metadata) if metadata.is_symlink() => path
            .canonicalize()
            .map_err(|e| format!("Cannot resolve {}: {e}", path.display()))?,
        Ok(_) => path.to_owned(),
        Err(e) if e.kind() == ErrorKind::NotFound => return atomic_write(path, contents),
        Err(e) => return Err(e.to_string()),
    };
    let metadata = target.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err(format!("Expected a file at {}", target.display()));
    }
    replace(&target, contents, Some(metadata.permissions()))
}

fn replace(
    path: &Path,
    contents: &[u8],
    permissions: Option<fs::Permissions>,
) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("private file path has no parent: {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;

    for _ in 0..32 {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temp_path = parent.join(format!(
            ".pontia-private-{}-{sequence}.tmp",
            std::process::id()
        ));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            options.mode(0o600);
        }
        match options.open(&temp_path) {
            Ok(mut file) => {
                let result = (|| -> std::io::Result<()> {
                    file.write_all(contents)?;
                    if let Some(permissions) = permissions {
                        file.set_permissions(permissions)?;
                    }
                    file.sync_all()?;
                    drop(file);
                    fs::rename(&temp_path, path)?;
                    File::open(parent)?.sync_all()?;
                    Ok(())
                })();
                if let Err(error) = result {
                    let _ = fs::remove_file(&temp_path);
                    return Err(format!(
                        "failed to atomically write {}: {error}",
                        path.display()
                    ));
                }
                return Ok(());
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!(
                    "failed to create a staging file for {}: {error}",
                    path.display()
                ));
            }
        }
    }
    Err(format!(
        "failed to create a staging file for {}: too many name collisions",
        path.display()
    ))
}
