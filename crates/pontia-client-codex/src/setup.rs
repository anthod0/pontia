use std::{
    collections::HashMap,
    ffi::OsStr,
    path::{Path, PathBuf},
};

use pontia_agent_control::client_contract::{
    ClientIntegration, ClientOperation, ClientSetup, DetectionContext, PreparedClientIntegration,
    PreparedClientUninstall,
};
use pontia_runtime::local_service::{CommandOutput, CommandRunner, DefinitionStore};

mod uninstall;

pub fn integration() -> std::sync::Arc<dyn ClientIntegration> {
    std::sync::Arc::new(CodexIntegration)
}

struct CodexIntegration;

impl ClientIntegration for CodexIntegration {
    fn prepare_uninstall(
        &self,
        vars: &HashMap<String, String>,
        user_home: &Path,
        _: &dyn CommandRunner,
    ) -> Result<Option<Box<dyn PreparedClientUninstall>>, String> {
        uninstall::prepare(vars, user_home)
    }
    fn client_type(&self) -> &'static str {
        "codex"
    }
    fn detect(
        &self,
        context: &pontia_agent_control::client_contract::DetectionContext<'_>,
    ) -> pontia_agent_control::client_contract::ClientDetection {
        detect(context)
    }
    fn detect_setup_passive<'a>(
        &'a self,
        _: &'a DetectionContext<'_>,
    ) -> ClientOperation<'a, ClientSetup> {
        Box::pin(async { Ok(ClientSetup::NotRequired) })
    }
    fn skipped_summary(&self) -> Vec<String> {
        vec!["Skip Codex".into()]
    }
    fn service_path_variables(&self) -> &'static [&'static str] {
        &["CODEX_HOME"]
    }
    fn prepare(
        &self,
        vars: &HashMap<String, String>,
        user_home: &Path,
        runner: &dyn CommandRunner,
    ) -> Result<Box<dyn PreparedClientIntegration>, String> {
        Ok(Box::new(inspect(vars, user_home, runner)?))
    }
}

impl PreparedClientIntegration for CodexSetup {
    fn summary(&self) -> Vec<String> {
        vec![
            format!("Codex executable: {}", self.executable.display()),
            format!("CODEX_HOME: {}", self.home.display()),
        ]
    }
    fn preflight(&self, _runner: &dyn CommandRunner) -> Result<(), String> {
        Ok(())
    }
    fn install(&self, _: &dyn CommandRunner, _: &dyn DefinitionStore) -> Result<(), String> {
        Ok(())
    }
    fn completion(&self) -> &'static str {
        "Checked Codex executable and home"
    }
    fn service_environment_paths(&self) -> Vec<(String, PathBuf)> {
        vec![("CODEX_HOME".into(), self.home.clone())]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexSetup {
    pub executable: PathBuf,
    pub home: PathBuf,
}

pub fn inspect<R: CommandRunner + ?Sized>(
    vars: &HashMap<String, String>,
    user_home: &Path,
    runner: &R,
) -> Result<CodexSetup, String> {
    let pontia_home = vars
        .get("PONTIA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| user_home.join(".pontia"));
    let search_path = pontia_runtime::executable::effective_search_path(
        vars.get("PATH").map(OsStr::new),
        Some(user_home),
        Some(&pontia_home),
    );
    let executable = resolve_executable(search_path, &pontia_home)?;
    let home = resolve_codex_home(vars, user_home)?;
    let environment = codex_environment(&home)?;
    let program = utf8_path(&executable, "Codex executable")?;

    require_command(
        runner.run_with_env(program, &["--version".to_string()], &environment)?,
        program,
        &["--version"],
        "Codex executable check",
    )?;
    Ok(CodexSetup { executable, home })
}

pub(crate) fn detect(
    context: &pontia_agent_control::client_contract::DetectionContext<'_>,
) -> pontia_agent_control::client_contract::ClientDetection {
    use pontia_agent_control::client_contract::ClientDetection;
    match find_executable(context.search_path(), context.pontia_home) {
        Ok(Some(path)) => ClientDetection::detected(path.display().to_string()),
        Ok(None) => ClientDetection::not_detected(),
        Err(error) => ClientDetection::unknown(error),
    }
}

pub(crate) fn resolve_executable(
    search_path: Vec<PathBuf>,
    pontia_home: &Path,
) -> Result<PathBuf, String> {
    find_executable(search_path, pontia_home)?
        .ok_or_else(|| "Codex must be installed and executable on PATH".to_string())
}

pub(crate) fn find_executable(
    search_path: Vec<PathBuf>,
    pontia_home: &Path,
) -> Result<Option<PathBuf>, String> {
    let legacy_bin = pontia_home.join("bin");
    pontia_runtime::executable::find_matching(
        "codex",
        search_path.into_iter().filter(|dir| dir != &legacy_bin),
        |_| Ok(true),
    )
}

fn resolve_codex_home(vars: &HashMap<String, String>, user_home: &Path) -> Result<PathBuf, String> {
    let configured = vars
        .get("CODEX_HOME")
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| user_home.join(".codex"));
    if !configured.is_absolute() {
        return Err(format!(
            "CODEX_HOME must be an absolute path: {}",
            configured.display()
        ));
    }
    match configured.metadata() {
        Ok(metadata) if !metadata.is_dir() => Err(format!(
            "CODEX_HOME must be a directory: {}",
            configured.display()
        )),
        Ok(_) => configured.canonicalize().map_err(|error| {
            format!(
                "failed to resolve CODEX_HOME {}: {error}",
                configured.display()
            )
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(configured),
        Err(error) => Err(format!(
            "failed to inspect CODEX_HOME {}: {error}",
            configured.display()
        )),
    }
}

fn codex_environment(home: &Path) -> Result<Vec<(String, String)>, String> {
    Ok(vec![(
        "CODEX_HOME".to_string(),
        utf8_path(home, "CODEX_HOME")?.to_string(),
    )])
}

fn require_command(
    output: CommandOutput,
    program: &str,
    args: &[&str],
    step: &str,
) -> Result<(), String> {
    if output.code == 0 {
        return Ok(());
    }
    let detail = if output.stderr.trim().is_empty() {
        output.stdout.trim()
    } else {
        output.stderr.trim()
    };
    Err(format!(
        "{step} failed: {program} {} exited with code {}: {detail}",
        args.join(" "),
        output.code
    ))
}

fn utf8_path<'a>(path: &'a Path, description: &str) -> Result<&'a str, String> {
    path.to_str()
        .ok_or_else(|| format!("{description} is not valid UTF-8: {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_executable_skips_pontia_bin_even_when_first_on_path() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("custom pontia");
        let legacy = home.join("bin");
        let native = root.path().join("native");
        for dir in [&legacy, &native] {
            std::fs::create_dir_all(dir).unwrap();
            std::os::unix::fs::symlink("/bin/true", dir.join("codex")).unwrap();
        }
        assert_eq!(
            resolve_executable(vec![legacy.clone(), native.clone()], &home).unwrap(),
            native.join("codex")
        );
        assert!(resolve_executable(vec![legacy], &home).is_err());
        assert!(home.join("bin/codex").exists());
    }
}
