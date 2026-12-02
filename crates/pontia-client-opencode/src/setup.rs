use pontia_agent_control::client_contract::{
    ClientDetection, ClientIntegration, ClientOperation, ClientSetup, DetectionContext,
    PreparedClientIntegration, PreparedClientUninstall,
};
use pontia_runtime::local_service::{
    CommandOutput, CommandRunner, DefinitionStore, absolute_utf8_path, remove_file_if_present,
    service_executable_search_path, systemd_quote, xml_escape,
};
use std::{
    collections::HashMap,
    ffi::OsStr,
    path::{Path, PathBuf},
};

pub const SYSTEMD_SERVICE_NAME: &str = "pontia-opencode.service";
pub const LAUNCHD_LABEL: &str = "dev.pontia.opencode-service";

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

    fn detect_setup<'a>(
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
        let domain = {
            let output = _runner.run("id", &["-u".into()])?;
            require_command(output.clone(), "id", &["-u"], "current user ID check")?;
            let uid = output
                .stdout
                .trim()
                .parse::<u32>()
                .map_err(|_| "id -u returned an invalid user ID".to_string())?;
            format!("gui/{uid}")
        };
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
        let mut summary = vec![
            "Set up OpenCode service autostart".into(),
            format!("OpenCode executable: {}", self.0.executable.display()),
            format!("OpenCode state directory: {}", self.0.state_home.display()),
            format!("Autostart service: {}", self.0.service_path.display()),
        ];
        #[cfg(target_os = "linux")]
        if let ServiceUserIdentity::SystemdUsername(username) = &self.0.service_user {
            summary.push(format!("Enable user linger for {username}"));
        }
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
        require_plain(
            runner,
            "systemctl",
            &["--user", "disable", "--now", SYSTEMD_SERVICE_NAME],
            "OpenCode service disablement",
        )?;
        #[cfg(target_os = "macos")]
        {
            uninstall_launchd(&self.path, &self.domain, runner)?;
            return Ok(());
        }
        remove_file_if_present(&self.path)?;
        #[cfg(target_os = "linux")]
        {
            require_plain(
                runner,
                "systemctl",
                &["--user", "daemon-reload"],
                "OpenCode service reload",
            )
        }
        #[cfg(not(target_os = "linux"))]
        {
            Ok(())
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

impl OpenCodeSetup {
    #[cfg(target_os = "linux")]
    fn systemd_username(&self) -> Result<&str, String> {
        match &self.service_user {
            ServiceUserIdentity::SystemdUsername(username) => Ok(username),
            ServiceUserIdentity::LaunchdUid(_) => {
                Err("OpenCode setup does not contain a systemd username".into())
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn launchd_uid(&self) -> Result<u32, String> {
        match self.service_user {
            ServiceUserIdentity::LaunchdUid(uid) => Ok(uid),
            ServiceUserIdentity::SystemdUsername(_) => {
                Err("OpenCode setup does not contain a launchd user ID".into())
            }
        }
    }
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

#[cfg(target_os = "linux")]
fn install_and_start_service<R, S, P>(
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
    let definition = render_systemd(
        &setup.executable,
        setup
            .explicit_state_home
            .then_some(setup.state_home.as_path()),
    )?;
    let changed = definitions
        .install(&setup.service_path, &definition)
        .map_err(|error| format!("OpenCode service definition installation failed: {error}"))?;
    if !changed && verify_service(setup, runner).is_ok() && probe.probe(&setup.state_home).is_ok() {
        return Ok(());
    }
    require_systemctl(runner, &["daemon-reload"], "OpenCode service reload")?;
    require_plain(
        runner,
        "loginctl",
        &["enable-linger", setup.systemd_username()?],
        "OpenCode linger enablement",
    )?;
    require_systemctl(
        runner,
        &["enable", "--now", SYSTEMD_SERVICE_NAME],
        "OpenCode service enablement",
    )
}

#[cfg(target_os = "macos")]
fn install_and_start_service<R, S, P>(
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
    install_and_start_launchd(setup, setup.launchd_uid()?, runner, definitions, probe)
}

fn install_and_start_launchd<R, S, P>(
    setup: &OpenCodeSetup,
    uid: u32,
    runner: &R,
    definitions: &S,
    probe: &P,
) -> Result<(), String>
where
    R: CommandRunner + ?Sized,
    S: DefinitionStore + ?Sized,
    P: OpenCodeProbe + ?Sized,
{
    let definition = render_launchd_with_search_path(
        &setup.executable,
        setup
            .explicit_state_home
            .then_some(setup.state_home.as_path()),
        &setup.executable_search_path,
    )?;
    let changed = definitions
        .install(&setup.service_path, &definition)
        .map_err(|error| format!("OpenCode service definition installation failed: {error}"))?;
    if !changed && verify_launchd(uid, runner).is_ok() && probe.probe(&setup.state_home).is_ok() {
        return Ok(());
    }
    let domain = format!("gui/{uid}");
    let target = format!("{domain}/{LAUNCHD_LABEL}");
    let bootout = runner.run("launchctl", &["bootout".into(), target.clone()])?;
    if bootout.code != 0 && !launchctl_service_missing(&bootout) {
        return require_command(
            bootout,
            "launchctl",
            &["bootout", &target],
            "OpenCode service unload",
        );
    }
    require_plain(
        runner,
        "launchctl",
        &["enable", &target],
        "OpenCode service enablement",
    )?;
    require_plain(
        runner,
        "launchctl",
        &[
            "bootstrap",
            &domain,
            utf8_path(&setup.service_path, "OpenCode service path")?,
        ],
        "OpenCode service load",
    )
}

pub fn initialize_launchd<R, S, P>(
    setup: &OpenCodeSetup,
    uid: u32,
    runner: &R,
    definitions: &S,
    probe: &P,
) -> Result<(), String>
where
    R: CommandRunner + ?Sized,
    S: DefinitionStore + ?Sized,
    P: OpenCodeProbe + ?Sized,
{
    install_and_start_launchd(setup, uid, runner, definitions, probe)?;
    check_status(setup, runner)?;
    verify_launchd(uid, runner)?;
    probe
        .probe(&setup.state_home)
        .map_err(|error| format!("OpenCode HTTP connection check failed: {error}"))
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

pub fn render_systemd(opencode: &Path, state_home: Option<&Path>) -> Result<String, String> {
    let opencode = absolute_utf8_path(opencode, "OpenCode executable")?;
    let environment = state_home
        .map(|path| {
            absolute_utf8_path(path, "XDG_STATE_HOME")
                .map(|path| format!("Environment=\"XDG_STATE_HOME={}\"\n", systemd_quote(path)))
        })
        .transpose()?
        .unwrap_or_default();
    Ok(format!(
        "[Unit]\nDescription=OpenCode Service Startup\nAfter=network.target\n\n[Service]\nType=oneshot\nKillMode=process\nExecStart=\"{}\" service start\n{}\n[Install]\nWantedBy=default.target\n",
        systemd_quote(opencode),
        environment,
    ))
}

pub fn definition_has_start_command(definition: &str, launchd: bool) -> bool {
    let command = if launchd {
        "<string>service</string>\n    <string>start</string>"
    } else {
        " service start"
    };
    definition.contains(command)
}

pub fn render_launchd(opencode: &Path, state_home: Option<&Path>) -> Result<String, String> {
    let search_path = opencode
        .parent()
        .into_iter()
        .map(Path::to_path_buf)
        .collect::<Vec<_>>();
    render_launchd_with_search_path(opencode, state_home, &search_path)
}

fn render_launchd_with_search_path(
    opencode: &Path,
    state_home: Option<&Path>,
    executable_search_path: &[PathBuf],
) -> Result<String, String> {
    let opencode = xml_escape(absolute_utf8_path(opencode, "OpenCode executable")?)?;
    for path in executable_search_path {
        absolute_utf8_path(path, "OpenCode executable search directory")?;
    }
    let search_path = std::env::join_paths(executable_search_path).map_err(|error| {
        format!("OpenCode executable search path cannot be represented: {error}")
    })?;
    let search_path = xml_escape(
        search_path
            .to_str()
            .ok_or_else(|| "OpenCode executable search path is not valid UTF-8".to_string())?,
    )?;
    let state = state_home
        .map(|path| {
            xml_escape(absolute_utf8_path(path, "XDG_STATE_HOME")?)
                .map(|path| format!("    <key>XDG_STATE_HOME</key>\n    <string>{path}</string>\n"))
        })
        .transpose()?
        .unwrap_or_default();
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{LAUNCHD_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{opencode}</string>
    <string>service</string>
    <string>start</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key>
    <string>{search_path}</string>
{state}  </dict>
  <key>RunAtLoad</key>
  <true/>
</dict>
</plist>
"#
    ))
}

#[cfg(target_os = "linux")]
fn verify_service<R: CommandRunner + ?Sized>(
    setup: &OpenCodeSetup,
    runner: &R,
) -> Result<(), String> {
    let enabled = systemctl(runner, &["is-enabled", SYSTEMD_SERVICE_NAME])?;
    require_command(
        enabled.clone(),
        "systemctl",
        &["--user", "is-enabled", SYSTEMD_SERVICE_NAME],
        "OpenCode service enabled-state check",
    )?;
    if enabled.stdout.trim() != "enabled" {
        return Err("OpenCode service is not enabled".into());
    }
    let linger = runner.run(
        "loginctl",
        &[
            "show-user".into(),
            setup.systemd_username()?.into(),
            "--property=Linger".into(),
            "--value".into(),
        ],
    )?;
    require_command(
        linger.clone(),
        "loginctl",
        &[
            "show-user",
            setup.systemd_username()?,
            "--property=Linger",
            "--value",
        ],
        "OpenCode linger state check",
    )?;
    if linger.stdout.trim() != "yes" {
        return Err("OpenCode user linger is not enabled".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn verify_service<R: CommandRunner + ?Sized>(
    setup: &OpenCodeSetup,
    runner: &R,
) -> Result<(), String> {
    verify_launchd(setup.launchd_uid()?, runner)
}

fn verify_launchd<R: CommandRunner + ?Sized>(uid: u32, runner: &R) -> Result<(), String> {
    let domain = format!("gui/{uid}");
    let target = format!("{domain}/{LAUNCHD_LABEL}");
    require_plain(
        runner,
        "launchctl",
        &["print", &target],
        "OpenCode service loaded-state check",
    )?;
    let disabled = runner.run("launchctl", &["print-disabled".into(), domain.clone()])?;
    require_command(
        disabled.clone(),
        "launchctl",
        &["print-disabled", &domain],
        "OpenCode service enabled-state check",
    )?;
    if disabled
        .stdout
        .lines()
        .any(|line| line.contains(&format!("\"{LAUNCHD_LABEL}\"")) && line.contains("=> true"))
    {
        return Err("OpenCode service is disabled in the launchd user domain".into());
    }
    Ok(())
}

pub fn uninstall_launchd(
    service_path: &Path,
    domain: &str,
    runner: &dyn CommandRunner,
) -> Result<(), String> {
    let target = format!("{domain}/{LAUNCHD_LABEL}");
    let status = runner.run("launchctl", &["print".into(), target.clone()])?;
    if status.code == 0 {
        require_plain(
            runner,
            "launchctl",
            &["bootout", &target],
            "OpenCode service unload",
        )?;
    } else if !launchctl_service_missing(&status) {
        return Err(format!(
            "OpenCode service inspection failed: {}",
            status.stderr.trim()
        ));
    }
    require_plain(
        runner,
        "launchctl",
        &["disable", &target],
        "OpenCode service disablement",
    )?;
    remove_file_if_present(service_path)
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
        let Ok(output) = tokio::process::Command::new(executable)
            .args(["service", command, "--help"])
            .env_clear()
            .envs(vars)
            .output()
            .await
        else {
            return false;
        };
        if !output.status.success() {
            return false;
        }
    }
    true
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

#[cfg(target_os = "linux")]
fn current_service_user<R: CommandRunner + ?Sized>(
    runner: &R,
) -> Result<ServiceUserIdentity, String> {
    let output = runner.run("id", &["-un".into()])?;
    require_command(output.clone(), "id", &["-un"], "current username check")?;
    let username = output.stdout.trim();
    if username.is_empty() || username.chars().any(char::is_whitespace) {
        return Err("id -un returned an invalid username".into());
    }
    Ok(ServiceUserIdentity::SystemdUsername(username.into()))
}

#[cfg(target_os = "macos")]
fn current_service_user<R: CommandRunner + ?Sized>(
    runner: &R,
) -> Result<ServiceUserIdentity, String> {
    let output = runner.run("id", &["-u".into()])?;
    require_command(output.clone(), "id", &["-u"], "current user ID check")?;
    output
        .stdout
        .trim()
        .parse::<u32>()
        .map(ServiceUserIdentity::LaunchdUid)
        .map_err(|_| "id -u returned an invalid user ID".into())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn current_service_user<R: CommandRunner + ?Sized>(
    _runner: &R,
) -> Result<ServiceUserIdentity, String> {
    Err("OpenCode automatic startup is supported only on Linux and macOS".into())
}

#[cfg(target_os = "linux")]
fn service_path(user_home: &Path) -> PathBuf {
    user_home
        .join(".config/systemd/user")
        .join(SYSTEMD_SERVICE_NAME)
}

#[cfg(target_os = "macos")]
fn service_path(user_home: &Path) -> PathBuf {
    user_home
        .join("Library/LaunchAgents")
        .join(format!("{LAUNCHD_LABEL}.plist"))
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

#[cfg(target_os = "linux")]
fn systemctl<R: CommandRunner + ?Sized>(
    runner: &R,
    args: &[&str],
) -> Result<CommandOutput, String> {
    runner.run(
        "systemctl",
        &std::iter::once("--user")
            .chain(args.iter().copied())
            .map(String::from)
            .collect::<Vec<_>>(),
    )
}

#[cfg(target_os = "linux")]
fn require_systemctl<R: CommandRunner + ?Sized>(
    runner: &R,
    args: &[&str],
    step: &str,
) -> Result<(), String> {
    let output = systemctl(runner, args)?;
    let display = std::iter::once("--user")
        .chain(args.iter().copied())
        .collect::<Vec<_>>();
    require_command(output, "systemctl", &display, step)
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

fn launchctl_service_missing(output: &CommandOutput) -> bool {
    let text = format!("{}\n{}", output.stdout, output.stderr).to_ascii_lowercase();
    text.contains("could not find service")
        || text.contains("no such process")
        || text.contains("does not exist")
}

fn utf8_path<'a>(path: &'a Path, description: &str) -> Result<&'a str, String> {
    path.to_str()
        .ok_or_else(|| format!("{description} is not valid UTF-8: {}", path.display()))
}
