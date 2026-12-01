use crate::api;
use pontia_agent_control::{
    ClientServiceContext,
    client_contract::{ClientOperation, ClientService, ClientServicePhase},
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
const DEGRADED_INTERVAL: Duration = Duration::from_secs(60);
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
    pontia_home: Option<PathBuf>,
}

impl ServiceStarter for CommandStarter {
    fn start<'a>(&'a self) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let executable = pontia_runtime::executable::find_matching(
                "opencode",
                pontia_runtime::executable::inherited_search_path(self.pontia_home.as_deref()),
                |_| Ok(true),
            )
            .map_err(Error::Domain)?
            .ok_or_else(|| Error::Unavailable("OpenCode is not installed on PATH".into()))?;
            let output = tokio::time::timeout(
                START_TIMEOUT,
                tokio::process::Command::new(executable)
                    .args(["service", "start"])
                    .output(),
            )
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
pub struct ServiceHealth(Arc<RwLock<HealthState>>);

impl ServiceHealth {
    fn set(&self, state: HealthState) {
        *self.0.write().expect("service health poisoned") = state;
    }

    pub fn unavailable_reason(&self) -> Option<&'static str> {
        match *self.0.read().expect("service health poisoned") {
            HealthState::Unknown => Some("opencode_session_unsupported"),
            HealthState::Healthy => None,
            HealthState::Reconnecting => Some("opencode_service_reconnecting"),
            HealthState::Unavailable => Some("opencode_service_unavailable"),
        }
    }
}

#[derive(Default)]
struct RecoveryState {
    failures: u8,
    degraded: bool,
}

impl RecoveryState {
    fn recovered(&mut self) {
        self.failures = 0;
        self.degraded = false;
    }

    fn failed(&mut self) -> Duration {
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

    fn production(pontia_home: &Path) -> Result<Self> {
        let vars = std::env::vars().collect();
        let user_home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| Error::Domain("User home unavailable".into()))?;
        Ok(Self::new(
            state_home(&vars, &user_home)?,
            Arc::new(CommandStarter {
                pontia_home: Some(pontia_home.to_path_buf()),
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
    health: ServiceHealth,
}

impl OpenCodeBackgroundService {
    pub fn new(health: ServiceHealth) -> Self {
        Self { health }
    }
}

impl Default for OpenCodeBackgroundService {
    fn default() -> Self {
        Self::new(ServiceHealth::default())
    }
}

async fn has_active_binding(state: &ClientServiceContext) -> Result<bool> {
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
            let manager = ServiceManager::production(state.pontia_home())?;
            let health = self.health.clone();
            let mut shutdown = state.shutdown().subscribe();
            Ok(Some(tokio::spawn(async move {
                let mut recovery = RecoveryState::default();
                let mut delay = Duration::ZERO;
                loop {
                    tokio::select! {
                        changed = shutdown.changed() => {
                            if changed.is_err() || *shutdown.borrow() {
                                return Ok(());
                            }
                            continue;
                        }
                        _ = tokio::time::sleep(delay) => {}
                    }
                    let enabled = !state
                        .queries()
                        .enabled_client_versions("opencode")
                        .await?
                        .is_empty();
                    let active = has_active_binding(&state).await?;
                    if enabled || active {
                        let result = if recovery.degraded {
                            manager.discover().await.map(|service| service.is_some())
                        } else {
                            manager.ensure().await.map(|_| true)
                        };
                        match result {
                            Ok(true) => {
                                recovery.recovered();
                                health.set(HealthState::Healthy);
                                delay = HEALTH_INTERVAL;
                            }
                            Ok(false) => {
                                health.set(HealthState::Unavailable);
                                delay = DEGRADED_INTERVAL;
                            }
                            Err(error) => {
                                delay = recovery.failed();
                                health.set(if recovery.degraded {
                                    HealthState::Unavailable
                                } else {
                                    HealthState::Reconnecting
                                });
                                tracing::warn!(%error, "OpenCode service health check failed");
                            }
                        }
                    } else {
                        match manager.discover().await {
                            Ok(Some(_)) => health.set(HealthState::Healthy),
                            Ok(None) => health.set(HealthState::Unknown),
                            Err(error) => {
                                health.set(HealthState::Unknown);
                                tracing::debug!(%error, "OpenCode service discovery failed");
                            }
                        }
                        recovery.recovered();
                        delay = HEALTH_INTERVAL;
                    }
                    if manager.take_replacement_detected() {
                        tracing::info!("OpenCode service instance was replaced");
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
    fn health_exposes_reconnecting_and_degraded_reasons() {
        let health = ServiceHealth::default();
        assert_eq!(
            health.unavailable_reason(),
            Some("opencode_session_unsupported")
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
}
