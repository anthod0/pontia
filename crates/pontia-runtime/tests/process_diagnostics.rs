use pontia_runtime::{DiagnosedChild, ProcessFingerprint, process_exit};
use std::{
    fs,
    os::unix::process::ExitStatusExt,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

fn spawn(log: &Path, script: &str) -> DiagnosedChild {
    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(script)
        .current_dir(log.parent().unwrap());
    DiagnosedChild::spawn(command, pontia_core::private_fs::append_log(log).unwrap()).unwrap()
}

fn launch(log: &Path, script: &str) -> ProcessFingerprint {
    let child = spawn(log, script);
    let fingerprint = child.fingerprint.clone().unwrap();
    child.reap();
    fingerprint
}

fn wait_for<T>(mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for subprocess"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn exits_retain_each_process_status_and_only_its_last_stderr_bytes() {
    let root = tempfile::tempdir().unwrap();
    let log = root.path().join("host.log");
    let long = launch(
        &log,
        "dd if=/dev/zero bs=8192 count=32 >&2 2>/dev/null; printf '\\377end' >&2; exit 23",
    );
    let signal = launch(&log, "printf 'signal' >&2; kill -TERM $$");
    let long = wait_for(|| process_exit(&long));
    let signal = wait_for(|| process_exit(&signal));
    assert_eq!(long.status.code(), Some(23));
    let mut expected = vec![0; 8188];
    expected.extend(b"\xffend");
    assert_eq!(long.stderr_tail, expected);
    assert_eq!(signal.status.signal(), Some(libc::SIGTERM));
    assert_eq!(signal.stderr_tail, b"signal");
    assert_eq!(fs::metadata(log).unwrap().len(), 262144 + 4 + 6);
}

#[test]
fn inherited_stderr_keeps_logging_after_the_parent_exit_is_published() {
    let root = tempfile::tempdir().unwrap();
    let log = root.path().join("host.log");
    let launcher = spawn(
        &log,
        r#"
        (for i in $(seq 1 300); do
            if test -f release; then printf child >&2; exit; fi
            sleep 0.04
        done) &
        echo $! > service.pid
        printf parent >&2
        exit 17
    "#,
    );
    let pid = launcher.id();
    let service = wait_for(|| {
        let pid = fs::read_to_string(root.path().join("service.pid"))
            .ok()?
            .trim()
            .parse()
            .ok()?;
        ProcessFingerprint::capture(pid)
    });
    launcher.reap_for(service.clone());
    let exit = wait_for(|| process_exit(&service));
    assert_eq!(exit.pid, pid);
    assert_ne!(exit.pid, service.pid);
    assert_eq!(exit.status.code(), Some(17));
    assert_eq!(exit.stderr_tail, b"parent");
    fs::write(root.path().join("release"), "").unwrap();
    wait_for(|| (fs::read(&log).unwrap() == b"parentchild").then_some(()));
}

#[test]
fn child_keeps_logging_after_the_launching_daemon_exits() {
    const ROOT: &str = "PONTIA_STDERR_TEST_DIR";
    if let Some(root) = std::env::var_os(ROOT) {
        launch(
            &Path::new(&root).join("host.log"),
            r#"for i in $(seq 1 300); do
                if test -f release; then printf survived >&2; exit; fi
                sleep 0.04
            done"#,
        );
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "child_keeps_logging_after_the_launching_daemon_exits",
        ])
        .env(ROOT, root.path())
        .status()
        .unwrap();
    assert!(status.success());
    fs::write(root.path().join("release"), "").unwrap();
    wait_for(|| (fs::read(root.path().join("host.log")).unwrap() == b"survived").then_some(()));
}
