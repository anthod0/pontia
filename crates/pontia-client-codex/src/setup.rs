use std::{
    collections::HashMap,
    env,
    ffi::OsStr,
    future::Future,
    path::{Path, PathBuf},
    time::Duration,
};

use pontia_agent_control::client_contract::{
    ClientIntegration, ClientOperation, ClientSetup, DetectionContext, PreparedClientIntegration,
    PreparedClientUninstall,
};
use pontia_runtime::local_service::{
    CommandOutput, CommandRunner, DefinitionStore, service_executable_search_path,
};

mod launchd;
mod shim;
mod systemd;
mod uninstall;

pub use launchd::{CODEX_LAUNCHD_LABEL, render_codex_launchd};
#[cfg(target_os = "macos")]
use launchd::{
    codex_service_path, current_service_user, install_and_start_service, verify_service,
};
pub use systemd::{CODEX_SYSTEMD_SERVICE_NAME, render_codex_systemd};
#[cfg(target_os = "linux")]
use systemd::{
    codex_service_path, current_service_user, install_and_start_service, verify_service,
};

struct PreparedSetup {
    daemon: CodexSetup,
    shim: shim::ShimSetup,
}

pub fn integration() -> std::sync::Arc<dyn ClientIntegration> {
    std::sync::Arc::new(CodexIntegration)
}

struct CodexIntegration;

impl ClientIntegration for CodexIntegration {
    fn prepare_uninstall(
        &self,
        vars: &HashMap<String, String>,
        user_home: &Path,
        runner: &dyn CommandRunner,
    ) -> Result<Option<Box<dyn PreparedClientUninstall>>, String> {
        uninstall::prepare(vars, user_home, runner)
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
        context: &'a DetectionContext<'_>,
    ) -> ClientOperation<'a, ClientSetup> {
        Box::pin(async move {
            let launcher =
                shim::detect_setup(context.pontia_home).map_err(pontia_core::Error::Domain)?;
            if launcher != ClientSetup::Initialized {
                return Ok(launcher);
            }
            let home = context
                .vars
                .get("HOME")
                .filter(|value| Path::new(value).is_absolute())
                .ok_or_else(|| pontia_core::Error::Domain("User home unavailable".into()))?;
            let service = codex_service_path(Path::new(home));
            let definition = match std::fs::read_to_string(&service) {
                Ok(definition) => definition,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
                Err(error) => return Err(error.into()),
            };
            let daemon_command = if cfg!(target_os = "macos") {
                "<string>app-server</string>\n    <string>daemon</string>\n    <string>start</string>"
            } else {
                " app-server daemon start"
            };
            if !definition.contains(daemon_command) {
                return Ok(ClientSetup::Required(format!(
                    "Missing Codex daemon startup command in {}",
                    service.display()
                )));
            }
            Ok(ClientSetup::Initialized)
        })
    }
    fn skipped_summary(&self) -> Vec<String> {
        vec!["Skip Codex".into()]
    }
    fn setup_warning(&self, pontia_home: &Path, vars: &HashMap<String, String>) -> Option<String> {
        let bin = pontia_home.join("bin");
        if !bin.join("codex").is_file() {
            return None;
        }
        let first = vars
            .get("PATH")
            .and_then(|path| env::split_paths(path).next());
        (first.as_deref() != Some(bin.as_path())).then(|| format!(
            "The Codex launcher directory {} must be first in PATH. Run `pontia setup codex`, then open a new terminal.",
            bin.display()
        ))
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
        Ok(Box::new(PreparedSetup {
            daemon: inspect(vars, user_home, runner)?,
            shim: shim::ShimSetup::inspect(vars, user_home)?,
        }))
    }
}

impl PreparedClientIntegration for PreparedSetup {
    fn summary(&self) -> Vec<String> {
        let summary = vec![
            "Set up Codex autostart and the Codex launcher".into(),
            format!("Codex executable: {}", self.daemon.executable.display()),
            format!("CODEX_HOME: {}", self.daemon.home.display()),
            format!("Autostart service: {}", self.daemon.service_path.display()),
            self.shim.summary(),
        ];
        #[cfg(target_os = "linux")]
        let summary = {
            let mut summary = summary;
            if let ServiceUserIdentity::SystemdUsername(username) = &self.daemon.service_user {
                summary.push(format!("Enable user linger for {username}"));
            }
            summary
        };
        summary
    }
    fn preflight(&self, _runner: &dyn CommandRunner) -> Result<(), String> {
        self.shim.preflight()
    }
    fn install(
        &self,
        runner: &dyn CommandRunner,
        definitions: &dyn DefinitionStore,
    ) -> Result<(), String> {
        initialize(&self.daemon, runner, definitions, &DaemonProbe)?;
        self.shim.install()
    }
    fn completion(&self) -> &'static str {
        "Configured Codex autostart, control connection, and launcher"
    }
    fn next_steps(&self) -> Option<String> {
        Some(format!(
            "Open a new terminal, or run this command to use the Codex launcher here:\n  {}",
            self.shim.activation_command()
        ))
    }
    fn service_environment_paths(&self) -> Vec<(String, PathBuf)> {
        vec![("CODEX_HOME".into(), self.daemon.home.clone())]
    }
}

struct DaemonProbe;

impl CodexDaemonProbe for DaemonProbe {
    fn probe(&self, home: &Path) -> Result<(), String> {
        run_probe(crate::runtime::probe_daemon(home))
    }
}

fn run_probe(probe: impl Future<Output = pontia_core::Result<()>> + Send) -> Result<(), String> {
    std::thread::scope(|scope| {
        scope
            .spawn(move || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|error| format!("failed to create Codex probe runtime: {error}"))?
                    .block_on(probe)
                    .map_err(|error| error.to_string())
            })
            .join()
            .map_err(|_| "Codex daemon probe panicked".to_string())?
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceUserIdentity {
    SystemdUsername(String),
    LaunchdUid(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexSetup {
    pub executable: PathBuf,
    pub home: PathBuf,
    pub service_user: ServiceUserIdentity,
    pub service_path: PathBuf,
    pub executable_search_path: Vec<PathBuf>,
}

pub trait CodexDaemonProbe {
    fn probe(&self, codex_home: &Path) -> Result<(), String>;
}

pub fn inspect<R: CommandRunner + ?Sized>(
    vars: &HashMap<String, String>,
    user_home: &Path,
    runner: &R,
) -> Result<CodexSetup, String> {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return Err("Codex automatic startup is supported only on Linux and macOS".to_string());
    }

    let executable = resolve_executable(pontia_runtime::executable::effective_search_path(
        vars.get("PATH").map(OsStr::new),
        Some(user_home),
        vars.get("PONTIA_HOME").map(Path::new),
    ))?;
    let home = resolve_codex_home(vars, user_home)?;
    let service_user = current_service_user(runner)?;
    let environment = codex_environment(&home)?;
    let program = utf8_path(&executable, "Codex executable")?;

    require_command(
        runner.run_with_env(program, &["--version".to_string()], &environment)?,
        program,
        &["--version"],
        "Codex executable check",
    )?;
    for command in ["start", "version"] {
        let args = [
            "app-server".to_string(),
            "daemon".to_string(),
            command.to_string(),
            "--help".to_string(),
        ];
        require_command(
            runner.run_with_env(program, &args, &environment)?,
            program,
            &["app-server", "daemon", command, "--help"],
            &format!("Codex daemon {command} capability check"),
        )?;
    }

    let executable_search_path =
        service_executable_search_path(vars.get("PATH").map(|path| OsStr::new(path.as_str())))?;
    Ok(CodexSetup {
        executable,
        home,
        service_user,
        service_path: codex_service_path(user_home),
        executable_search_path,
    })
}

pub fn initialize<R, S, P>(
    setup: &CodexSetup,
    runner: &R,
    definitions: &S,
    probe: &P,
) -> Result<(), String>
where
    R: CommandRunner + ?Sized,
    S: DefinitionStore + ?Sized,
    P: CodexDaemonProbe + ?Sized,
{
    install_and_start_service(setup, runner, definitions, probe)?;
    run_probe(crate::runtime::daemon::wait_for_control_socket(
        &setup.home,
        Duration::from_secs(10),
    ))?;

    let environment = codex_environment(&setup.home)?;
    let program = utf8_path(&setup.executable, "Codex executable")?;
    let version_args = [
        "app-server".to_string(),
        "daemon".to_string(),
        "version".to_string(),
    ];
    let version = runner.run_with_env(program, &version_args, &environment)?;
    require_command(
        version.clone(),
        program,
        &["app-server", "daemon", "version"],
        "Codex daemon version check",
    )?;
    let version: serde_json::Value = serde_json::from_str(&version.stdout)
        .map_err(|error| format!("Codex daemon version check returned invalid JSON: {error}"))?;
    if version["status"] != "running" {
        return Err(format!(
            "Codex daemon version check did not report a running daemon: {}",
            version["status"]
        ));
    }

    verify_service(setup, runner)?;

    probe
        .probe(&setup.home)
        .map_err(|error| format!("Codex protocol connection check failed: {error}"))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn codex_service_path(user_home: &Path) -> PathBuf {
    user_home.join("pontia-codex.unsupported")
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn install_and_start_service<R, S, P>(
    _setup: &CodexSetup,
    _runner: &R,
    _definitions: &S,
    _probe: &P,
) -> Result<(), String>
where
    R: CommandRunner + ?Sized,
    S: DefinitionStore + ?Sized,
    P: CodexDaemonProbe + ?Sized,
{
    Err("Codex automatic startup is supported only on Linux and macOS".into())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn verify_service<R: CommandRunner + ?Sized>(
    _setup: &CodexSetup,
    _runner: &R,
) -> Result<(), String> {
    Err("Codex automatic startup is supported only on Linux and macOS".into())
}

pub(crate) fn detect(
    context: &pontia_agent_control::client_contract::DetectionContext<'_>,
) -> pontia_agent_control::client_contract::ClientDetection {
    use pontia_agent_control::client_contract::ClientDetection;
    match find_executable(context.search_path()) {
        Ok(Some(path)) => ClientDetection::detected(path.display().to_string()),
        Ok(None) => ClientDetection::not_detected(),
        Err(error) => ClientDetection::unknown(error),
    }
}

pub(crate) fn resolve_executable(search_path: Vec<PathBuf>) -> Result<PathBuf, String> {
    find_executable(search_path)?
        .ok_or_else(|| "Codex must be installed and executable on PATH".to_string())
}

pub(crate) fn find_executable(search_path: Vec<PathBuf>) -> Result<Option<PathBuf>, String> {
    pontia_runtime::executable::find_matching("codex", search_path, |path| {
        Ok(!shim::is_shim(path)?)
    })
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

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn current_service_user<R: CommandRunner + ?Sized>(
    _runner: &R,
) -> Result<ServiceUserIdentity, String> {
    Err("Codex automatic startup is supported only on Linux and macOS".into())
}

fn codex_environment(home: &Path) -> Result<Vec<(String, String)>, String> {
    Ok(vec![(
        "CODEX_HOME".to_string(),
        utf8_path(home, "CODEX_HOME")?.to_string(),
    )])
}

fn require_plain<R: CommandRunner + ?Sized>(
    runner: &R,
    program: &str,
    args: &[&str],
    step: &str,
) -> Result<(), String> {
    let owned = args
        .iter()
        .map(|arg| (*arg).to_string())
        .collect::<Vec<_>>();
    require_command(runner.run(program, &owned)?, program, args, step)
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

pub fn restart_daemon(
    context: &DetectionContext,
    op: &pontia_runtime::client_operations::InstallOperation,
) -> std::io::Result<()> {
    use std::io;
    let binary = resolve_executable(context.search_path()).map_err(io::Error::other)?;
    let user_home = context
        .vars
        .get("HOME")
        .ok_or_else(|| io::Error::other("User home unavailable"))?;
    let home = resolve_codex_home(context.vars, Path::new(user_home)).map_err(io::Error::other)?;
    op.run_logged(
        std::process::Command::new(binary)
            .args(["app-server", "daemon", "restart"])
            .env("CODEX_HOME", &home),
    )?;
    DaemonProbe.probe(&home).map_err(io::Error::other)
}
