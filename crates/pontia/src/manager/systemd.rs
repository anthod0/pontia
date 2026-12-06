use std::path::{Path, PathBuf};

use super::{
    CommandOutput, CommandRunner, SystemdManager, command_failure, diagnostic_output, is_missing,
    property,
};
use crate::{
    definition::{SYSTEMD_SERVICE_NAME, render_systemd_with_environment},
    lifecycle::{EnabledState, RunState, ServiceManager, ServiceStatus},
};

impl<'a, R: CommandRunner> SystemdManager<'a, R> {
    pub fn new(runner: &'a R) -> Self {
        Self::with_environment_paths(runner, Vec::new(), &[])
    }

    pub fn with_environment_paths(
        runner: &'a R,
        environment_names: Vec<&'static str>,
        paths: &[(String, PathBuf)],
    ) -> Self {
        Self {
            runner,
            environment_names,
            environment_paths: paths.to_vec(),
            executable_search_path: Vec::new(),
        }
    }

    pub fn with_executable_search_path(mut self, paths: Vec<PathBuf>) -> Self {
        self.executable_search_path = paths;
        self
    }

    /// Resolve the actual executable of the running per-user daemon.
    pub fn running_executable(&self) -> Result<PathBuf, String> {
        let args = [
            "show",
            SYSTEMD_SERVICE_NAME,
            "--property=MainPID",
            "--value",
        ];
        let output = self.systemctl(&args)?;
        if output.code != 0 {
            return Err(command_failure("systemctl", &args, &output));
        }
        let pid = output
            .stdout
            .trim()
            .parse::<u32>()
            .map_err(|_| "Pontia service has an invalid MainPID".to_string())?;
        if pid == 0 {
            return Err("Pontia service has no running process".into());
        }
        std::fs::canonicalize(format!("/proc/{pid}/exe"))
            .map_err(|error| format!("cannot resolve the running Pontia daemon: {error}"))
    }

    pub(super) fn systemctl(&self, args: &[&str]) -> Result<CommandOutput, String> {
        self.runner.run(
            "systemctl",
            &std::iter::once("--user")
                .chain(args.iter().copied())
                .map(String::from)
                .collect::<Vec<_>>(),
        )
    }

    pub(super) fn require_systemctl(&self, args: &[&str]) -> Result<(), String> {
        let output = self.systemctl(args)?;
        if output.code == 0 {
            Ok(())
        } else {
            Err(command_failure("systemctl", args, &output))
        }
    }
}

impl<R: CommandRunner> ServiceManager for SystemdManager<'_, R> {
    fn definition_path(&self, user_home: &Path) -> PathBuf {
        user_home.join(".config/systemd/user/pontia.service")
    }

    fn render_definition(
        &self,
        pontiad: &Path,
        pontia_home: &Path,
        auth_origin: &str,
        previous_definition: Option<&str>,
    ) -> Result<String, String> {
        let mut paths = Vec::new();
        for name in &self.environment_names {
            let path = match self.environment_paths.iter().find(|(key, _)| key == name) {
                Some((_, path)) => Some(path.clone()),
                None => previous_definition
                    .map(|definition| parse_systemd_environment_path(definition, name))
                    .transpose()?
                    .flatten(),
            };
            if let Some(path) = path {
                paths.push(((*name).to_string(), path));
            }
        }
        let search_path = if self.executable_search_path.is_empty() {
            previous_definition
                .map(|definition| parse_systemd_environment_path(definition, "PATH"))
                .transpose()?
                .flatten()
                .map(|path| std::env::split_paths(&path).collect())
                .unwrap_or_default()
        } else {
            self.executable_search_path.clone()
        };
        render_systemd_with_environment(pontiad, pontia_home, auth_origin, &paths, &search_path)
    }

    fn persisted_home(&self, definition: &str) -> Result<PathBuf, String> {
        parse_systemd_home(definition)
    }

    fn persisted_client_paths(&self, definition: &str) -> Result<Vec<(String, PathBuf)>, String> {
        self.environment_names
            .iter()
            .filter_map(|name| {
                parse_systemd_environment_path(definition, name)
                    .transpose()
                    .map(|path| path.map(|path| ((*name).to_string(), path)))
            })
            .collect()
    }

    fn status(&self) -> Result<ServiceStatus, String> {
        let enabled_output = self.systemctl(&["is-enabled", SYSTEMD_SERVICE_NAME])?;
        let enabled_text = enabled_output.stdout.trim();
        let enabled = match enabled_text {
            "enabled" | "enabled-runtime" if enabled_output.code == 0 => EnabledState::Enabled,
            "disabled" | "masked" | "masked-runtime" | "not-found" => EnabledState::Disabled,
            _ if enabled_output.code != 0 && is_missing(&enabled_output) => EnabledState::Disabled,
            _ if enabled_output.code != 0 => {
                return Err(command_failure(
                    "systemctl",
                    &["is-enabled", SYSTEMD_SERVICE_NAME],
                    &enabled_output,
                ));
            }
            _ => EnabledState::Unknown,
        };

        let show_args = [
            "show",
            SYSTEMD_SERVICE_NAME,
            "--property=LoadState",
            "--property=ActiveState",
        ];
        let show = self.systemctl(&show_args)?;
        if show.code != 0 && !is_missing(&show) {
            return Err(command_failure("systemctl", &show_args, &show));
        }
        let load_state = property(&show.stdout, "LoadState").unwrap_or("not-found");
        let active_state = property(&show.stdout, "ActiveState").unwrap_or("inactive");
        let loaded = load_state == "loaded";
        let run_state = match active_state {
            "active" => RunState::Running,
            "activating" | "reloading" | "deactivating" => RunState::Starting,
            "failed" => RunState::Failed,
            _ => RunState::Stopped,
        };
        Ok(ServiceStatus {
            enabled,
            loaded,
            run_state,
        })
    }

    fn failure_diagnostic(&self) -> Result<String, String> {
        let args = ["status", SYSTEMD_SERVICE_NAME, "--no-pager", "--full"];
        let output = self.systemctl(&args)?;
        Ok(diagnostic_output("systemctl", &args, &output))
    }

    fn apply(
        &self,
        _definition_path: &Path,
        definition_changed: bool,
        restart_running: bool,
        previous: ServiceStatus,
    ) -> Result<(), String> {
        if definition_changed || !previous.loaded {
            self.require_systemctl(&["daemon-reload"])?;
        }
        if previous.enabled != EnabledState::Enabled {
            self.require_systemctl(&["enable", SYSTEMD_SERVICE_NAME])?;
        }
        if restart_running {
            self.require_systemctl(&["restart", SYSTEMD_SERVICE_NAME])?;
        } else if previous.run_state != RunState::Running {
            self.require_systemctl(&["start", SYSTEMD_SERVICE_NAME])?;
        }
        Ok(())
    }

    fn restart(&self) -> Result<(), String> {
        self.require_systemctl(&["restart", SYSTEMD_SERVICE_NAME])
    }

    fn down(&self) -> Result<(), String> {
        let args = ["disable", "--now", SYSTEMD_SERVICE_NAME];
        let output = self.systemctl(&args)?;
        if output.code == 0 || is_missing(&output) {
            Ok(())
        } else {
            Err(command_failure("systemctl", &args, &output))
        }
    }

    fn uninstall(&self, user_home: &Path) -> Result<(), String> {
        self.down()?;
        pontia_runtime::local_service::remove_file_if_present(&self.definition_path(user_home))?;
        self.require_systemctl(&["daemon-reload"])
    }
}

fn parse_systemd_home(definition: &str) -> Result<PathBuf, String> {
    let values = systemd_environment_values(definition, "PONTIA_HOME");
    if values.len() != 1 {
        return Err(
            "pontia.service must contain exactly one PONTIA_HOME environment value".to_string(),
        );
    }
    Ok(PathBuf::from(systemd_unescape(values[0])?))
}

fn parse_systemd_environment_path(definition: &str, name: &str) -> Result<Option<PathBuf>, String> {
    let values = systemd_environment_values(definition, name);
    match values.as_slice() {
        [] => Ok(None),
        [value] => Ok(Some(PathBuf::from(systemd_unescape(value)?))),
        _ => Err(format!(
            "pontia.service contains multiple {name} environment values"
        )),
    }
}

fn systemd_environment_values<'a>(definition: &'a str, name: &str) -> Vec<&'a str> {
    let prefix = format!("Environment=\"{name}=");
    definition
        .lines()
        .filter_map(|line| {
            line.strip_prefix(&prefix)
                .and_then(|line| line.strip_suffix('"'))
        })
        .collect()
}

fn systemd_unescape(value: &str) -> Result<String, String> {
    let mut chars = value.chars().peekable();
    let mut decoded = String::new();
    while let Some(character) = chars.next() {
        match character {
            '\\' => match chars.next() {
                Some('\\') => decoded.push('\\'),
                Some('"') => decoded.push('"'),
                Some('n') => decoded.push('\n'),
                Some('r') => decoded.push('\r'),
                Some('t') => decoded.push('\t'),
                _ => return Err("pontia.service contains an unsupported escape".to_string()),
            },
            '%' if chars.next_if_eq(&'%').is_some() => decoded.push('%'),
            '%' => return Err("pontia.service contains an unescaped systemd specifier".to_string()),
            character => decoded.push(character),
        }
    }
    Ok(decoded)
}
