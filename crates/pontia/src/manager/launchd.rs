use std::{
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use super::{
    CommandOutput, CommandRunner, LaunchdManager, command_failure, diagnostic_output, is_missing,
};
use crate::{
    definition::{LAUNCHD_LABEL, render_launchd_with_environment},
    lifecycle::{EnabledState, RunState, ServiceManager, ServiceStatus},
};

const RELOAD_ATTEMPTS: usize = 51;
const RELOAD_INTERVAL: Duration = Duration::from_millis(100);

impl<'a, R: CommandRunner> LaunchdManager<'a, R> {
    pub fn new(runner: &'a R, uid: u32) -> Self {
        Self::with_environment_paths(runner, uid, Vec::new(), &[], Vec::new())
    }

    pub fn with_environment_paths(
        runner: &'a R,
        uid: u32,
        environment_names: Vec<&'static str>,
        paths: &[(String, PathBuf)],
        executable_search_path: Vec<PathBuf>,
    ) -> Self {
        Self {
            runner,
            uid,
            environment_names,
            environment_paths: paths.to_vec(),
            executable_search_path,
        }
    }

    pub fn with_executable_search_path(mut self, paths: Vec<PathBuf>) -> Self {
        self.executable_search_path = paths;
        self
    }

    pub(super) fn domain(&self) -> String {
        format!("gui/{}", self.uid)
    }

    fn target(&self) -> String {
        format!("{}/{LAUNCHD_LABEL}", self.domain())
    }

    pub(super) fn launchctl(&self, args: Vec<String>) -> Result<CommandOutput, String> {
        self.runner.run("launchctl", &args)
    }

    pub(super) fn require_launchctl(&self, args: Vec<String>) -> Result<(), String> {
        let output = self.launchctl(args.clone())?;
        if output.code == 0 {
            Ok(())
        } else {
            let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
            Err(command_failure("launchctl", &refs, &output))
        }
    }

    fn wait_for_bootout(&self, target: &str) -> Result<(), String> {
        for attempt in 1..=RELOAD_ATTEMPTS {
            let output = self.launchctl(vec!["print".into(), target.into()])?;
            if output.code != 0 {
                if is_missing(&output) {
                    return Ok(());
                }
                return Err(command_failure("launchctl", &["print", target], &output));
            }
            if attempt < RELOAD_ATTEMPTS {
                thread::sleep(RELOAD_INTERVAL);
            }
        }
        Err(format!(
            "timed out waiting for launchctl bootout to remove {target}"
        ))
    }

    fn bootstrap(&self, path: &str) -> Result<(), String> {
        let domain = self.domain();
        let args = ["bootstrap", &domain, path];
        let mut attempts = 1;
        loop {
            let output = self.launchctl(args.iter().map(|arg| arg.to_string()).collect())?;
            if output.code == 0 {
                return Ok(());
            }
            // launchd can still be finishing teardown after the job disappears from print.
            let in_progress = [&output.stderr, &output.stdout].iter().any(|text| {
                text.to_ascii_lowercase()
                    .contains("operation already in progress")
            });
            if !in_progress || attempts == RELOAD_ATTEMPTS {
                return Err(command_failure("launchctl", &args, &output));
            }
            attempts += 1;
            thread::sleep(RELOAD_INTERVAL);
        }
    }

    /// Resolve the actual executable of the running per-user daemon.
    pub fn running_executable(&self) -> Result<PathBuf, String> {
        let target = self.target();
        let args = vec!["print".to_string(), target];
        let output = self.launchctl(args.clone())?;
        if output.code != 0 {
            let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
            return Err(command_failure("launchctl", &refs, &output));
        }
        let path = property_with_spaces(&output.stdout, "program")
            .ok_or_else(|| "Pontia service has no running executable".to_string())?;
        std::fs::canonicalize(path)
            .map_err(|error| format!("cannot resolve the running Pontia daemon: {error}"))
    }
}

impl<R: CommandRunner> ServiceManager for LaunchdManager<'_, R> {
    fn definition_path(&self, user_home: &Path) -> PathBuf {
        user_home.join("Library/LaunchAgents/dev.pontia.pontiad.plist")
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
                    .map(|definition| parse_launchd_environment_path(definition, name))
                    .transpose()?
                    .flatten(),
            };
            if let Some(path) = path {
                paths.push(((*name).to_string(), path));
            }
        }

        let search_path = if self.executable_search_path.is_empty() {
            previous_definition
                .map(|definition| parse_launchd_environment_value(definition, "PATH"))
                .transpose()?
                .flatten()
                .map(|path| std::env::split_paths(&path).collect())
                .unwrap_or_default()
        } else {
            self.executable_search_path.clone()
        };
        render_launchd_with_environment(pontiad, pontia_home, auth_origin, &paths, &search_path)
    }

    fn persisted_home(&self, definition: &str) -> Result<PathBuf, String> {
        parse_launchd_home(definition)
    }

    fn persisted_client_paths(&self, definition: &str) -> Result<Vec<(String, PathBuf)>, String> {
        self.environment_names
            .iter()
            .filter_map(|name| {
                parse_launchd_environment_path(definition, name)
                    .transpose()
                    .map(|path| path.map(|path| ((*name).to_string(), path)))
            })
            .collect()
    }

    fn status(&self) -> Result<ServiceStatus, String> {
        let domain = self.domain();
        let disabled_args = vec!["print-disabled".to_string(), domain];
        let disabled = self.launchctl(disabled_args.clone())?;
        if disabled.code != 0 {
            let refs = disabled_args.iter().map(String::as_str).collect::<Vec<_>>();
            return Err(command_failure("launchctl", &refs, &disabled));
        }
        let is_disabled = disabled
            .stdout
            .lines()
            .any(|line| line.contains(&format!("\"{LAUNCHD_LABEL}\"")) && line.contains("=> true"));

        let target = self.target();
        let print_args = vec!["print".to_string(), target];
        let printed = self.launchctl(print_args.clone())?;
        if printed.code != 0 {
            if is_missing(&printed) {
                return Ok(ServiceStatus {
                    enabled: if is_disabled {
                        EnabledState::Disabled
                    } else {
                        EnabledState::Enabled
                    },
                    loaded: false,
                    run_state: RunState::Stopped,
                });
            }
            let refs = print_args.iter().map(String::as_str).collect::<Vec<_>>();
            return Err(command_failure("launchctl", &refs, &printed));
        }

        let state = property_with_spaces(&printed.stdout, "state");
        let run_state = match state {
            Some("running") => RunState::Running,
            Some("waiting") => RunState::Starting,
            Some("exited")
                if property_with_spaces(&printed.stdout, "last exit code") == Some("0") =>
            {
                RunState::Stopped
            }
            Some("exited") => RunState::Failed,
            _ => RunState::Starting,
        };
        Ok(ServiceStatus {
            enabled: if is_disabled {
                EnabledState::Disabled
            } else {
                EnabledState::Enabled
            },
            loaded: true,
            run_state,
        })
    }

    fn failure_diagnostic(&self) -> Result<String, String> {
        let target = self.target();
        let args = vec!["print".to_string(), target];
        let output = self.launchctl(args.clone())?;
        let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
        Ok(diagnostic_output("launchctl", &refs, &output))
    }

    fn apply(
        &self,
        definition_path: &Path,
        definition_changed: bool,
        restart_running: bool,
        previous: ServiceStatus,
    ) -> Result<(), String> {
        let target = self.target();
        if previous.enabled != EnabledState::Enabled {
            self.require_launchctl(vec!["enable".to_string(), target.clone()])?;
        }
        if definition_changed || !previous.loaded {
            let path = definition_path.to_str().ok_or_else(|| {
                format!(
                    "launchd definition path is not valid UTF-8: {}",
                    definition_path.display()
                )
            })?;
            if previous.loaded {
                self.require_launchctl(vec!["bootout".into(), target.clone()])?;
                self.wait_for_bootout(&target)?;
            }
            self.bootstrap(path)?;
        } else if restart_running || previous.run_state != RunState::Running {
            self.require_launchctl(vec!["kickstart".to_string(), "-k".to_string(), target])?;
        }
        Ok(())
    }

    fn restart(&self) -> Result<(), String> {
        self.require_launchctl(vec![
            "kickstart".to_string(),
            "-k".to_string(),
            self.target(),
        ])
    }

    fn down(&self) -> Result<(), String> {
        let status = self.status()?;
        let target = self.target();
        if status.loaded {
            self.require_launchctl(vec!["bootout".to_string(), target.clone()])?;
        }
        self.require_launchctl(vec!["disable".to_string(), target])
    }

    fn uninstall(&self, user_home: &Path) -> Result<(), String> {
        self.down()?;
        pontia_runtime::local_service::remove_file_if_present(&self.definition_path(user_home))
    }
}

fn property_with_spaces<'a>(contents: &'a str, name: &str) -> Option<&'a str> {
    contents.lines().find_map(|line| {
        let line = line.trim();
        line.strip_prefix(name)
            .and_then(|rest| rest.trim().strip_prefix('='))
            .map(str::trim)
    })
}

fn parse_launchd_home(definition: &str) -> Result<PathBuf, String> {
    parse_launchd_environment_path(definition, "PONTIA_HOME")?
        .ok_or_else(|| "launchd definition is missing PONTIA_HOME".to_string())
}

fn parse_launchd_environment_path(definition: &str, name: &str) -> Result<Option<PathBuf>, String> {
    parse_launchd_environment_value(definition, name).map(|value| value.map(PathBuf::from))
}

fn parse_launchd_environment_value(definition: &str, name: &str) -> Result<Option<String>, String> {
    if !definition.starts_with("<?xml ") || !definition.trim_end().ends_with("</plist>") {
        return Err("launchd definition is not a complete XML plist".to_string());
    }
    let marker = format!("<key>{name}</key>\n    <string>");
    let mut matches = definition.match_indices(&marker);
    let Some((marker_index, _)) = matches.next() else {
        return Ok(None);
    };
    if matches.next().is_some() {
        return Err(format!(
            "launchd definition contains multiple {name} values"
        ));
    }
    let value = &definition[marker_index + marker.len()..];
    let value = value
        .split_once("</string>")
        .map(|(value, _)| value)
        .ok_or_else(|| format!("launchd {name} value is malformed"))?;
    xml_unescape(value).map(Some)
}

fn xml_unescape(value: &str) -> Result<String, String> {
    if value.contains('<') {
        return Err("launchd PONTIA_HOME value contains unexpected XML markup".to_string());
    }
    let mut decoded = String::new();
    let mut rest = value;
    while let Some(index) = rest.find('&') {
        decoded.push_str(&rest[..index]);
        rest = &rest[index..];
        let (entity, character) = [
            ("&amp;", '&'),
            ("&lt;", '<'),
            ("&gt;", '>'),
            ("&quot;", '"'),
            ("&apos;", '\''),
        ]
        .into_iter()
        .find(|(entity, _)| rest.starts_with(entity))
        .ok_or_else(|| "launchd PONTIA_HOME value contains an unknown XML entity".to_string())?;
        decoded.push(character);
        rest = &rest[entity.len()..];
    }
    decoded.push_str(rest);
    Ok(decoded)
}
