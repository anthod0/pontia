use crate::api;
use pontia_agent_control::{
    ClientServiceContext,
    client_contract::{ClientOperation, ClientService, ClientServicePhase, client_command},
};
use pontia_core::{Error, Result};
use pontia_runtime::ProcessFingerprint;
use serde::Deserialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::Mutex;

const HEALTH_INTERVAL: Duration = Duration::from_secs(30);
pub(crate) const DEGRADED_INTERVAL: Duration = Duration::from_secs(60);
const START_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ServiceRecord {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    pub url: String,
    pub pid: u32,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Clone)]
pub struct DiscoveredService {
    pub record: ServiceRecord,
    pub info: api::ServerInfo,
    pub process: ProcessFingerprint,
    pub instance_id: String,
    pub client: api::Client,
}

pub fn state_home(vars: &HashMap<String, String>, user_home: &Path) -> Result<PathBuf> {
    let path = vars
        .get("XDG_STATE_HOME")
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| user_home.join(".local/state"));
    if !path.is_absolute() {
        return Err(Error::Domain(format!(
            "XDG_STATE_HOME must be an absolute path: {}",
            path.display()
        )));
    }
    Ok(path)
}

pub fn service_file(state_home: &Path) -> PathBuf {
    state_home.join("opencode/service.json")
}

pub async fn discover(state_home: &Path) -> Result<Option<DiscoveredService>> {
    let contents = match tokio::fs::read_to_string(service_file(state_home)).await {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let record: ServiceRecord = match serde_json::from_str(&contents) {
        Ok(record) => record,
        Err(_) => return Ok(None),
    };
    let client = api::Client::new(&record.url, record.password.clone())?;
    let info = match client.info().await {
        Ok(info) => info,
        Err(_) => return Ok(None),
    };
    if info.pid != record.pid
        || record
            .version
            .as_deref()
            .is_some_and(|version| !info.version.is_empty() && version != info.version)
    {
        return Ok(None);
    }
    let Some(process) = ProcessFingerprint::capture(record.pid) else {
        return Ok(None);
    };
    let instance_id = format!(
        "opencode_{}_{}_{}",
        process.boot_time_seconds, process.pid, process.start_time_seconds
    );
    Ok(Some(DiscoveredService {
        record,
        info,
        process,
        instance_id,
        client,
    }))
}

pub trait ServiceStarter: Send + Sync {
    fn start<'a>(&'a self) -> ClientOperation<'a, ()>;
}

struct CommandStarter {
    user_home: PathBuf,
    pontia_home: Option<PathBuf>,
    vars: HashMap<String, String>,
}

impl ServiceStarter for CommandStarter {
    fn start<'a>(&'a self) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let executable = crate::setup::locate_executable(
                pontia_runtime::executable::effective_search_path(
                    self.vars.get("PATH").map(std::ffi::OsStr::new),
                    Some(&self.user_home),
                    self.pontia_home.as_deref(),
                ),
                Some(&self.user_home),
            )
            .map_err(Error::Domain)?
            .ok_or_else(|| Error::Unavailable("OpenCode executable was not found".into()))?;
            let mut command = client_command(executable, &self.vars);
            command.args(["service", "start"]);
            let output = tokio::time::timeout(START_TIMEOUT, command.output())
                .await
                .map_err(|_| Error::Unavailable("OpenCode service start timed out".into()))??;
            if !output.status.success() {
                let detail = String::from_utf8_lossy(if output.stderr.is_empty() {
                    &output.stdout
                } else {
                    &output.stderr
                });
                return Err(Error::Unavailable(format!(
                    "OpenCode service start failed: {}",
                    detail.trim()
                )));
            }
            Ok(())
        })
    }
}

#[derive(Clone)]
pub struct ServiceManager {
    state_home: PathBuf,
    starter: Arc<dyn ServiceStarter>,
    start_lock: Arc<Mutex<()>>,
    current: Arc<RwLock<Option<ServiceIdentity>>>,
    replacement_detected: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum HealthState {
    #[default]
    Unknown,
    Healthy,
    Reconnecting,
    Unavailable,
}

#[derive(Clone, Default)]
pub struct ServiceHealth {
    state: Arc<RwLock<HealthState>>,
    events: Arc<std::sync::OnceLock<pontia_agent_control::AgentEventBroker>>,
}

impl ServiceHealth {
    fn set(&self, state: HealthState) {
        let previous = std::mem::replace(
            &mut *self.state.write().expect("service health poisoned"),
            state,
        );
        if previous != state
            && let Some(events) = self.events.get()
        {
            events.client_health_changed("opencode");
        }
    }

    pub fn unavailable_reason(&self) -> Option<&'static str> {
        match *self.state.read().expect("service health poisoned") {
            HealthState::Unknown => Some("opencode_service_reconnecting"),
            HealthState::Healthy => None,
            HealthState::Reconnecting => Some("opencode_service_reconnecting"),
            HealthState::Unavailable => Some("opencode_service_unavailable"),
        }
    }

    pub fn available(&self) -> bool {
        *self.state.read().expect("service health poisoned") == HealthState::Healthy
    }

    pub(crate) async fn wait_available(&self) -> Result<()> {
        tokio::time::timeout(START_TIMEOUT, async {
            while !self.available() {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .map_err(|_| Error::Unavailable("OpenCode event service start timed out".into()))
    }

    pub(crate) fn set_healthy(&self) {
        self.set(HealthState::Healthy);
    }

    pub(crate) fn set_reconnecting(&self) {
        self.set(HealthState::Reconnecting);
    }

    pub(crate) fn set_unavailable(&self) {
        self.set(HealthState::Unavailable);
    }
}

#[derive(Default)]
pub(crate) struct RecoveryState {
    failures: u8,
    pub(crate) degraded: bool,
}

impl RecoveryState {
    pub(crate) fn recovered(&mut self) {
        self.failures = 0;
        self.degraded = false;
    }

    pub(crate) fn failed(&mut self) -> Duration {
        self.failures += 1;
        if self.failures >= 5 {
            self.degraded = true;
            return DEGRADED_INTERVAL;
        }
        Duration::from_secs(1 << (self.failures - 1))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ServiceIdentity {
    id: Option<String>,
    pid: u32,
    instance_id: String,
}

impl ServiceManager {
    pub fn new(state_home: PathBuf, starter: Arc<dyn ServiceStarter>) -> Self {
        Self {
            state_home,
            starter,
            start_lock: Arc::new(Mutex::new(())),
            current: Arc::new(RwLock::new(None)),
            replacement_detected: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(crate) fn production(
        pontia_home: Option<&Path>,
        vars: HashMap<String, String>,
    ) -> Result<Self> {
        let user_home = vars
            .get("HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| Error::Domain("User home unavailable".into()))?;
        Ok(Self::new(
            state_home(&vars, &user_home)?,
            Arc::new(CommandStarter {
                user_home,
                pontia_home: pontia_home.map(Path::to_path_buf),
                vars,
            }),
        ))
    }

    pub async fn discover(&self) -> Result<Option<DiscoveredService>> {
        let discovered = discover(&self.state_home).await?;
        if let Some(service) = &discovered {
            let identity = ServiceIdentity {
                id: service.record.id.clone(),
                pid: service.record.pid,
                instance_id: service.instance_id.clone(),
            };
            let mut current = self.current.write().expect("service state poisoned");
            if current
                .as_ref()
                .is_some_and(|previous| previous != &identity)
            {
                self.replacement_detected.store(true, Ordering::Release);
            }
            *current = Some(identity);
        }
        Ok(discovered)
    }

    pub(crate) async fn running(&self) -> Result<DiscoveredService> {
        self.discover()
            .await?
            .ok_or_else(|| Error::Unavailable("OpenCode service is not running or ready".into()))
    }

    pub async fn ensure(&self) -> Result<DiscoveredService> {
        if let Some(service) = self.discover().await? {
            return Ok(service);
        }
        let _guard = self.start_lock.lock().await;
        if let Some(service) = self.discover().await? {
            return Ok(service);
        }
        self.starter.start().await?;
        self.discover().await?.ok_or_else(|| {
            Error::Unavailable("OpenCode service did not become healthy after startup".into())
        })
    }

    pub fn instance_id(&self) -> Option<String> {
        self.current
            .read()
            .expect("service state poisoned")
            .as_ref()
            .map(|identity| identity.instance_id.clone())
    }

    pub fn take_replacement_detected(&self) -> bool {
        self.replacement_detected.swap(false, Ordering::AcqRel)
    }
}

pub struct OpenCodeBackgroundService {
    shared: Arc<crate::shared::Shared>,
}

impl OpenCodeBackgroundService {
    pub fn new(shared: Arc<crate::shared::Shared>) -> Self {
        Self { shared }
    }
}

impl Default for OpenCodeBackgroundService {
    fn default() -> Self {
        let health = ServiceHealth::default();
        Self::new(Arc::new(crate::shared::Shared::production(health)))
    }
}

pub(crate) async fn is_needed(state: &ClientServiceContext) -> Result<bool> {
    if !state
        .queries()
        .enabled_client_versions("opencode")
        .await?
        .is_empty()
    {
        return Ok(true);
    }
    let sessions = state
        .queries()
        .list_active_shutdown_sessions("opencode")
        .await?;
    let bindings = state.store().bindings();
    for session in sessions {
        if bindings
            .binding_for_session(&session.session_id)
            .await?
            .is_some()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

impl ClientService for OpenCodeBackgroundService {
    fn inspect_shutdown<'a>(
        &'a self,
        _root: &'a Path,
        _events: Option<&'a pontia_agent_control::EventIngestService>,
    ) -> ClientOperation<'a, Option<pontia_agent_control::client_contract::PreparedServiceShutdown>>
    {
        Box::pin(async { Ok(None) })
    }

    fn phase(&self) -> ClientServicePhase {
        ClientServicePhase::Observation
    }

    fn start<'a>(
        &'a self,
        state: ClientServiceContext,
    ) -> ClientOperation<'a, Option<tokio::task::JoinHandle<Result<()>>>> {
        Box::pin(async move {
            let shared = self.shared.clone();
            shared.health.events.get_or_init(|| state.agent_events());
            shared.set_interaction_service(state.interactions());
            shared.manager_at(Some(state.pontia_home()))?;
            let mut shutdown = state.shutdown().subscribe();
            let mut control_changes = state.control_changes().subscribe();
            Ok(Some(tokio::spawn(async move {
                loop {
                    if *shutdown.borrow() {
                        return Ok(());
                    }
                    if is_needed(&state).await? {
                        crate::events::Bus::new(state.clone(), shared.clone())
                            .run(shutdown.clone())
                            .await?;
                        continue;
                    }
                    tokio::select! {
                        changed = shutdown.changed() => {
                            if changed.is_err() || *shutdown.borrow() {
                                return Ok(());
                            }
                        }
                        _ = shared.observer_wakeup.notified() => {}
                        _ = tokio::time::sleep(HEALTH_INTERVAL) => {}
                        change = control_changes.recv() => {
                            match change {
                                Ok(pontia_agent_control::ControlChange::AgentClientConfigurationChanged { client_type }) if client_type == "opencode" => {}
                                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                                Err(tokio::sync::broadcast::error::RecvError::Closed) => return Ok(()),
                            }
                        }
                    }
                }
            })))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_backs_off_then_degrades_until_a_service_recovers() {
        let mut recovery = RecoveryState::default();
        assert_eq!(recovery.failed(), Duration::from_secs(1));
        assert_eq!(recovery.failed(), Duration::from_secs(2));
        assert_eq!(recovery.failed(), Duration::from_secs(4));
        assert_eq!(recovery.failed(), Duration::from_secs(8));
        assert_eq!(recovery.failed(), DEGRADED_INTERVAL);
        assert!(recovery.degraded);

        recovery.recovered();

        assert!(!recovery.degraded);
        assert_eq!(recovery.failed(), Duration::from_secs(1));
    }

    #[test]
    fn health_only_broadcasts_transitions() {
        let health = ServiceHealth::default();
        let mut changes = health
            .events
            .get_or_init(Default::default)
            .subscribe_state();
        health.set_healthy();
        health.set_healthy();
        health.set_unavailable();
        for _ in 0..2 {
            assert_eq!(
                changes.try_recv().unwrap(),
                pontia_agent_control::StateChange::ClientHealthChange {
                    client_type: "opencode".into()
                }
            );
        }
        assert!(changes.is_empty());
    }

    #[test]
    fn health_exposes_reconnecting_and_degraded_reasons() {
        let health = ServiceHealth::default();
        assert_eq!(
            health.unavailable_reason(),
            Some("opencode_service_reconnecting")
        );
        health.set(HealthState::Reconnecting);
        assert_eq!(
            health.unavailable_reason(),
            Some("opencode_service_reconnecting")
        );
        health.set(HealthState::Unavailable);
        assert_eq!(
            health.unavailable_reason(),
            Some("opencode_service_unavailable")
        );
        health.set(HealthState::Healthy);
        assert_eq!(health.unavailable_reason(), None);
    }

    #[tokio::test]
    async fn health_waits_until_event_observation_is_ready() {
        let health = ServiceHealth::default();
        let update = health.clone();
        tokio::spawn(async move {
            tokio::task::yield_now().await;
            update.set_healthy();
        });

        health.wait_available().await.unwrap();
        assert!(health.available());
    }
}
