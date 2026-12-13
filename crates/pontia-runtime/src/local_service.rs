use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub trait CommandRunner {
    fn run(&self, program: &str, args: &[String]) -> Result<CommandOutput, String>;

    fn run_with_env(
        &self,
        program: &str,
        args: &[String],
        environment: &[(String, String)],
    ) -> Result<CommandOutput, String> {
        if environment.is_empty() {
            self.run(program, args)
        } else {
            Err(format!(
                "command runner does not support an explicit environment for {program}"
            ))
        }
    }

    /// Captures output without interpreting it and returns only the exit code.
    fn run_status(&self, program: &str, args: &[String]) -> Result<i32, String> {
        self.run(program, args).map(|output| output.code)
    }

    fn run_interactive(&self, program: &str, args: &[String]) -> Result<i32, String> {
        self.run(program, args).map(|output| output.code)
    }
}

#[cfg(target_os = "linux")]
pub fn linger_enabled<R: CommandRunner + ?Sized>(
    runner: &R,
    username: &str,
) -> Result<bool, String> {
    let output = runner.run(
        "loginctl",
        &[
            "show-user".into(),
            username.into(),
            "--property=Linger".into(),
            "--value".into(),
        ],
    )?;
    if output.code != 0 {
        return Err(format!(
            "loginctl show-user {username} failed: {}",
            output.stderr.trim()
        ));
    }
    Ok(output.stdout.trim() == "yes")
}

#[derive(Debug, Default)]
pub struct ProcessCommandRunner;

impl CommandRunner for ProcessCommandRunner {
    fn run(&self, program: &str, args: &[String]) -> Result<CommandOutput, String> {
        run_process(program, args, &[])
    }

    fn run_with_env(
        &self,
        program: &str,
        args: &[String],
        environment: &[(String, String)],
    ) -> Result<CommandOutput, String> {
        run_process(program, args, environment)
    }

    fn run_status(&self, program: &str, args: &[String]) -> Result<i32, String> {
        crate::child_command(program)
            .args(args)
            .output()
            .map(|output| output.status.code().unwrap_or(-1))
            .map_err(|error| format!("failed to execute {program}: {error}"))
    }

    fn run_interactive(&self, program: &str, args: &[String]) -> Result<i32, String> {
        crate::child_command(program)
            .args(args)
            .status()
            .map(|status| status.code().unwrap_or(-1))
            .map_err(|error| format!("failed to execute {program}: {error}"))
    }
}

fn run_process(
    program: &str,
    args: &[String],
    environment: &[(String, String)],
) -> Result<CommandOutput, String> {
    let mut command = std::process::Command::new(program);
    command
        .args(args)
        .envs(environment.iter().map(|(key, value)| (key, value)));
    crate::clear_session_environment(&mut command);
    let output = command
        .output()
        .map_err(|error| format!("failed to execute {program}: {error}"))?;
    Ok(CommandOutput {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8(output.stdout)
            .map_err(|_| format!("{program} stdout is not valid UTF-8"))?,
        stderr: String::from_utf8(output.stderr)
            .map_err(|_| format!("{program} stderr is not valid UTF-8"))?,
    })
}

pub trait DefinitionStore {
    fn read(&self, path: &Path) -> Result<Option<String>, String>;
    fn install(&self, path: &Path, contents: &str) -> Result<bool, String>;
}

pub fn remove_file_if_present(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("failed to remove {}: {error}", path.display())),
    }
}

pub fn service_executable_search_path(
    inherited_path: Option<&OsStr>,
) -> Result<Vec<PathBuf>, String> {
    let inherited_path = inherited_path.ok_or("PATH must be set to configure the service")?;
    let mut paths = Vec::new();
    for directory in env::split_paths(inherited_path) {
        if directory.is_absolute() && !paths.contains(&directory) {
            paths.push(directory);
        }
    }
    if paths.is_empty() {
        return Err("PATH must contain an absolute directory to configure the service".into());
    }
    Ok(paths)
}

pub fn absolute_utf8_path<'a>(path: &'a Path, description: &str) -> Result<&'a str, String> {
    if !path.is_absolute() {
        return Err(format!(
            "{description} must be an absolute path: {}",
            path.display()
        ));
    }
    path.to_str()
        .ok_or_else(|| format!("{description} is not valid UTF-8: {}", path.display()))
}

pub fn xml_escape(value: &str) -> Result<String, String> {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if character.is_control() && !matches!(character, '\t' | '\n' | '\r') {
            return Err("value contains a character that XML 1.0 cannot represent".into());
        }
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            character => escaped.push(character),
        }
    }
    Ok(escaped)
}

pub fn systemd_quote(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            '%' => escaped.push_str("%%"),
            character => escaped.push(character),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_strips_session_overrides_and_preserves_configuration() {
        let output = ProcessCommandRunner
            .run_with_env(
                "/bin/sh",
                &[
                    "-c".into(),
                    r#"test -z "${PONTIA_SESSION_TOKEN+x}" && test "$PONTIA_HOME" = /managed"#
                        .into(),
                ],
                &[
                    ("PONTIA_SESSION_TOKEN".into(), "parent".into()),
                    ("PONTIA_HOME".into(), "/managed".into()),
                ],
            )
            .unwrap();
        assert_eq!(output.code, 0);
    }

    #[test]
    fn service_search_path_keeps_absolute_directories_in_order() {
        let paths = service_executable_search_path(Some(OsStr::new(
            ":/custom/pontia/bin:tools:/opt/agent tools/bin:.:/usr/bin:/custom/pontia/bin:",
        )))
        .unwrap();
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/custom/pontia/bin"),
                PathBuf::from("/opt/agent tools/bin"),
                PathBuf::from("/usr/bin"),
            ]
        );
    }

    #[test]
    fn service_search_path_requires_an_absolute_directory() {
        for path in [None, Some(OsStr::new("")), Some(OsStr::new(".:tools:"))] {
            assert!(service_executable_search_path(path).is_err());
        }
    }
}
