use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    fs,
    path::Path,
};

use pontia_client_codex::setup::inspect;
use pontia_runtime::local_service::{CommandOutput, CommandRunner};

#[derive(Debug, PartialEq, Eq)]
struct Call {
    program: String,
    args: Vec<String>,
    environment: Vec<(String, String)>,
}

#[derive(Default)]
struct FakeRunner {
    outputs: RefCell<VecDeque<CommandOutput>>,
    calls: RefCell<Vec<Call>>,
}

impl FakeRunner {
    fn with_outputs(outputs: Vec<CommandOutput>) -> Self {
        Self {
            outputs: RefCell::new(outputs.into()),
            calls: RefCell::new(Vec::new()),
        }
    }

    fn record(
        &self,
        program: &str,
        args: &[String],
        environment: &[(String, String)],
    ) -> Result<CommandOutput, String> {
        self.calls.borrow_mut().push(Call {
            program: program.to_string(),
            args: args.to_vec(),
            environment: environment.to_vec(),
        });
        self.outputs
            .borrow_mut()
            .pop_front()
            .ok_or_else(|| "unexpected command".to_string())
    }
}

impl CommandRunner for FakeRunner {
    fn run(&self, program: &str, args: &[String]) -> Result<CommandOutput, String> {
        self.record(program, args, &[])
    }

    fn run_with_env(
        &self,
        program: &str,
        args: &[String],
        environment: &[(String, String)],
    ) -> Result<CommandOutput, String> {
        self.record(program, args, environment)
    }
}

fn output(code: i32, stdout: &str, stderr: &str) -> CommandOutput {
    CommandOutput {
        code,
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;

    fs::write(path, "#!/bin/sh\n").expect("write executable");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("set executable mode");
}

#[test]
fn inspection_resolves_absolute_paths_and_checks_required_commands() {
    let test_root = tempfile::tempdir().expect("temp dir");
    let user_home = test_root.path().join("home");
    let codex_home = test_root.path().join("custom-codex");
    let bin = test_root.path().join("bin");
    fs::create_dir_all(&user_home).expect("create user home");
    fs::create_dir(&codex_home).expect("create Codex home");
    fs::create_dir(&bin).expect("create bin");
    make_executable(&bin.join("codex"));
    let runner = FakeRunner::with_outputs(vec![output(0, "codex-cli 1.0\n", "")]);
    let vars = HashMap::from([
        ("PATH".to_string(), bin.display().to_string()),
        ("CODEX_HOME".to_string(), codex_home.display().to_string()),
    ]);

    let setup = inspect(&vars, &user_home, &runner).expect("inspect Codex");

    assert_eq!(setup.executable, bin.join("codex"));
    assert_eq!(setup.home, codex_home.canonicalize().unwrap());
    let calls = runner.calls.into_inner();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].args, ["--version"]);
    assert_eq!(calls[0].program, bin.join("codex").to_str().unwrap());
    assert_eq!(
        calls[0].environment,
        [("CODEX_HOME".to_string(), codex_home.display().to_string())]
    );
}

#[test]
fn inspection_accepts_a_fresh_default_codex_home() {
    let test_root = tempfile::tempdir().expect("temp dir");
    let user_home = test_root.path().join("home");
    let bin = test_root.path().join("bin");
    fs::create_dir(&user_home).expect("create user home");
    fs::create_dir(&bin).expect("create bin");
    make_executable(&bin.join("codex"));
    let runner = FakeRunner::with_outputs(vec![output(0, "codex-cli 1.0\n", "")]);
    let vars = HashMap::from([("PATH".to_string(), bin.display().to_string())]);

    let setup = inspect(&vars, &user_home, &runner).expect("inspect fresh Codex home");

    assert_eq!(setup.home, user_home.join(".codex"));
    assert!(!setup.home.exists());
}

#[test]
fn inspection_reports_missing_executable_and_broken_executable() {
    let test_root = tempfile::tempdir().expect("temp dir");
    let user_home = test_root.path().join("home");
    let empty_bin = test_root.path().join("empty-bin");
    fs::create_dir(&user_home).expect("create user home");
    fs::create_dir(&empty_bin).expect("create empty bin");
    let vars = HashMap::from([("PATH".to_string(), empty_bin.display().to_string())]);
    let error = inspect(&vars, &user_home, &FakeRunner::default())
        .expect_err("missing Codex must fail inspection");
    assert!(error.contains("installed and executable"));

    make_executable(&empty_bin.join("codex"));
    let runner = FakeRunner::with_outputs(vec![output(2, "", "invalid executable")]);
    let error =
        inspect(&vars, &user_home, &runner).expect_err("broken executable must fail inspection");
    assert!(error.contains("Codex executable check"));
    assert!(error.contains("invalid executable"));
}
