use pontia_runtime::client_operations::{Action, Status, cancel, latest, read_log, run, run_setup};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    thread,
    time::{Duration, Instant},
};

fn executable(root: &Path, script: &str) -> std::path::PathBuf {
    let path = root.join("fake-pontia");
    fs::write(
        &path,
        format!("#!/bin/sh\n[ \"$1\" = setup ] && [ \"$2\" = sample ] || exit 90\n{script}\n"),
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    path
}

#[test]
fn setup_records_the_real_exit_result_and_combined_output_for_later_readers() {
    for (exit, status) in [(0, Status::Succeeded), (7, Status::Failed)] {
        let root = tempfile::tempdir().unwrap();
        let cli = executable(
            root.path(),
            &format!("echo installed; echo diagnostic >&2; exit {exit}"),
        );
        let state = run_setup(root.path(), &cli, "test-client", "default", "sample").unwrap();
        assert_eq!(state.action, Action::Setup);
        assert!(state.method_id.is_none());
        let result = latest(root.path()).unwrap().unwrap();
        assert_eq!(result.status, status);
        assert!(read_log(root.path(), state.id, 0).unwrap() == b"installed\ndiagnostic\n");
        assert_eq!(result.error.is_some(), exit != 0);
        assert_eq!(latest(root.path()).unwrap().unwrap().status, status);
    }
}

#[test]
fn setup_blocks_installs_and_can_be_cancelled_and_retried() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let cli = executable(home, "echo ready; sleep 30");
    thread::scope(|scope| {
        let worker = scope.spawn(|| run_setup(home, &cli, "test-client", "default", "sample"));
        let deadline = Instant::now() + Duration::from_secs(5);
        let id = loop {
            if let Some(state) = latest(home).unwrap()
                && !read_log(home, state.id, 0).unwrap().is_empty()
            {
                break state.id;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        };
        let duplicate = run(home, "other", "default", "test", |_| Ok(()));
        cancel(home, id).unwrap();
        assert_eq!(
            duplicate.unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        assert_eq!(worker.join().unwrap().unwrap().status, Status::Cancelled);
        assert_eq!(latest(home).unwrap().unwrap().status, Status::Cancelled);
    });
    let cli = executable(home, "echo done");
    assert_eq!(
        run_setup(home, &cli, "test-client", "default", "sample")
            .unwrap()
            .status,
        Status::Succeeded
    );
}
