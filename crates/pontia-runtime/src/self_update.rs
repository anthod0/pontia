use crate::{ProcessFingerprint, ProcessObservation, detached_command, reap_detached_child};
use pontia_core::private_fs;
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io,
    path::{Path, PathBuf},
    process::Stdio,
};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    Succeeded,
    Failed,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Starting,
    Preparing,
    Installing,
    MaintainingClients,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Operation {
    pub operation_id: Uuid,
    pub status: Status,
    pub phase: Phase,
    pub from_version: String,
    pub target_version: Option<String>,
    pub error: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

#[derive(Serialize, Deserialize)]
struct Record {
    #[serde(flatten)]
    operation: Operation,
    worker: ProcessFingerprint,
}

fn directory(home: &Path) -> PathBuf {
    home.join("state/self-update")
}

fn lock(dir: &Path) -> io::Result<File> {
    let file = private_fs::open(
        &dir.join("state.lock"),
        OpenOptions::new().create(true).truncate(false).write(true),
    )?;
    file.lock()?;
    Ok(file)
}

fn save(path: &Path, record: &Record) -> io::Result<()> {
    let dir = path.parent().unwrap();
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut temp, record)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    File::open(dir)?.sync_all()
}

fn read(path: &Path) -> io::Result<Record> {
    Ok(serde_json::from_reader(File::open(path)?)?)
}

fn now() -> i64 {
    pontia_core::time::utc_now().unix_timestamp()
}

// Caller holds state.lock through recovery and the next state transition.
fn current(dir: &Path) -> io::Result<Option<Record>> {
    let path = dir.join("latest.json");
    let mut record = match read(&path) {
        Ok(record) => record,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if record.operation.status == Status::Running
        && record.worker.observe() == ProcessObservation::Exited
    {
        record.operation.status = Status::Failed;
        record.operation.error = Some("Update worker exited before reporting a result".into());
        record.operation.finished_at = Some(now());
        save(&path, &record)?;
    }
    Ok(Some(record))
}

pub fn latest(home: &Path) -> io::Result<Option<Operation>> {
    let dir = directory(home);
    if !dir.try_exists()? {
        return Ok(None);
    }
    let _guard = lock(&dir)?;
    Ok(current(&dir)?.map(|r| r.operation))
}

pub fn state(home: &Path, id: Uuid) -> io::Result<Operation> {
    let dir = directory(home);
    let _guard = lock(&dir)?;
    if let Some(record) = current(&dir)?
        && record.operation.operation_id == id
    {
        return Ok(record.operation);
    }
    Ok(read(&dir.join(format!("{id}.json")))?.operation)
}

pub fn start(home: &Path, cli: &Path, version: &str) -> io::Result<Operation> {
    let dir = directory(home);
    private_fs::directory(&dir)?;
    let _guard = lock(&dir)?;
    if let Some(previous) = current(&dir)? {
        if previous.operation.status == Status::Running {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Another update is running",
            ));
        }
        save(
            &dir.join(format!("{}.json", previous.operation.operation_id)),
            &previous,
        )?;
    }
    let id = Uuid::now_v7();
    let child = detached_command(cli, "Pontia self-update")?
        .arg("update-worker")
        .arg(id.to_string())
        .env("PONTIA_HOME", home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let worker = ProcessFingerprint::capture(child.id());
    reap_detached_child(child);
    let record = Record {
        worker: worker.ok_or_else(|| io::Error::other("Cannot identify update launcher"))?,
        operation: Operation {
            operation_id: id,
            phase: Phase::Starting,
            status: Status::Running,
            from_version: version.into(),
            target_version: None,
            error: None,
            started_at: now(),
            finished_at: None,
        },
    };
    save(&dir.join("latest.json"), &record)?;
    Ok(record.operation)
}

pub struct Worker {
    dir: PathBuf,
    record: Record,
}

impl Worker {
    pub fn claim(home: &Path, id: Uuid) -> io::Result<Self> {
        let dir = directory(home);
        let _guard = lock(&dir)?;
        let path = dir.join("latest.json");
        let mut record = read(&path)?;
        if record.operation.operation_id != id
            || record.operation.phase != Phase::Starting
            || record.operation.status != Status::Running
        {
            return Err(io::Error::other("No pending update with this operation ID"));
        }
        record.worker = ProcessFingerprint::capture(std::process::id())
            .ok_or_else(|| io::Error::other("Cannot identify update worker"))?;
        record.operation.phase = Phase::Preparing;
        save(&path, &record)?;
        Ok(Self { dir, record })
    }

    pub fn progress(&mut self, phase: Phase, target: &str) -> io::Result<()> {
        let _guard = lock(&self.dir)?;
        self.record.operation.phase = phase;
        self.record.operation.target_version = Some(target.into());
        save(&self.dir.join("latest.json"), &self.record)
    }

    pub fn finish(mut self, error: Option<String>) -> io::Result<()> {
        let _guard = lock(&self.dir)?;
        self.record.operation.status = if error.is_some() {
            Status::Failed
        } else {
            Status::Succeeded
        };
        self.record.operation.error = error;
        self.record.operation.finished_at = Some(now());
        save(&self.dir.join("latest.json"), &self.record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let cli = root.path().join("pontia");
        std::fs::write(
            &cli,
            r#"#!/bin/sh
test "$1" = update-worker || exit 1
for i in $(seq 1 300); do
    test -d "$PONTIA_HOME" && ! test -e "$PONTIA_HOME/release-$2" || exit 0
    sleep 0.05
done
"#,
        )
        .unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o700)).unwrap();
        (root, cli)
    }

    #[test]
    fn worker_finishes_after_the_launching_daemon_exits() {
        use std::{env, process::Command, thread, time::Duration};

        fn wait_until(mut ready: impl FnMut() -> bool) {
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while !ready() {
                assert!(std::time::Instant::now() < deadline);
                thread::sleep(Duration::from_millis(20));
            }
        }

        // Run the launching daemon and its worker in separate test processes.
        if let Ok(root) = env::var("PONTIA_TEST_UPDATE_ROOT") {
            let home = Path::new(&root);
            if let Ok(id) = env::var("PONTIA_TEST_WORKER_ID") {
                let mut worker = Worker::claim(home, id.parse().unwrap()).unwrap();
                worker.progress(Phase::Installing, "2.0").unwrap();
                wait_until(|| home.join("restarted").exists());
                worker.finish(None).unwrap();
            } else {
                let op = start(home, &home.join("pontia"), "1.0").unwrap();
                wait_until(|| state(home, op.operation_id).unwrap().phase == Phase::Installing);
            }
            return;
        }

        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let cli = home.join("pontia");
        std::fs::write(
            &cli,
            r#"#!/bin/sh
test "$1" = update-worker || exit 1
export PONTIA_TEST_WORKER_ID="$2"
exec "$PONTIA_TEST_BINARY" --exact "$PONTIA_TEST_NAME"
"#,
        )
        .unwrap();
        std::fs::set_permissions(cli, std::fs::Permissions::from_mode(0o700)).unwrap();
        let binary = env::current_exe().unwrap();
        let current = thread::current();
        let name = current.name().unwrap();
        let launcher = Command::new(&binary)
            .args(["--exact", name])
            .env("PONTIA_TEST_UPDATE_ROOT", home)
            .env("PONTIA_TEST_BINARY", &binary)
            .env("PONTIA_TEST_NAME", name)
            .status()
            .unwrap();
        assert!(launcher.success());
        let running = latest(home).unwrap().unwrap();
        assert_eq!(running.status, Status::Running);
        std::fs::write(home.join("restarted"), "").unwrap();
        wait_until(|| state(home, running.operation_id).unwrap().status == Status::Succeeded);
    }

    #[test]
    fn interrupted_update_can_be_retried_and_remains_queryable() {
        let (root, cli) = fixture();
        let home = root.path();
        let first = start(home, &cli, "1.0").unwrap();
        assert_eq!(
            start(home, &cli, "1.0").unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        std::fs::write(home.join(format!("release-{}", first.operation_id)), "").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if latest(home).unwrap().unwrap().status == Status::Failed {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let second = start(home, &cli, "1.0").unwrap();
        let mut worker = Worker::claim(home, second.operation_id).unwrap();
        assert!(Worker::claim(home, second.operation_id).is_err());
        worker.progress(Phase::Installing, "2.0").unwrap();
        assert_eq!(
            latest(home).unwrap().unwrap().target_version.as_deref(),
            Some("2.0")
        );
        worker.finish(None).unwrap();
        let completed = latest(home).unwrap().unwrap();
        assert_eq!(completed.status, Status::Succeeded);
        assert!(completed.finished_at.is_some());
        let failed = state(home, first.operation_id).unwrap();
        assert_eq!(failed.status, Status::Failed);
        assert!(failed.error.is_some());
        assert!(failed.finished_at.is_some());
    }
}
