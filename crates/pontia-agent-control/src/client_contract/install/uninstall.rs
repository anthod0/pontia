use super::ManagedInstall;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub fn link_target(root: &Path, relative: &Path) -> Result<Option<PathBuf>, String> {
    let path = root.join(relative);
    if path
        .ancestors()
        .skip(1)
        .take_while(|p| *p != root)
        .any(Path::is_symlink)
    {
        return Ok(None);
    }
    match fs::read_link(&path) {
        Ok(target) => Ok(Some(target)),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidInput
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(format!("Cannot inspect {}: {e}", path.display())),
    }
}

#[derive(PartialEq)]
pub struct ManagedTool {
    home: PathBuf,
    binary: &'static str,
    directory: bool,
    link: bool,
}

impl ManagedTool {
    pub fn inspect(home: &Path, binary: &'static str) -> Result<Option<Self>, String> {
        let tools = home.join("tools");
        let root = tools.join(binary);
        if tools.is_symlink() || root.is_symlink() {
            return Ok(None);
        }
        let entry = Path::new("node_modules/.bin").join(binary);
        let relative = Path::new("..").join(binary);
        let target = link_target(home, &Path::new("tools/bin").join(binary))?;
        let legacy = target.as_deref() == Some(&relative.join(&entry));
        let link = legacy || target.as_deref() == Some(&relative.join("current").join(&entry));
        let manifest = root.join("install.json");
        let directory = if manifest
            .try_exists()
            .map_err(|e| format!("Cannot inspect {}: {e}", manifest.display()))?
        {
            let path = manifest.canonicalize().map_err(|e| e.to_string())?;
            if path.starts_with(root.canonicalize().map_err(|e| e.to_string())?) && path.is_file() {
                let bytes =
                    fs::read(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
                serde_json::from_slice::<ManagedInstall>(&bytes)
                    .is_ok_and(|m| m.client == binary && m.binary == binary)
            } else {
                false
            }
        } else {
            legacy
                && !manifest.is_symlink()
                && root
                    .join(entry)
                    .canonicalize()
                    .is_ok_and(|exe| root.canonicalize().is_ok_and(|dir| exe.starts_with(dir)))
        };
        Ok((directory || link).then_some(Self {
            home: home.into(),
            binary,
            directory,
            link,
        }))
    }

    pub fn summary(&self) -> String {
        format!(
            "Remove Pontia-managed {} installation from {}",
            self.binary,
            self.home.join("tools").display()
        )
    }

    pub fn uninstall(&self) -> Result<(), String> {
        if Self::inspect(&self.home, self.binary)?.as_ref() != Some(self) {
            return Err(format!(
                "Managed {} installation changed during uninstall",
                self.binary
            ));
        }
        if self.directory {
            fs::remove_dir_all(self.home.join("tools").join(self.binary))
                .map_err(|e| e.to_string())?;
        }
        if self.link {
            fs::remove_file(self.home.join("tools/bin").join(self.binary))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
