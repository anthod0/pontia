use pontia_runtime::local_service::{absolute_utf8_path, xml_escape};
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
use super::{
    CodexDaemonProbe, CodexSetup, ServiceUserIdentity, require_command, require_plain, utf8_path,
};
#[cfg(target_os = "macos")]
use pontia_runtime::local_service::{CommandOutput, CommandRunner, DefinitionStore};

pub const CODEX_LAUNCHD_LABEL: &str = "dev.pontia.codex-daemon";

pub fn render_codex_launchd(codex: &Path, codex_home: &Path) -> Result<String, String> {
    let search_path = codex
        .parent()
        .into_iter()
        .map(Path::to_path_buf)
        .collect::<Vec<_>>();
    render_codex_launchd_with_search_path(codex, codex_home, &search_path)
}

fn render_codex_launchd_with_search_path(
    codex: &Path,
    codex_home: &Path,
    executable_search_path: &[PathBuf],
) -> Result<String, String> {
    let codex = xml_escape(absolute_utf8_path(codex, "Codex executable")?)?;
    let codex_home = xml_escape(absolute_utf8_path(codex_home, "CODEX_HOME")?)?;
    for path in executable_search_path {
        absolute_utf8_path(path, "Codex executable search directory")?;
    }
    let search_path = std::env::join_paths(executable_search_path)
        .map_err(|error| format!("Codex executable search path cannot be represented: {error}"))?;
    let search_path = xml_escape(
        search_path
            .to_str()
            .ok_or_else(|| "Codex executable search path is not valid UTF-8".to_string())?,
    )?;
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{CODEX_LAUNCHD_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{codex}</string>
    <string>app-server</string>
    <string>daemon</string>
    <string>start</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>CODEX_HOME</key>
    <string>{codex_home}</string>
    <key>PATH</key>
    <string>{search_path}</string>
  </dict>
  <key>RunAtLoad</key>
  <true/>
</dict>
</plist>
"#
    ))
}

#[cfg(target_os = "macos")]
impl CodexSetup {
    fn launchd_uid(&self) -> Result<u32, String> {
        match &self.service_user {
            ServiceUserIdentity::LaunchdUid(uid) => Ok(*uid),
            ServiceUserIdentity::SystemdUsername(_) => {
                Err("Codex setup does not contain a launchd user ID".into())
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) fn codex_service_path(user_home: &Path) -> PathBuf {
    user_home
        .join("Library/LaunchAgents")
        .join(format!("{CODEX_LAUNCHD_LABEL}.plist"))
}

#[cfg(target_os = "macos")]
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
    let definition = render_codex_launchd_with_search_path(
        &setup.executable,
        &setup.home,
        &setup.executable_search_path,
    )?;
    let changed = definitions
        .install(&setup.service_path, &definition)
        .map_err(|error| format!("Codex service definition installation failed: {error}"))?;
    if !changed && verify_service(setup, runner).is_ok() && probe.probe(&setup.home).is_ok() {
        return Ok(());
    }
    let domain = format!("gui/{}", setup.launchd_uid()?);
    let target = format!("{domain}/{CODEX_LAUNCHD_LABEL}");
    let bootout_args = ["bootout".to_string(), target.clone()];
    let bootout = runner.run("launchctl", &bootout_args)?;
    if bootout.code != 0 && !launchctl_service_missing(&bootout) {
        return require_command(
            bootout,
            "launchctl",
            &["bootout", &target],
            "Codex service unload",
        );
    }
    require_plain(
        runner,
        "launchctl",
        &["enable", &target],
        "Codex service enablement",
    )?;
    let service_path = utf8_path(&setup.service_path, "Codex service path")?;
    require_plain(
        runner,
        "launchctl",
        &["bootstrap", &domain, service_path],
        "Codex service load",
    )
}

#[cfg(target_os = "macos")]
pub(super) fn verify_service<R: CommandRunner + ?Sized>(
    setup: &CodexSetup,
    runner: &R,
) -> Result<(), String> {
    let domain = format!("gui/{}", setup.launchd_uid()?);
    let target = format!("{domain}/{CODEX_LAUNCHD_LABEL}");
    require_plain(
        runner,
        "launchctl",
        &["print", &target],
        "Codex service loaded-state check",
    )?;
    let args = ["print-disabled".to_string(), domain.clone()];
    let disabled = runner.run("launchctl", &args)?;
    require_command(
        disabled.clone(),
        "launchctl",
        &["print-disabled", &domain],
        "Codex service enabled-state check",
    )?;
    if disabled.stdout.lines().any(|line| {
        line.contains(&format!("\"{CODEX_LAUNCHD_LABEL}\"")) && line.contains("=> true")
    }) {
        return Err("Codex service is disabled in the launchd user domain".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn launchctl_service_missing(output: &CommandOutput) -> bool {
    let text = format!("{}\n{}", output.stdout, output.stderr).to_ascii_lowercase();
    text.contains("could not find service")
        || text.contains("no such process")
        || text.contains("does not exist")
}

#[cfg(target_os = "macos")]
pub(super) fn current_service_user<R: CommandRunner + ?Sized>(
    runner: &R,
) -> Result<ServiceUserIdentity, String> {
    let output = runner.run("id", &["-u".to_string()])?;
    require_command(output.clone(), "id", &["-u"], "current user ID check")?;
    output
        .stdout
        .trim()
        .parse::<u32>()
        .map(ServiceUserIdentity::LaunchdUid)
        .map_err(|_| "id -u returned an invalid user ID".to_string())
}
