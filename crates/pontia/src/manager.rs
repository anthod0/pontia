mod auto_update;
mod launchd;
mod systemd;

use std::path::PathBuf;

pub use pontia_runtime::local_service::{CommandOutput, CommandRunner, ProcessCommandRunner};

pub struct SystemdManager<'a, R> {
    runner: &'a R,
    environment_names: Vec<&'static str>,
    environment_paths: Vec<(String, PathBuf)>,
    executable_search_path: Vec<PathBuf>,
}

pub struct LaunchdManager<'a, R> {
    runner: &'a R,
    uid: u32,
    environment_names: Vec<&'static str>,
    environment_paths: Vec<(String, PathBuf)>,
    executable_search_path: Vec<PathBuf>,
}

fn property<'a>(contents: &'a str, name: &str) -> Option<&'a str> {
    contents
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{name}=")))
        .map(str::trim)
}

fn diagnostic_output(program: &str, args: &[&str], output: &CommandOutput) -> String {
    let stdout = output.stdout.trim();
    let stderr = output.stderr.trim();
    let detail = match (stdout.is_empty(), stderr.is_empty()) {
        (false, false) => format!("{stdout}\n{stderr}"),
        (false, true) => stdout.to_string(),
        (true, false) => stderr.to_string(),
        (true, true) => "no diagnostic output".to_string(),
    };
    format!(
        "{} {} (exit code {}): {detail}",
        program,
        args.join(" "),
        output.code
    )
}

fn command_failure(program: &str, args: &[&str], output: &CommandOutput) -> String {
    let detail = if output.stderr.trim().is_empty() {
        output.stdout.trim()
    } else {
        output.stderr.trim()
    };
    format!(
        "{} {} failed with exit code {}: {}",
        program,
        args.join(" "),
        output.code,
        detail
    )
}

fn is_missing(output: &CommandOutput) -> bool {
    let text = format!("{}\n{}", output.stdout, output.stderr).to_ascii_lowercase();
    text.contains("does not exist")
        || text.contains("not found")
        || text.contains("could not find service")
        || text.contains("no such process")
}
