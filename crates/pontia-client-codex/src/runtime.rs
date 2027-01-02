pub(crate) mod daemon;
pub mod protocol;

use pontia_agent_control::client_contract::DetectionContext;
use pontia_core::{Error, Result};
use protocol::Connection;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::Mutex;

static CONNECTION_GATE: Mutex<()> = Mutex::const_new(());
type Registry = HashMap<PathBuf, Arc<CodexRuntime>>;

fn registry() -> &'static Mutex<Registry> {
    static RUNTIMES: OnceLock<Mutex<Registry>> = OnceLock::new();
    RUNTIMES.get_or_init(Default::default)
}

pub(crate) struct CurrentConnectionGuard {
    _registry: tokio::sync::MutexGuard<'static, Registry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubscriptionState {
    Reconciling,
    AwaitingFirstInput,
    Available,
    ExitPending,
}

pub struct CodexRuntime {
    pub root: PathBuf,
    pub socket_path: PathBuf,
    connection: Arc<Connection>,
    operations: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    subscriptions: Mutex<HashMap<String, (SubscriptionState, u64)>>,
    subscription_sequence: AtomicU64,
    pub(crate) events: OnceLock<pontia_agent_control::AgentEventBroker>,
    pub(crate) instructions_service: OnceLock<crate::instructions::CodexInstructions>,
}

async fn connect_daemon(
    endpoint: &daemon::Endpoint,
    unloaded: Arc<Mutex<HashMap<String, u64>>>,
    context: &DetectionContext<'_>,
) -> Result<Arc<Connection>> {
    let (stream, starting) = daemon::connect_background(endpoint, context).await?;
    let socket = protocol::websocket(stream).await?;
    let connection = Connection::initialize(socket, unloaded).await?;
    if connection.codex_home.canonicalize().ok().as_ref() != Some(&endpoint.home) {
        connection.close().await;
        return Err(protocol::protocol_error(
            "daemon Codex home does not match the selected environment",
        ));
    }
    if let Some(starting) = starting {
        starting.ready(&endpoint.socket, &connection.identity)?;
    }
    Ok(connection)
}

impl CodexRuntime {
    pub(crate) async fn control_root(
        store: &pontia_agent_control::ClientControlStore,
        session: &str,
    ) -> Result<Option<PathBuf>> {
        Ok(store
            .queries()
            .session_metadata(session)
            .await?
            .and_then(|metadata| metadata["codex_control_root"].as_str().map(PathBuf::from)))
    }

    pub(crate) async fn for_session(
        store: &pontia_agent_control::ClientControlStore,
        session: &str,
    ) -> Result<Option<Arc<Self>>> {
        let root = Self::control_root(store, session).await?;
        let Some(root) = root else { return Ok(None) };
        Ok(Self::existing(&root).await)
    }

    pub(crate) async fn existing(root: &Path) -> Option<Arc<Self>> {
        registry().lock().await.get(root).cloned()
    }

    #[cfg(test)]
    pub(crate) async fn install_for_test(root: &Path, socket: PathBuf) -> Result<Arc<Self>> {
        let root = root.canonicalize()?;
        let _guard = CONNECTION_GATE.lock().await;
        Self::connect(
            root.clone(),
            daemon::Endpoint {
                socket,
                home: root.clone(),
            },
            &DetectionContext {
                pontia_home: &root,
                vars: &HashMap::new(),
            },
        )
        .await
    }

    pub async fn ensure(root: &Path) -> Result<Arc<Self>> {
        Self::ensure_in(&DetectionContext {
            pontia_home: root,
            vars: &std::env::vars().collect(),
        })
        .await
    }

    pub(crate) async fn ensure_in(context: &DetectionContext<'_>) -> Result<Arc<Self>> {
        let root = context.pontia_home.canonicalize()?;
        let _guard = CONNECTION_GATE.lock().await;
        let endpoint = if let Some(runtime) = Self::existing(&root).await {
            if runtime.connection.is_connected() {
                return Ok(runtime);
            }
            daemon::Endpoint {
                socket: runtime.socket_path.clone(),
                home: runtime.connection.codex_home.clone(),
            }
        } else {
            daemon::Endpoint {
                socket: daemon::socket_path(&root),
                home: daemon::codex_home(context.vars)?,
            }
        };
        Self::connect(root, endpoint, context).await
    }

    async fn connect(
        root: PathBuf,
        endpoint: daemon::Endpoint,
        context: &DetectionContext<'_>,
    ) -> Result<Arc<Self>> {
        let previous = Self::existing(&root).await;
        let unloaded = previous
            .as_ref()
            .map(|runtime| runtime.connection.unloaded_threads.clone())
            .unwrap_or_default();
        let operations = previous
            .as_ref()
            .map(|runtime| runtime.operations.clone())
            .unwrap_or_default();
        let _launch = pontia_runtime::launch_lock::launch(&root)?;
        let connection = connect_daemon(&endpoint, unloaded, context).await?;
        let runtime = Arc::new(Self {
            root: root.clone(),
            socket_path: endpoint.socket,
            operations,
            connection,
            subscriptions: Mutex::new(HashMap::new()),
            subscription_sequence: AtomicU64::new(1),
            events: OnceLock::new(),
            instructions_service: OnceLock::new(),
        });
        if let Some(old) = registry().lock().await.insert(root, runtime.clone()) {
            old.connection.close().await;
        }
        Ok(runtime)
    }

    pub(crate) async fn current_guard(&self) -> Result<CurrentConnectionGuard> {
        let registry = registry().lock().await;
        if !registry
            .get(&self.root)
            .is_some_and(|runtime| std::ptr::eq(runtime.as_ref(), self))
            || !self.connection.is_connected()
        {
            return Err(Error::ControlUnknown(
                "Codex app-server connection was replaced".into(),
            ));
        }
        Ok(CurrentConnectionGuard {
            _registry: registry,
        })
    }

    pub fn codex_home(&self) -> &Path {
        &self.connection.codex_home
    }

    pub async fn connection(&self) -> Result<Arc<Connection>> {
        if !self.connection.is_connected() {
            return Err(protocol::protocol_error(
                "daemon disconnected; awaiting reconciliation",
            ));
        }
        Ok(self.connection.clone())
    }

    pub async fn lock_session(&self, session: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let operation = self
            .operations
            .lock()
            .await
            .entry(session.to_string())
            .or_default()
            .clone();
        operation.lock_owned().await
    }

    pub(crate) async fn set_subscription(&self, session: &str, state: SubscriptionState) {
        if self.record_subscription(session, state).await {
            self.control_changed(session);
        }
    }

    // Callers holding the unload lock must publish only after releasing it.
    pub(crate) async fn record_subscription(
        &self,
        session: &str,
        state: SubscriptionState,
    ) -> bool {
        let previous = self.subscriptions.lock().await.insert(
            session.into(),
            (
                state,
                self.subscription_sequence.fetch_add(1, Ordering::Relaxed),
            ),
        );
        previous.map(|(status, _)| status) != Some(state)
    }

    pub(crate) fn control_changed(&self, session: &str) {
        if let Some(events) = self.events.get() {
            events.session_state_changed(session, pontia_agent_control::SessionStateScope::Control);
        }
    }

    pub(crate) async fn clear_subscription(&self, session: &str) {
        let removed = self.subscriptions.lock().await.remove(session);
        if removed.is_some() {
            self.control_changed(session);
        }
    }

    pub(crate) fn process_exit(&self) -> Option<pontia_runtime::ProcessExit> {
        pontia_runtime::process_exit(&self.connection.identity.process)
    }

    pub(crate) async fn subscribed_sessions(&self) -> Vec<String> {
        self.subscriptions.lock().await.keys().cloned().collect()
    }

    pub(crate) async fn clear_subscriptions(&self) {
        let previous = std::mem::take(&mut *self.subscriptions.lock().await);
        for session in previous.keys() {
            self.control_changed(session);
        }
    }

    pub(crate) async fn subscription(&self, session: &str) -> Option<SubscriptionState> {
        self.subscriptions
            .lock()
            .await
            .get(session)
            .map(|(state, _)| *state)
    }

    pub(crate) async fn subscription_revision(&self, session: &str) -> Option<u64> {
        self.subscriptions
            .lock()
            .await
            .get(session)
            .map(|(_, revision)| *revision)
    }

    pub async fn shutdown(root: &Path) {
        let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let _guard = CONNECTION_GATE.lock().await;
        if let Some(runtime) = registry().lock().await.remove(&root) {
            runtime.connection.close().await;
        }
    }
}

/// The owner can outlive its socket. A different listener may have since bound
/// the same path and must be reported independently.
pub struct BackgroundServer {
    pub owned: Vec<pontia_runtime::ProcessFingerprint>,
    pub unverified_listener: Option<(PathBuf, Option<u32>)>,
}

pub async fn background_server(root: &Path) -> Result<BackgroundServer> {
    use pontia_runtime::ProcessObservation;
    use std::io::ErrorKind;
    let socket = daemon::socket_path(root);
    let owned = daemon::live_owners(&socket)?;
    let listener = match daemon::connect_socket(&socket).await {
        Ok(stream) => {
            let pid = stream
                .peer_cred()
                .ok()
                .and_then(|peer| peer.pid())
                .and_then(|pid| u32::try_from(pid).ok());
            if owned
                .iter()
                .any(|p| Some(p.pid) == pid && p.observe() == ProcessObservation::Alive)
            {
                None
            } else {
                Some((socket, pid))
            }
        }
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => None,
        Err(e) => return Err(e.into()),
    };
    Ok(BackgroundServer {
        owned,
        unverified_listener: listener,
    })
}
