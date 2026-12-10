use std::{
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteGuardRoot {
    canonical_root: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteDenyReason {
    EmptyPath,
    RootUnavailable,
    BaseDirInvalid,
    DanglingSymlink,
    UnresolvablePath,
    OutsideRoot,
}

impl WriteGuardRoot {
    pub fn open(root: &Path) -> Result<Self, WriteDenyReason> {
        let canonical_root = root
            .canonicalize()
            .map_err(|_| WriteDenyReason::RootUnavailable)?;
        if !canonical_root.is_dir() {
            return Err(WriteDenyReason::RootUnavailable);
        }
        Ok(Self { canonical_root })
    }

    pub fn canonical_path(&self) -> &Path {
        &self.canonical_root
    }

    pub fn check_target(
        &self,
        base_dir: &Path,
        raw_target: &Path,
    ) -> Result<PathBuf, WriteDenyReason> {
        use WriteDenyReason::*;
        if raw_target.as_os_str().is_empty() {
            return Err(EmptyPath);
        }
        let base = base_dir.canonicalize().map_err(|_| BaseDirInvalid)?;
        if !base.is_dir() {
            return Err(BaseDirInvalid);
        }
        let mut resolved = base;
        let mut new_path = false;
        let mut is_directory = true;
        for component in raw_target.components() {
            if !is_directory {
                return Err(UnresolvablePath);
            }
            match component {
                Component::Prefix(_) | Component::RootDir => resolved.push(component),
                Component::CurDir => {}
                Component::ParentDir => {
                    resolved.pop();
                    if new_path && !resolved.starts_with(&self.canonical_root) {
                        return Err(OutsideRoot);
                    }
                }
                Component::Normal(name) => {
                    let next = resolved.join(name);
                    match fs::symlink_metadata(&next) {
                        Ok(meta) if meta.is_symlink() => {
                            // canonicalize follows the OS symlink limit before a later '..' is applied.
                            resolved = next.canonicalize().map_err(|e| match e.kind() {
                                ErrorKind::NotFound => DanglingSymlink,
                                _ => UnresolvablePath,
                            })?;
                            is_directory = fs::metadata(&resolved)
                                .map_err(|_| UnresolvablePath)?
                                .is_dir();
                        }
                        Ok(meta) => {
                            resolved = next;
                            is_directory = meta.is_dir();
                        }
                        Err(e) if e.kind() == ErrorKind::NotFound => {
                            if !resolved.starts_with(&self.canonical_root) {
                                return Err(OutsideRoot);
                            }
                            new_path = true;
                            resolved = next;
                        }
                        Err(_) => return Err(UnresolvablePath),
                    }
                }
            }
        }
        // Path::components omits trailing separators and '/.', which require a directory.
        let raw = raw_target.as_os_str().as_encoded_bytes();
        if !is_directory && (raw.ends_with(b"/") || raw.ends_with(b"/.")) {
            return Err(UnresolvablePath);
        }
        if resolved.starts_with(&self.canonical_root) {
            Ok(resolved)
        } else {
            Err(OutsideRoot)
        }
    }

    pub fn check_all<'a>(
        &self,
        base_dir: &Path,
        targets: impl IntoIterator<Item = &'a Path>,
    ) -> Result<Vec<PathBuf>, WriteDenyReason> {
        let paths: Vec<_> = targets
            .into_iter()
            .map(|target| self.check_target(base_dir, target))
            .collect::<Result<_, _>>()?;
        if paths.is_empty() {
            return Err(WriteDenyReason::EmptyPath);
        }
        Ok(paths)
    }
}
