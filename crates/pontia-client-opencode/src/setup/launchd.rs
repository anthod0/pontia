use std::path::{Path, PathBuf};

use pontia_runtime::local_service::{
    CommandOutput, CommandRunner, DefinitionStore, absolute_utf8_path, remove_file_if_present,
    xml_escape,
};

#[cfg(target_os = "macos")]
use super::ServiceUserIdentity;
use super::{
    OpenCodeProbe, OpenCodeSetup, check_status, require_command, require_plain, utf8_path,
};

pub const LAUNCHD_LABEL: &str = "dev.pontia.opencode-service";

#[cfg(target_os = "macos")]
impl OpenCodeSetup {
    fn launchd_uid(&self) -> Result<u32, String> {
        match self.service_user {
            ServiceUserIdentity::LaunchdUid(uid) => Ok(uid),
            ServiceUserIdentity::SystemdUsername(_) => {
                Err("OpenCode setup does not contain a launchd user ID".into())
            }
        }
    }
}

#[cfg(target_os = "macos")]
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

#[cfg(target_os = "macos")]
pub(super) fn verify_service<R: CommandRunner + ?Sized>(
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

#[cfg(target_os = "macos")]
pub(super) fn current_domain(runner: &dyn CommandRunner) -> Result<String, String> {
    let output = runner.run("id", &["-u".into()])?;
    require_command(output.clone(), "id", &["-u"], "current user ID check")?;
    let uid = output
        .stdout
        .trim()
        .parse::<u32>()
        .map_err(|_| "id -u returned an invalid user ID".to_string())?;
    Ok(format!("gui/{uid}"))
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

#[cfg(target_os = "macos")]
pub(super) fn current_service_user<R: CommandRunner + ?Sized>(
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

#[cfg(target_os = "macos")]
pub(super) fn service_path(user_home: &Path) -> PathBuf {
    user_home
        .join("Library/LaunchAgents")
        .join(format!("{LAUNCHD_LABEL}.plist"))
}

fn launchctl_service_missing(output: &CommandOutput) -> bool {
    let text = format!("{}\n{}", output.stdout, output.stderr).to_ascii_lowercase();
    text.contains("could not find service")
        || text.contains("no such process")
        || text.contains("does not exist")
}
