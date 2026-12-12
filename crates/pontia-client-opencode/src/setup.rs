mod launchd;
mod systemd;

pub use launchd::{LAUNCHD_LABEL, initialize_launchd, render_launchd, uninstall_launchd};
pub use systemd::{SYSTEMD_SERVICE_NAME, render_systemd};

#[cfg(target_os = "macos")]
use launchd::{current_service_user, install_and_start_service, service_path, verify_service};
#[cfg(target_os = "linux")]
use systemd::{current_service_user, install_and_start_service, service_path, verify_service};

use pontia_agent_control::client_contract::{
    ClientDetection, ClientIntegration, ClientOperation, ClientSetup, DetectionContext,
    PreparedClientIntegration, PreparedClientUninstall,
};
use pontia_runtime::local_service::{
    CommandOutput, CommandRunner, DefinitionStore, service_executable_search_path,
};
use std::{
    collections::HashMap,
    ffi::OsStr,
    path::{Path, PathBuf},
};

pub fn integration() -> std::sync::Arc<dyn ClientIntegration> {
    std::sync::Arc::new(OpenCodeIntegration)
}

struct OpenCodeIntegration;

impl ClientIntegration for OpenCodeIntegration {
    fn client_type(&self) -> &'static str {
        "opencode"
    }

    fn detect(&self, context: &DetectionContext<'_>) -> ClientDetection {
        detect(context)
    }

    fn detect_setup_passive<'a>(
        &'a self,
        context: &'a DetectionContext<'_>,
    ) -> ClientOperation<'a, ClientSetup> {
        Box::pin(async move {
            let home = context
                .vars
                .get("HOME")
                .map(Path::new)
                .filter(|path| path.is_absolute())
                .ok_or_else(|| pontia_core::Error::Domain("User home unavailable".into()))?;
            let path = service_path(home);
            let definition = match std::fs::read_to_string(&path) {
                Ok(definition) => definition,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(ClientSetup::Required(format!(
                        "Missing OpenCode autostart definition {}",
                        path.display()
                    )));
                }
                Err(error) => return Err(error.into()),
            };
            if !definition_has_start_command(&definition, cfg!(target_os = "macos")) {
                return Ok(ClientSetup::Required(format!(
                    "Missing OpenCode service startup command in {}",
                    path.display()
                )));
            }
            Ok(ClientSetup::Initialized)
        })
    }

    fn skipped_summary(&self) -> Vec<String> {
        vec!["Skip OpenCode".into()]
    }

    fn service_path_variables(&self) -> &'static [&'static str] {
        &["XDG_STATE_HOME"]
    }

    fn prepare(
        &self,
        vars: &HashMap<String, String>,
        user_home: &Path,
        runner: &dyn CommandRunner,
    ) -> Result<Box<dyn PreparedClientIntegration>, String> {
        Ok(Box::new(PreparedSetup(inspect(vars, user_home, runner)?)))
    }

    fn prepare_uninstall(
        &self,
        _vars: &HashMap<String, String>,
        user_home: &Path,
        _runner: &dyn CommandRunner,
    ) -> Result<Option<Box<dyn PreparedClientUninstall>>, String> {
        let path = service_path(user_home);
        if !path.try_exists().map_err(|error| error.to_string())? {
            return Ok(None);
        }
        #[cfg(target_os = "macos")]
        let domain = launchd::current_domain(_runner)?;
        Ok(Some(Box::new(PreparedUninstall {
            path,
            #[cfg(target_os = "macos")]
            domain,
        })))
    }
}

struct PreparedSetup(OpenCodeSetup);

impl PreparedClientIntegration for PreparedSetup {
    fn summary(&self) -> Vec<String> {
        let summary = vec![
            "Set up OpenCode service autostart".into(),
            format!("OpenCode executable: {}", self.0.executable.display()),
            format!("OpenCode state directory: {}", self.0.state_home.display()),
            format!("Autostart service: {}", self.0.service_path.display()),
        ];
        #[cfg(target_os = "linux")]
        let summary = {
            let mut summary = summary;
            if let ServiceUserIdentity::SystemdUsername(username) = &self.0.service_user {
                summary.push(format!("Enable user linger for {username}"));
            }
            summary
        };
        summary
    }

    fn preflight(&self, _runner: &dyn CommandRunner) -> Result<(), String> {
        Ok(())
    }

    fn install(
        &self,
        runner: &dyn CommandRunner,
        definitions: &dyn DefinitionStore,
    ) -> Result<(), String> {
        initialize(&self.0, runner, definitions, &HttpProbe)
    }

    fn completion(&self) -> &'static str {
        "Configured OpenCode service autostart"
    }

    fn service_environment_paths(&self) -> Vec<(String, PathBuf)> {
        self.0
            .explicit_state_home
            .then(|| ("XDG_STATE_HOME".into(), self.0.state_home.clone()))
            .into_iter()
            .collect()
    }
}

struct PreparedUninstall {
    path: PathBuf,
    #[cfg(target_os = "macos")]
    domain: String,
}

impl PreparedClientUninstall for PreparedUninstall {
    fn summary(&self) -> Vec<String> {
        vec![format!(
            "Remove OpenCode autostart: {}",
            self.path.display()
        )]
    }

    fn uninstall(&self, runner: &dyn CommandRunner) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        {
            systemd::uninstall(&self.path, runner)
        }
        #[cfg(target_os = "macos")]
        {
            uninstall_launchd(&self.path, &self.domain, runner)
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            pontia_runtime::local_service::remove_file_if_present(&self.path)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceUserIdentity {
    SystemdUsername(String),
    LaunchdUid(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenCodeSetup {
    pub executable: PathBuf,
    pub state_home: PathBuf,
    pub explicit_state_home: bool,
    pub service_user: ServiceUserIdentity,
    pub service_path: PathBuf,
    pub executable_search_path: Vec<PathBuf>,
}

pub trait OpenCodeProbe {
    fn probe(&self, state_home: &Path) -> Result<(), String>;
}

struct HttpProbe;

impl OpenCodeProbe for HttpProbe {
    fn probe(&self, state_home: &Path) -> Result<(), String> {
        let state_home = state_home.to_path_buf();
        std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| format!("failed to create OpenCode probe runtime: {error}"))?
                .block_on(crate::service::discover(&state_home))
                .map_err(|error| error.to_string())?
                .ok_or_else(|| "OpenCode service is not healthy".to_string())
                .map(|_| ())
        })
        .join()
        .map_err(|_| "OpenCode service probe panicked".to_string())?
    }
}

pub fn inspect<R: CommandRunner + ?Sized>(
    vars: &HashMap<String, String>,
    user_home: &Path,
    runner: &R,
) -> Result<OpenCodeSetup, String> {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return Err("OpenCode automatic startup is supported only on Linux and macOS".into());
    }
    let search_path = pontia_runtime::executable::effective_search_path(
        vars.get("PATH").map(OsStr::new),
        Some(user_home),
        vars.get("PONTIA_HOME").map(Path::new),
    );
    let executable = locate_executable(search_path, Some(user_home))?
        .ok_or_else(|| "OpenCode must be installed and executable".to_string())?;
    let explicit_state_home = vars
        .get("XDG_STATE_HOME")
        .is_some_and(|value| !value.trim().is_empty());
    let state_home =
        crate::service::state_home(vars, user_home).map_err(|error| error.to_string())?;
    let service_user = current_service_user(runner)?;
    let environment = service_environment(&state_home, explicit_state_home)?;
    let program = utf8_path(&executable, "OpenCode executable")?;
    require_command(
        runner.run_with_env(program, &["--version".into()], &environment)?,
        program,
        &["--version"],
        "OpenCode executable check",
    )?;
    for command in ["start", "status"] {
        let args = vec!["service".into(), command.into(), "--help".into()];
        require_command(
            runner.run_with_env(program, &args, &environment)?,
            program,
            &["service", command, "--help"],
            &format!("OpenCode v2 service {command} capability check"),
        )?;
    }
    Ok(OpenCodeSetup {
        executable,
        state_home,
        explicit_state_home,
        service_user,
        service_path: service_path(user_home),
        executable_search_path: service_executable_search_path(
            vars.get("PATH").map(|path| OsStr::new(path.as_str())),
        )?,
    })
}

pub fn initialize<R, S, P>(
    setup: &OpenCodeSetup,
    runner: &R,
    definitions: &S,
    probe: &P,
) -> Result<(), String>
where
    R: CommandRunner + ?Sized,
    S: DefinitionStore + ?Sized,
    P: OpenCodeProbe + ?Sized,
{
    install_and_start_service(setup, runner, definitions, probe)?;
    check_status(setup, runner)?;
    verify_service(setup, runner)?;
    probe
        .probe(&setup.state_home)
        .map_err(|error| format!("OpenCode HTTP connection check failed: {error}"))
}

fn check_status<R: CommandRunner + ?Sized>(
    setup: &OpenCodeSetup,
    runner: &R,
) -> Result<(), String> {
    let program = utf8_path(&setup.executable, "OpenCode executable")?;
    let args = vec!["service".into(), "status".into()];
    let status = runner.run_with_env(
        program,
        &args,
        &service_environment(&setup.state_home, setup.explicit_state_home)?,
    )?;
    require_command(
        status.clone(),
        program,
        &["service", "status"],
        "OpenCode service status check",
    )?;
    if status.stdout.trim() == "stopped" {
        return Err("OpenCode service status check reported stopped".into());
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn install_and_start_service<R, S, P>(
    _setup: &OpenCodeSetup,
    _runner: &R,
    _definitions: &S,
    _probe: &P,
) -> Result<(), String>
where
    R: CommandRunner + ?Sized,
    S: DefinitionStore + ?Sized,
    P: OpenCodeProbe + ?Sized,
{
    Err("OpenCode automatic startup is supported only on Linux and macOS".into())
}

pub fn definition_has_start_command(definition: &str, launchd: bool) -> bool {
    let command = if launchd {
        "<string>service</string>\n    <string>start</string>"
    } else {
        " service start"
    };
    definition.contains(command)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn verify_service<R: CommandRunner + ?Sized>(
    _setup: &OpenCodeSetup,
    _runner: &R,
) -> Result<(), String> {
    Err("OpenCode automatic startup is supported only on Linux and macOS".into())
}

pub(crate) fn detect(context: &DetectionContext<'_>) -> ClientDetection {
    match find_executable(context) {
        Ok(Some(path)) => ClientDetection::detected(path.display().to_string()),
        Ok(None) => ClientDetection::not_detected(),
        Err(error) => ClientDetection::unknown(error),
    }
}

pub(crate) async fn supports_v2(executable: &Path, vars: &HashMap<String, String>) -> bool {
    for command in ["start", "status"] {
        let mut probe = tokio::process::Command::new(executable);
        probe
            .current_dir("/")
            .args(["service", command, "--help"])
            .env_clear()
            .envs(vars);
        pontia_runtime::clear_session_environment(probe.as_std_mut());
        let Ok(output) = probe.output().await else {
            return false;
        };
        if !output.status.success() {
            return false;
        }
    }
    true
}

pub(crate) fn restart_service(
    context: &DetectionContext<'_>,
    operation: &pontia_runtime::client_operations::InstallOperation,
) -> std::io::Result<()> {
    use std::io;
    let binary = find_executable(context)
        .map_err(io::Error::other)?
        .ok_or_else(|| io::Error::other("OpenCode executable unavailable"))?;
    operation.run_logged(
        std::process::Command::new(binary)
            .args(["service", "restart"])
            .envs(context.vars),
    )
}

pub(crate) fn find_executable(context: &DetectionContext<'_>) -> Result<Option<PathBuf>, String> {
    locate_executable(
        context.search_path(),
        context.vars.get("HOME").map(Path::new),
    )
}

pub(crate) fn locate_executable(
    search_path: Vec<PathBuf>,
    user_home: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    let native_bin = user_home
        .filter(|home| home.is_absolute())
        .map(|home| home.join(".opencode/bin"));
    pontia_runtime::executable::find_matching(
        "opencode",
        search_path.into_iter().chain(native_bin),
        |_| Ok(true),
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn current_service_user<R: CommandRunner + ?Sized>(
    _runner: &R,
) -> Result<ServiceUserIdentity, String> {
    Err("OpenCode automatic startup is supported only on Linux and macOS".into())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn service_path(user_home: &Path) -> PathBuf {
    user_home.join("pontia-opencode.unsupported")
}

fn service_environment(state_home: &Path, explicit: bool) -> Result<Vec<(String, String)>, String> {
    explicit
        .then(|| {
            utf8_path(state_home, "XDG_STATE_HOME")
                .map(|path| vec![("XDG_STATE_HOME".into(), path.into())])
        })
        .transpose()
        .map(Option::unwrap_or_default)
}

fn require_plain<R: CommandRunner + ?Sized>(
    runner: &R,
    program: &str,
    args: &[&str],
    step: &str,
) -> Result<(), String> {
    require_command(
        runner.run(
            program,
            &args.iter().map(|arg| (*arg).into()).collect::<Vec<_>>(),
        )?,
        program,
        args,
        step,
    )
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
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn service_probe_strips_copied_session_credentials() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("opencode");
        std::fs::write(
            &executable,
            "#!/bin/sh\ntest -z \"${PONTIA_EXTERNAL_API_TOKEN+x}\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let vars = HashMap::from([("PONTIA_EXTERNAL_API_TOKEN".into(), "parent".into())]);
        assert!(supports_v2(&executable, &vars).await);
    }
}
