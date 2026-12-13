use pontia_agent_control::client_contract::{PreparedClientUninstall, install::link_target};
use pontia_runtime::local_service::CommandRunner;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

struct ManagedLink {
    root: PathBuf,
    relative: &'static str,
    target: PathBuf,
    remove_empty_parents: bool,
}

pub(super) fn prepare(
    root: &Path,
    home: &Path,
) -> Result<Vec<Box<dyn PreparedClientUninstall>>, String> {
    let mut clients: Vec<Box<dyn PreparedClientUninstall>> = Vec::new();
    for link in [
        ManagedLink {
            root: root.into(),
            relative: "tools/bin/grok",
            target: home.join(".grok/bin/grok"),
            remove_empty_parents: false,
        },
        ManagedLink {
            root: root.into(),
            relative: "clients/antigravity/antigravity-cli/antigravity-oauth-token",
            target: home.join(".gemini/antigravity-cli/antigravity-oauth-token"),
            remove_empty_parents: true,
        },
    ] {
        if link.matches()? {
            clients.push(Box::new(link));
        }
    }
    Ok(clients)
}

impl ManagedLink {
    fn matches(&self) -> Result<bool, String> {
        Ok(link_target(&self.root, Path::new(self.relative))?.as_ref() == Some(&self.target))
    }
}

impl PreparedClientUninstall for ManagedLink {
    fn summary(&self) -> Vec<String> {
        vec![format!(
            "Remove Pontia-managed link: {}",
            self.root.join(self.relative).display()
        )]
    }

    fn uninstall(&self, _: &dyn CommandRunner) -> Result<(), String> {
        let path = self.root.join(self.relative);
        if !self.matches()? {
            return Err(format!("Link changed during uninstall: {}", path.display()));
        }
        fs::remove_file(&path).map_err(|e| e.to_string())?;
        if self.remove_empty_parents {
            for dir in path.ancestors().skip(1).take(2) {
                match fs::remove_dir(dir) {
                    Ok(()) => (),
                    Err(e) if e.kind() == io::ErrorKind::DirectoryNotEmpty => break,
                    Err(e) => return Err(e.to_string()),
                }
            }
        }
        Ok(())
    }
}
