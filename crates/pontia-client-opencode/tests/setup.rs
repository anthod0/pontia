use pontia_agent_control::client_contract::{ClientSetup, DetectionContext};
use pontia_client_opencode::setup::{
    OpenCodeProbe, OpenCodeSetup, SYSTEMD_SERVICE_NAME, ServiceUserIdentity,
    definition_has_start_command, initialize, initialize_launchd, inspect, integration,
    render_launchd, render_systemd, uninstall_launchd,
};
use pontia_runtime::local_service::{CommandOutput, CommandRunner, DefinitionStore};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
};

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
            program: program.into(),
            args: args.to_vec(),
            environment: environment.to_vec(),
        });
        self.outputs
            .borrow_mut()
            .pop_front()
            .ok_or_else(|| "unexpected command".into())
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

#[derive(Default)]
struct FakeStore {
    installs: RefCell<Vec<(PathBuf, String)>>,
    unchanged: bool,
}

impl DefinitionStore for FakeStore {
    fn read(&self, _path: &Path) -> Result<Option<String>, String> {
        Ok(None)
    }

    fn install(&self, path: &Path, contents: &str) -> Result<bool, String> {
        self.installs
            .borrow_mut()
            .push((path.to_path_buf(), contents.into()));
        Ok(!self.unchanged)
    }
}

#[derive(Default)]
struct FakeProbe {
    roots: RefCell<Vec<PathBuf>>,
}

impl OpenCodeProbe for FakeProbe {
    fn probe(&self, state_home: &Path) -> Result<(), String> {
        self.roots.borrow_mut().push(state_home.to_path_buf());
        Ok(())
    }
}

fn output(code: i32, stdout: &str, stderr: &str) -> CommandOutput {
    CommandOutput {
        code,
        stdout: stdout.into(),
        stderr: stderr.into(),
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, "#!/bin/sh\n").unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn inspection_requires_v2_service_commands_and_preserves_explicit_xdg_state_home() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let bin = home.join(".opencode/bin");
    let state = root.path().join("state");
    fs::create_dir_all(&bin).unwrap();
    make_executable(&bin.join("opencode"));
    let vars = HashMap::from([
        ("PATH".into(), root.path().display().to_string()),
        ("XDG_STATE_HOME".into(), state.display().to_string()),
    ]);
    let runner = FakeRunner::with_outputs(vec![
        output(0, "alice\n", ""),
        output(0, "2.4.3\n", ""),
        output(0, "start help\n", ""),
        output(0, "status help\n", ""),
    ]);

    let setup = inspect(&vars, &home, &runner).unwrap();

    assert_eq!(setup.executable, bin.join("opencode"));
    assert_eq!(setup.state_home, state);
    assert!(setup.explicit_state_home);
    assert_eq!(
        setup.service_path,
        home.join(".config/systemd/user/pontia-opencode.service")
    );
    let calls = runner.calls.into_inner();
    assert_eq!(calls[2].args, ["service", "start", "--help"]);
    assert_eq!(calls[3].args, ["service", "status", "--help"]);
    assert_eq!(
        calls[1].environment,
        [(
            "XDG_STATE_HOME".into(),
            setup.state_home.display().to_string()
        )]
    );
}

#[cfg(target_os = "linux")]
#[test]
fn inspection_rejects_a_v1_binary_without_service_start() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let bin = root.path().join("bin");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir(&bin).unwrap();
    make_executable(&bin.join("opencode"));
    let vars = HashMap::from([("PATH".into(), bin.display().to_string())]);
    let runner = FakeRunner::with_outputs(vec![
        output(0, "alice\n", ""),
        output(0, "1.0\n", ""),
        output(2, "", "unknown command service"),
    ]);

    let error = inspect(&vars, &home, &runner).unwrap_err();

    assert!(error.contains("OpenCode v2 service start capability check"));
    assert!(error.contains("unknown command service"));
}

#[test]
fn renders_systemd_and_launchd_with_optional_xdg_state_home() {
    let systemd = render_systemd(
        Path::new("/home/alice/OpenCode App/opencode"),
        Some(Path::new("/home/alice/state%dev")),
    )
    .unwrap();
    assert!(systemd.contains("Type=oneshot"));
    assert!(systemd.contains("KillMode=process"));
    assert!(systemd.contains(" service start"));
    assert!(systemd.contains("XDG_STATE_HOME=/home/alice/state%%dev"));
    assert!(
        !render_systemd(Path::new("/usr/bin/opencode"), None)
            .unwrap()
            .contains("XDG_STATE_HOME")
    );

    let launchd = render_launchd(
        Path::new("/Applications/OpenCode & Co/opencode"),
        Some(Path::new("/Users/alice/State <dev>")),
    )
    .unwrap();
    assert!(launchd.contains("<string>service</string>\n    <string>start</string>"));
    assert!(launchd.contains("<key>PATH</key>"));
    assert!(launchd.contains("/Users/alice/State &lt;dev&gt;"));
    assert!(
        !render_launchd(Path::new("/usr/bin/opencode"), None)
            .unwrap()
            .contains("XDG_STATE_HOME")
    );
    assert!(definition_has_start_command(&systemd, false));
    assert!(definition_has_start_command(&launchd, true));
    assert!(!definition_has_start_command(
        "<string>service</string>",
        true
    ));
}

fn launchd_setup(root: &Path) -> OpenCodeSetup {
    OpenCodeSetup {
        executable: PathBuf::from("/opt/homebrew/bin/opencode"),
        state_home: root.join("state"),
        explicit_state_home: true,
        service_user: ServiceUserIdentity::LaunchdUid(501),
        service_path: root.join("dev.pontia.opencode-service.plist"),
        executable_search_path: vec![PathBuf::from("/opt/homebrew/bin")],
    }
}

#[test]
fn launchd_initialization_and_idempotence_use_the_expected_user_domain() {
    let root = tempfile::tempdir().unwrap();
    let setup = launchd_setup(root.path());
    let runner = FakeRunner::with_outputs(vec![
        output(113, "", "Could not find service"),
        output(0, "", ""),
        output(0, "", ""),
        output(0, "http://127.0.0.1:49374\n", ""),
        output(0, "state = exited", ""),
        output(0, "disabled services = {}", ""),
    ]);
    let store = FakeStore::default();

    initialize_launchd(&setup, 501, &runner, &store, &FakeProbe::default()).unwrap();

    assert!(
        store.installs.borrow()[0]
            .1
            .contains("<key>RunAtLoad</key>")
    );
    assert_eq!(
        runner
            .calls
            .into_inner()
            .into_iter()
            .map(|call| call.args)
            .collect::<Vec<_>>(),
        vec![
            vec!["bootout", "gui/501/dev.pontia.opencode-service"],
            vec!["enable", "gui/501/dev.pontia.opencode-service"],
            vec!["bootstrap", "gui/501", setup.service_path.to_str().unwrap(),],
            vec!["service", "status"],
            vec!["print", "gui/501/dev.pontia.opencode-service"],
            vec!["print-disabled", "gui/501"],
        ]
    );

    let runner = FakeRunner::with_outputs(vec![
        output(0, "state = exited", ""),
        output(0, "disabled services = {}", ""),
        output(0, "http://127.0.0.1:49374\n", ""),
        output(0, "state = exited", ""),
        output(0, "disabled services = {}", ""),
    ]);
    let store = FakeStore {
        unchanged: true,
        ..Default::default()
    };
    initialize_launchd(&setup, 501, &runner, &store, &FakeProbe::default()).unwrap();
    assert!(runner.calls.borrow().iter().all(|call| {
        !call
            .args
            .iter()
            .any(|arg| matches!(arg.as_str(), "bootout" | "enable" | "bootstrap"))
    }));
}

#[test]
fn launchd_uninstall_unloads_the_agent_without_removing_opencode_data() {
    let root = tempfile::tempdir().unwrap();
    let plist = root.path().join("dev.pontia.opencode-service.plist");
    let data = root.path().join("state/opencode/user-data");
    fs::create_dir_all(data.parent().unwrap()).unwrap();
    fs::write(&plist, "plist").unwrap();
    fs::write(&data, "keep").unwrap();
    let runner = FakeRunner::with_outputs(vec![
        output(0, "state = exited", ""),
        output(0, "", ""),
        output(0, "", ""),
    ]);

    uninstall_launchd(&plist, "gui/501", &runner).unwrap();

    assert!(!plist.exists());
    assert_eq!(fs::read_to_string(data).unwrap(), "keep");
    assert_eq!(
        runner
            .calls
            .into_inner()
            .into_iter()
            .map(|call| call.args)
            .collect::<Vec<_>>(),
        vec![
            vec!["print", "gui/501/dev.pontia.opencode-service"],
            vec!["bootout", "gui/501/dev.pontia.opencode-service"],
            vec!["disable", "gui/501/dev.pontia.opencode-service"],
        ]
    );
}

#[cfg(target_os = "linux")]
fn linux_setup(root: &Path) -> OpenCodeSetup {
    OpenCodeSetup {
        executable: PathBuf::from("/opt/opencode/bin/opencode"),
        state_home: root.join("state"),
        explicit_state_home: true,
        service_user: ServiceUserIdentity::SystemdUsername("alice".into()),
        service_path: root.join(SYSTEMD_SERVICE_NAME),
        executable_search_path: vec![PathBuf::from("/opt/opencode/bin")],
    }
}

#[cfg(target_os = "linux")]
#[test]
fn initialization_installs_enables_and_verifies_the_service() {
    let root = tempfile::tempdir().unwrap();
    let setup = linux_setup(root.path());
    let runner = FakeRunner::with_outputs(vec![
        output(0, "", ""),
        output(0, "yes\n", ""),
        output(0, "", ""),
        output(0, "http://127.0.0.1:49374\n", ""),
        output(0, "enabled\n", ""),
        output(0, "yes\n", ""),
    ]);
    let store = FakeStore::default();
    let probe = FakeProbe::default();

    initialize(&setup, &runner, &store, &probe).unwrap();

    let installed = store.installs.into_inner();
    assert_eq!(installed[0].0, setup.service_path);
    assert!(installed[0].1.contains("service start"));
    assert_eq!(probe.roots.borrow().as_slice(), &[setup.state_home]);
    let calls = runner.calls.into_inner();
    assert_eq!(
        calls
            .iter()
            .map(|call| call.args.clone())
            .collect::<Vec<_>>(),
        vec![
            vec!["--user", "daemon-reload"],
            vec!["show-user", "alice", "--property=Linger", "--value"],
            vec!["--user", "enable", "--now", SYSTEMD_SERVICE_NAME],
            vec!["service", "status"],
            vec!["--user", "is-enabled", SYSTEMD_SERVICE_NAME],
            vec!["show-user", "alice", "--property=Linger", "--value"],
        ]
    );
}

#[cfg(target_os = "linux")]
#[test]
fn enables_linger_when_disabled() {
    let root = tempfile::tempdir().unwrap();
    let setup = linux_setup(root.path());
    let runner = FakeRunner::with_outputs(vec![
        output(0, "", ""),
        output(0, "no\n", ""),
        output(0, "", ""),
        output(0, "", ""),
        output(0, "http://127.0.0.1:49374\n", ""),
        output(0, "enabled\n", ""),
        output(0, "yes\n", ""),
    ]);
    initialize(
        &setup,
        &runner,
        &FakeStore::default(),
        &FakeProbe::default(),
    )
    .unwrap();
    assert!(
        runner
            .calls
            .borrow()
            .iter()
            .any(|call| call.program == "loginctl" && call.args == ["enable-linger", "alice"])
    );
}

#[cfg(target_os = "linux")]
#[test]
fn unchanged_healthy_definition_skips_reload() {
    let root = tempfile::tempdir().unwrap();
    let setup = linux_setup(root.path());
    let runner = FakeRunner::with_outputs(vec![
        output(0, "enabled\n", ""),
        output(0, "yes\n", ""),
        output(0, "http://127.0.0.1:49374\n", ""),
        output(0, "enabled\n", ""),
        output(0, "yes\n", ""),
    ]);
    let store = FakeStore {
        unchanged: true,
        ..Default::default()
    };

    initialize(&setup, &runner, &store, &FakeProbe::default()).unwrap();

    assert!(runner.calls.borrow().iter().all(|call| {
        !call
            .args
            .iter()
            .any(|arg| matches!(arg.as_str(), "daemon-reload" | "enable-linger" | "--now"))
    }));
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn setup_detection_and_uninstall_manage_only_the_unit_file() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let pontia = root.path().join("pontia");
    let state = root.path().join("state/opencode");
    let unit = home.join(".config/systemd/user/pontia-opencode.service");
    fs::create_dir_all(unit.parent().unwrap()).unwrap();
    fs::create_dir_all(&state).unwrap();
    fs::write(&unit, "ExecStart=/usr/bin/opencode service start\n").unwrap();
    fs::write(state.join("user-data"), "keep").unwrap();
    let vars = HashMap::from([
        ("HOME".into(), home.display().to_string()),
        (
            "XDG_STATE_HOME".into(),
            root.path().join("state").display().to_string(),
        ),
    ]);
    let context = DetectionContext {
        vars: &vars,
        pontia_home: &pontia,
    };

    assert_eq!(
        integration().detect_setup(&context).await.unwrap(),
        ClientSetup::Initialized
    );

    let runner = FakeRunner::with_outputs(vec![output(0, "", ""), output(0, "", "")]);
    let uninstall = integration()
        .prepare_uninstall(&vars, &home, &runner)
        .unwrap()
        .unwrap();
    uninstall.uninstall(&runner).unwrap();

    assert!(!unit.exists());
    assert_eq!(fs::read_to_string(state.join("user-data")).unwrap(), "keep");
    assert_eq!(
        runner
            .calls
            .into_inner()
            .into_iter()
            .map(|call| call.args)
            .collect::<Vec<_>>(),
        vec![
            vec!["--user", "disable", "--now", SYSTEMD_SERVICE_NAME],
            vec!["--user", "daemon-reload"],
        ]
    );

    assert_eq!(
        integration().detect_setup(&context).await.unwrap(),
        ClientSetup::Required(format!(
            "Missing OpenCode autostart definition {}",
            unit.display()
        ))
    );
}
