use std::path::Path;

#[cfg(target_os = "linux")]
use std::path::PathBuf;

#[cfg(target_os = "linux")]
use pontia_runtime::local_service::{
    CommandOutput, CommandRunner, DefinitionStore, remove_file_if_present,
};
use pontia_runtime::local_service::{absolute_utf8_path, systemd_quote};

#[cfg(target_os = "linux")]
use super::{OpenCodeProbe, OpenCodeSetup, ServiceUserIdentity, require_command, require_plain};

pub const SYSTEMD_SERVICE_NAME: &str = "pontia-opencode.service";

#[cfg(target_os = "linux")]
impl OpenCodeSetup {
    fn systemd_username(&self) -> Result<&str, String> {
        match &self.service_user {
            ServiceUserIdentity::SystemdUsername(username) => Ok(username),
            ServiceUserIdentity::LaunchdUid(_) => {
                Err("OpenCode setup does not contain a systemd username".into())
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub(super) fn install_and_start_service<R, S, P>(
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

#[cfg(target_os = "linux")]
pub(super) fn verify_service<R: CommandRunner + ?Sized>(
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

#[cfg(target_os = "linux")]
pub(super) fn current_service_user<R: CommandRunner + ?Sized>(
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

#[cfg(target_os = "linux")]
pub(super) fn service_path(user_home: &Path) -> PathBuf {
    user_home
        .join(".config/systemd/user")
        .join(SYSTEMD_SERVICE_NAME)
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

#[cfg(target_os = "linux")]
pub(super) fn uninstall(service_path: &Path, runner: &dyn CommandRunner) -> Result<(), String> {
    require_plain(
        runner,
        "systemctl",
        &["--user", "disable", "--now", SYSTEMD_SERVICE_NAME],
        "OpenCode service disablement",
    )?;
    remove_file_if_present(service_path)?;
    require_plain(
        runner,
        "systemctl",
        &["--user", "daemon-reload"],
        "OpenCode service reload",
    )
}
