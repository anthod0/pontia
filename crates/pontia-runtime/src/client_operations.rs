use crate::process::{ProcessFingerprint, ProcessObservation};
use pontia_core::{private_fs, time::utc_now};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Read, Seek, SeekFrom, Write},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Stdio,
    thread,
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;
use time::OffsetDateTime;
use uuid::Uuid;

const WORKER_OPERATION_ID: &str = "PONTIA_CLIENT_OPERATION_ID";
const LATEST_TTL_SECONDS: i64 = 60 * 60;

mod recipes;
pub use recipes::{ManagedInstall, PackageManager, ScriptSource, writable_directory};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    #[default]
    Install,
    Upgrade,
    Setup,
}

impl Action {
    pub fn phase(self) -> Phase {
        match self {
            Self::Install => Phase::Installing,
            Self::Upgrade => Phase::Upgrading,
            Self::Setup => Phase::SettingUp,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Preflight,
    Installing,
    Upgrading,
    Verifying,
    SettingUp,
    Done,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OperationState {
    pub id: Uuid,
    pub client_type: String,
    pub client_key: String,
    pub method_id: Option<String>,
    #[serde(default)]
    pub action: Action,
    pub from_version: Option<String>,
    pub to_version: Option<String>,
    #[serde(default)]
    pub restart_required: bool,
    #[serde(default)]
    pub restart_pending: bool,
    pub phase: Phase,
    pub status: Status,
    pub cancel_requested: bool,
    pub error: Option<String>,
    finished_at: Option<i64>,
    updated_at: Option<i64>,
    worker: ProcessFingerprint,
}

pub fn managed_method(home: &Path, client: &str) -> Option<String> {
    let file = File::open(home.join("tools").join(client).join("install.json")).ok()?;
    serde_json::from_reader::<_, ManagedInstall>(file)
        .ok()
        .filter(|m| m.client == client)
        .map(|m| m.method_id)
}

fn directory(home: &Path) -> PathBuf {
    home.join("state/client-operations")
}

fn lock(dir: &Path, name: &str) -> io::Result<File> {
    private_fs::open(
        &dir.join(name),
        OpenOptions::new().create(true).truncate(false).write(true),
    )
}

// Serialize cancellation, phase transitions and crash recovery across processes.
fn state_lock(dir: &Path) -> io::Result<File> {
    let file = lock(dir, "state.lock")?;
    file.lock()?;
    Ok(file)
}

fn save(dir: &Path, state: &mut OperationState) -> io::Result<()> {
    let now = utc_now().unix_timestamp();
    state.updated_at = Some(now);
    if state.status != Status::Running {
        state.finished_at = Some(now);
    }
    let mut file = NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut file, state)?;
    file.as_file().sync_all()?;
    file.persist(dir.join(format!("{}.json", state.id)))?;
    Ok(())
}

fn read_state(dir: &Path, path: &Path) -> io::Result<OperationState> {
    let mut state: OperationState = serde_json::from_reader(File::open(path)?)?;
    if state.status != Status::Running {
        return Ok(state);
    }
    let lease = lock(dir, "lock")?;
    let abandoned = match lease.try_lock() {
        Ok(()) => true,
        Err(TryLockError::WouldBlock) => {
            fs::read_link(dir.join("latest.json"))? != Path::new(&format!("{}.json", state.id))
        }
        Err(TryLockError::Error(error)) => return Err(error),
    };
    if abandoned || state.worker.observe() == ProcessObservation::Exited {
        state.status = Status::Failed;
        state.error = Some("Client operation worker exited before reporting a result".into());
        save(dir, &mut state)?;
    }
    Ok(state)
}

pub fn latest(home: &Path) -> io::Result<Option<OperationState>> {
    let dir = directory(home);
    if !dir.try_exists()? {
        return Ok(None);
    }
    let _guard = state_lock(&dir)?;
    let path = dir.join("latest.json");
    let state = match read_state(&dir, &path) {
        Ok(state) => state,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if state.status != Status::Running {
        let finished_at = match state.finished_at.or(state.updated_at) {
            Some(timestamp) => timestamp,
            // Older operation records only have the state file's modification time.
            None => OffsetDateTime::from(fs::metadata(&path)?.modified()?).unix_timestamp(),
        };
        if finished_at < utc_now().unix_timestamp() - LATEST_TTL_SECONDS {
            fs::remove_file(path)?;
            return Ok(None);
        }
    }
    Ok(Some(state))
}

pub fn state(home: &Path, id: Uuid) -> io::Result<OperationState> {
    let dir = directory(home);
    let _guard = state_lock(&dir)?;
    read_state(&dir, &dir.join(format!("{id}.json")))
}

pub fn cancel(home: &Path, id: Uuid) -> io::Result<()> {
    let dir = directory(home);
    let _guard = state_lock(&dir)?;
    let mut state = read_state(&dir, &dir.join(format!("{id}.json")))?;
    if state.status != Status::Running {
        return Err(io::Error::other("Client operation has finished"));
    }
    if state.action == Action::Upgrade && state.to_version.is_some() {
        return Err(io::Error::other("Upgrade is already active"));
    }
    state.cancel_requested = true;
    save(&dir, &mut state)
}

pub fn read_log(home: &Path, id: Uuid, offset: u64) -> io::Result<Vec<u8>> {
    let mut file = File::open(directory(home).join(format!("{id}.log")))?;
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(64 * 1024).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub fn log_size(home: &Path, id: Uuid) -> io::Result<u64> {
    Ok(fs::metadata(directory(home).join(format!("{id}.log")))?.len())
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestartService {
    #[default]
    IfIdle,
    Always,
    Never,
}
impl RestartService {
    pub fn cli_value(self) -> &'static str {
        match self {
            Self::IfIdle => "if-idle",
            Self::Always => "always",
            Self::Never => "never",
        }
    }
}

pub enum LaunchOptions {
    Setup,
    Install {
        auto_setup: bool,
        auto_enable: bool,
    },
    Upgrade {
        auto_setup: bool,
        restart_service: RestartService,
    },
}

/// Starts the existing foreground CLI orchestration as a process that can outlive pontiad.
pub fn start(
    home: &Path,
    cli: &Path,
    selector: &str,
    method_id: Option<&str>,
    options: LaunchOptions,
) -> io::Result<OperationState> {
    let dir = directory(home);
    private_fs::directory(&dir)?;
    let launch = lock(&dir, "launch.lock")?;
    launch.lock()?;
    if latest(home)?.is_some_and(|operation| operation.status == Status::Running) {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "Another client operation is running",
        ));
    }
    let id = Uuid::now_v7();
    let mut errors = tempfile::tempfile()?;
    let mut command = crate::detached::detached_command(cli, "Pontia Agent Client operation")?;
    match options {
        LaunchOptions::Setup => {
            command.args(["setup-worker", selector]);
        }
        LaunchOptions::Install {
            auto_setup,
            auto_enable,
        } => {
            command.args(["client", "install", selector, "--yes"]);
            if !auto_setup {
                command.arg("--no-setup");
            }
            if !auto_enable {
                command.arg("--no-enable");
            }
        }
        LaunchOptions::Upgrade {
            auto_setup,
            restart_service,
        } => {
            command.args([
                "client",
                "upgrade",
                selector,
                "--yes",
                "--restart-service",
                restart_service.cli_value(),
            ]);
            if !auto_setup {
                command.arg("--no-setup");
            }
        }
    }
    if let Some(method) = method_id {
        command.args(["--method", method]);
    }
    command
        .env("PONTIA_HOME", home)
        .env(WORKER_OPERATION_ID, id.to_string())
        .env("NO_COLOR", "1")
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(errors.try_clone()?);
    let mut child = command.spawn()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match state(home, id) {
            Ok(operation) => {
                crate::detached::reap_detached_child(child);
                return Ok(operation);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
        if let Some(status) = child.try_wait()? {
            errors.rewind()?;
            let mut message = String::new();
            errors.take(65536).read_to_string(&mut message)?;
            let message = message.trim().to_string();
            return Err(io::Error::other(if message.is_empty() {
                format!("Client operation worker exited with {status}")
            } else {
                message
            }));
        }
        if Instant::now() >= deadline {
            crate::detached::reap_detached_child(child);
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Client operation worker did not report its operation",
            ));
        }
        thread::sleep(Duration::from_millis(10));
    }
}

pub struct InstallOperation {
    home: PathBuf,
    dir: PathBuf,
    state: OperationState,
    log: File,
    deadline: Instant,
}

impl InstallOperation {
    pub fn pontia_home(&self) -> &Path {
        &self.home
    }

    pub fn id(&self) -> Uuid {
        self.state.id
    }

    pub fn log(&mut self, message: &str) -> io::Result<()> {
        writeln!(self.log, "{message}")
    }

    fn requested(&self) -> io::Result<bool> {
        let state: OperationState =
            serde_json::from_reader(File::open(self.dir.join(format!("{}.json", self.id())))?)?;
        Ok(state.cancel_requested)
    }

    pub fn action(&self) -> Action {
        self.state.action
    }

    pub fn set_from_version(&mut self, version: Option<String>) {
        self.state.from_version = version;
    }

    pub fn verified_version(&mut self, version: String) {
        self.state.restart_required = self.state.action == Action::Upgrade
            && self.state.from_version.as_ref() != Some(&version);
        self.state.to_version = Some(version);
    }

    pub fn restart_pending(&mut self, pending: bool) {
        self.state.restart_required = pending;
        self.state.restart_pending = pending;
    }

    pub fn phase(&self) -> Phase {
        self.state.phase
    }

    pub fn checkpoint(&self) -> io::Result<()> {
        if Instant::now() >= self.deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Client operation timed out",
            ));
        }
        if self.requested()? {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Client operation cancelled",
            ));
        }
        Ok(())
    }

    pub fn advance(&mut self, next: Phase) -> io::Result<()> {
        let _guard = state_lock(&self.dir)?;
        self.checkpoint()?;
        let starting = self.state.phase == Phase::Preflight && next == self.action().phase();
        if !starting
            && !matches!(
                (self.state.phase, next),
                (Phase::Installing | Phase::Upgrading, Phase::Verifying)
                    | (Phase::Verifying, Phase::SettingUp)
            )
        {
            return Err(io::Error::other(
                "Invalid client operation phase transition",
            ));
        }
        self.state.phase = next;
        save(&self.dir, &mut self.state)
    }
}

/// Runs on a blocking worker thread or in the foreground CLI process.
pub fn run(
    home: &Path,
    client_type: &str,
    client_key: &str,
    method_id: &str,
    install: impl FnOnce(&mut InstallOperation) -> io::Result<()>,
) -> io::Result<OperationState> {
    run_action(
        home,
        client_type,
        client_key,
        method_id,
        Action::Install,
        install,
    )
}

pub fn run_action(
    home: &Path,
    client_type: &str,
    client_key: &str,
    method_id: &str,
    action: Action,
    install: impl FnOnce(&mut InstallOperation) -> io::Result<()>,
) -> io::Result<OperationState> {
    run_operation(
        home,
        client_type,
        client_key,
        Some(method_id),
        action,
        install,
    )
}

pub fn run_setup(
    home: &Path,
    cli: &Path,
    client_type: &str,
    client_key: &str,
    setup_name: &str,
) -> io::Result<OperationState> {
    run_operation(home, client_type, client_key, None, Action::Setup, |op| {
        op.advance(Phase::SettingUp)?;
        op.run_setup(
            crate::child_command(cli)
                .args(["setup", setup_name])
                .env("PONTIA_HOME", home)
                .current_dir(home),
        )
    })
}

fn run_operation(
    home: &Path,
    client_type: &str,
    client_key: &str,
    method_id: Option<&str>,
    action: Action,
    execute: impl FnOnce(&mut InstallOperation) -> io::Result<()>,
) -> io::Result<OperationState> {
    let dir = directory(home);
    private_fs::directory(&dir)?;
    let exclusive = lock(&dir, "lock")?;
    exclusive.try_lock()?;
    let worker = ProcessFingerprint::capture(std::process::id())
        .ok_or_else(|| io::Error::other("Cannot identify client operation worker"))?;
    let id = match std::env::var(WORKER_OPERATION_ID) {
        Ok(value) => Uuid::parse_str(&value).map_err(io::Error::other)?,
        Err(_) => Uuid::now_v7(),
    };
    if dir.join(format!("{id}.json")).try_exists()? {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Operation ID already used",
        ));
    }
    let mut state = OperationState {
        id,
        client_type: client_type.into(),
        client_key: client_key.into(),
        method_id: method_id.map(str::to_owned),
        action,
        from_version: None,
        to_version: None,
        restart_required: false,
        restart_pending: false,
        phase: Phase::Preflight,
        status: Status::Running,
        cancel_requested: false,
        error: None,
        finished_at: None,
        updated_at: None,
        worker,
    };
    let log = private_fs::append_log(&dir.join(format!("{}.log", state.id)))?;
    {
        let _guard = state_lock(&dir)?;
        save(&dir, &mut state)?;
        let staging = tempfile::tempdir_in(&dir)?;
        let link = staging.path().join("latest");
        symlink(format!("{}.json", state.id), &link)?;
        fs::rename(link, dir.join("latest.json"))?;
        prune_history(&dir, state.id)?;
    }
    let mut operation = InstallOperation {
        home: home.into(),
        dir,
        state,
        log,
        deadline: Instant::now() + Duration::from_secs(600),
    };
    let result = execute(&mut operation);
    let _guard = state_lock(&operation.dir)?;
    operation.state.cancel_requested = operation.requested()?;
    if operation.state.cancel_requested {
        operation.state.status = Status::Cancelled;
    } else if let Err(error) = result {
        operation.state.status = Status::Failed;
        operation.state.error = Some(error.to_string());
    } else if !matches!(operation.state.phase, Phase::Verifying | Phase::SettingUp) {
        operation.state.status = Status::Failed;
        operation.state.error = Some("Install finished before verification".into());
    } else {
        operation.state.status = Status::Succeeded;
        operation.state.phase = Phase::Done;
    }
    save(&operation.dir, &mut operation.state)?;
    Ok(operation.state)
}

fn prune_history(dir: &Path, current: Uuid) -> io::Result<()> {
    let mut history = Vec::new();
    for entry in dir.read_dir()? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "json")
            && let Some(id) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| Uuid::parse_str(s).ok())
            && id != current
        {
            history.push(id);
        }
    }
    history.sort_unstable_by(|a, b| b.cmp(a));
    for id in history.into_iter().skip(9) {
        match fs::remove_file(dir.join(format!("{id}.log"))) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            result => result?,
        }
        fs::remove_file(dir.join(format!("{id}.json")))?;
    }
    Ok(())
}
