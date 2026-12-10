use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Component, Path},
};

use pontia_core::{Error, Result};

pub struct LaunchFile {
    pub path: &'static str,
    pub contents: &'static str,
}

impl LaunchFile {
    pub fn install(&self, directory: &Path) -> Result<()> {
        install_launch_file(directory, self.path, self.contents.as_bytes())
    }
}

pub fn install_launch_file(directory: &Path, relative_path: &str, contents: &[u8]) -> Result<()> {
    let relative = Path::new(relative_path);
    if relative.file_name().is_none()
        || !relative
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(Error::Domain(format!(
            "Invalid launch file path: {relative_path}"
        )));
    }
    let root = directory.canonicalize()?;
    let mut parent = root.clone();
    for component in relative.parent().unwrap().components() {
        parent.push(component.as_os_str());
        match fs::create_dir(&parent) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        if !parent.canonicalize()?.starts_with(&root) {
            return Err(Error::Domain(format!(
                "Launch file outside the launch directory: {relative_path}"
            )));
        }
    }
    let target = root.join(relative);
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(contents)?;
    file.persist(target).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn dynamic_contents_replace_files_within_launch_directory() {
        let directory = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let path = "hooks/config";
        install_launch_file(directory.path(), path, b"initial").unwrap();
        let contents = directory.path().as_os_str().as_encoded_bytes();
        install_launch_file(directory.path(), path, contents).unwrap();
        assert_eq!(fs::read(directory.path().join(path)).unwrap(), contents);
        std::os::unix::fs::symlink(outside.path(), directory.path().join("link")).unwrap();
        for path in ["link/file", "../file", "/file"] {
            assert!(install_launch_file(directory.path(), path, contents).is_err());
        }
        assert!(!outside.path().join("file").exists());
    }
}
