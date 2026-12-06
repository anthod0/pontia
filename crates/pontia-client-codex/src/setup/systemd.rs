use pontia_runtime::local_service::{absolute_utf8_path, systemd_quote};
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

#[cfg(target_os = "linux")]
use super::{CodexDaemonProbe, CodexSetup, ServiceUserIdentity, require_command, require_plain};
#[cfg(target_os = "linux")]
use pontia_runtime::local_service::{CommandOutput, CommandRunner, DefinitionStore};

pub const CODEX_SYSTEMD_SERVICE_NAME: &str = "pontia-codex.service";

pub fn render_codex_systemd(codex: &Path, codex_home: &Path) -> Result<String, String> {
    let codex = absolute_utf8_path(codex, "Codex executable")?;
    let codex_home = absolute_utf8_path(codex_home, "CODEX_HOME")?;
    Ok(format!(
        "[Unit]\nDescription=Codex App Server Daemon Startup\nAfter=network.target\n\n[Service]\nType=oneshot\nKillMode=process\nExecStart=\"{}\" app-server daemon start\nEnvironment=\"CODEX_HOME={}\"\n\n[Install]\nWantedBy=default.target\n",
        systemd_quote(codex),
        systemd_quote(codex_home),
    ))
}

#[cfg(target_os = "linux")]
impl CodexSetup {
    fn systemd_username(&self) -> Result<&str, String> {
        match &self.service_user {
            ServiceUserIdentity::SystemdUsername(username) => Ok(username),
            ServiceUserIdentity::LaunchdUid(_) => {
                Err("Codex setup does not contain a systemd username".into())
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub(super) fn codex_service_path(user_home: &Path) -> PathBuf {
    user_home
        .join(".config/systemd/user")
        .join(CODEX_SYSTEMD_SERVICE_NAME)
}

#[cfg(target_os = "linux")]
pub(super) fn install_and_start_service<R, S, P>(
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
    let definition = render_codex_systemd(&setup.executable, &setup.home)?;
    let changed = definitions
        .install(&setup.service_path, &definition)
        .map_err(|error| format!("Codex service definition installation failed: {error}"))?;
    if !changed && verify_service(setup, runner).is_ok() && probe.probe(&setup.home).is_ok() {
        return Ok(());
    }
    require_systemctl(runner, &["daemon-reload"], "Codex service reload")?;
    require_plain(
        runner,
        "loginctl",
        &["enable-linger", setup.systemd_username()?],
        "Codex linger enablement",
    )?;
    require_systemctl(
        runner,
        &["enable", "--now", CODEX_SYSTEMD_SERVICE_NAME],
        "Codex service enablement",
    )
}

#[cfg(target_os = "linux")]
pub(super) fn verify_service<R: CommandRunner + ?Sized>(
    setup: &CodexSetup,
    runner: &R,
) -> Result<(), String> {
    let enabled = systemctl(runner, &["is-enabled", CODEX_SYSTEMD_SERVICE_NAME])?;
    require_command(
        enabled.clone(),
        "systemctl",
        &["--user", "is-enabled", CODEX_SYSTEMD_SERVICE_NAME],
        "Codex service enabled-state check",
    )?;
    if enabled.stdout.trim() != "enabled" {
        return Err(format!(
            "Codex service enabled-state check returned {:?}, expected \"enabled\"",
            enabled.stdout.trim()
        ));
    }
    let linger_args = [
        "show-user".to_string(),
        setup.systemd_username()?.to_string(),
        "--property=Linger".to_string(),
        "--value".to_string(),
    ];
    let linger = runner.run("loginctl", &linger_args)?;
    require_command(
        linger.clone(),
        "loginctl",
        &[
            "show-user",
            setup.systemd_username()?,
            "--property=Linger",
            "--value",
        ],
        "Codex linger state check",
    )?;
    if linger.stdout.trim() != "yes" {
        return Err(format!(
            "Codex linger state check returned {:?}, expected \"yes\"",
            linger.stdout.trim()
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) fn current_service_user<R: CommandRunner + ?Sized>(
    runner: &R,
) -> Result<ServiceUserIdentity, String> {
    let output = runner.run("id", &["-un".to_string()])?;
    require_command(output.clone(), "id", &["-un"], "current username check")?;
    let username = output.stdout.trim();
    if username.is_empty() || username.chars().any(char::is_whitespace) {
        return Err("id -un returned an invalid username".to_string());
    }
    Ok(ServiceUserIdentity::SystemdUsername(username.to_string()))
}

#[cfg(target_os = "linux")]
fn require_systemctl<R: CommandRunner + ?Sized>(
    runner: &R,
    args: &[&str],
    step: &str,
) -> Result<(), String> {
    let output = systemctl(runner, args)?;
    let display_args = std::iter::once("--user")
        .chain(args.iter().copied())
        .collect::<Vec<_>>();
    require_command(output, "systemctl", &display_args, step)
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
