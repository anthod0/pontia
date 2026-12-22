use pontia_agent_control::client_contract::PreparedClientUninstall;
use pontia_agent_control::client_contract::install::ManagedTool;
use pontia_runtime::local_service::CommandRunner;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

struct Uninstall(ManagedTool);

pub(super) fn prepare(
    vars: &HashMap<String, String>,
    user_home: &Path,
) -> Result<Option<Box<dyn PreparedClientUninstall>>, String> {
    let root = vars
        .get("PONTIA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| user_home.join(".pontia"));
    let Some(tool) = ManagedTool::inspect(&root, "codex")? else {
        return Ok(None);
    };
    Ok(Some(Box::new(Uninstall(tool))))
}

impl PreparedClientUninstall for Uninstall {
    fn summary(&self) -> Vec<String> {
        vec![self.0.summary()]
    }

    fn uninstall(&self, _: &dyn CommandRunner) -> Result<(), String> {
        self.0.uninstall()
    }
}
