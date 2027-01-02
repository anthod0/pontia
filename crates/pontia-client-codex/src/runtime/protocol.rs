use super::daemon::DaemonIdentity;
use futures_util::{SinkExt, StreamExt};
use pontia_core::{Error, Result};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    net::UnixStream,
    sync::{Mutex, broadcast, mpsc, oneshot},
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, protocol::WebSocketConfig},
};

pub(crate) const CONTROL_TIMEOUT: Duration = Duration::from_secs(30);

pub type Socket = WebSocketStream<UnixStream>;
enum RpcResponse {
    Success(Value, u64),
    Rejected(Value),
}

#[derive(Clone, Debug)]
pub struct Notification {
    pub value: Value,
    pub sequence: u64,
}

impl std::ops::Deref for Notification {
    type Target = Value;

    fn deref(&self) -> &Value {
        &self.value
    }
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<RpcResponse>>>>>;
struct ServerRequest {
    notification: Notification,
    file_change_paths: Option<Vec<PathBuf>>,
}

type ServerRequests = Arc<Mutex<HashMap<String, ServerRequest>>>;

pub(crate) fn invalidates_request(
    event: &Value,
    id: &Value,
    thread: &str,
    turn: Option<&str>,
) -> bool {
    if event["params"]["threadId"].as_str() != Some(thread) {
        return false;
    }
    match event["method"].as_str() {
        Some("serverRequest/resolved") => event["params"]["requestId"] == *id,
        Some("turn/completed") => turn.is_none() || event["params"]["turn"]["id"].as_str() == turn,
        Some("thread/status/changed") => event["params"]["status"]["type"] == "notLoaded",
        _ => false,
    }
}

pub async fn open(path: &Path) -> Result<Socket> {
    let stream = super::daemon::connect_socket(path).await.map_err(|error| {
        protocol_error(format!(
            "daemon at {} is unavailable: {error}",
            path.display()
        ))
    })?;
    websocket(stream).await
}

fn websocket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_frame_size(None)
        .max_message_size(None)
}

pub(super) async fn websocket(stream: UnixStream) -> Result<Socket> {
    let (socket, _) = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::client_async_with_config(
            "ws://localhost/",
            stream,
            Some(websocket_config()),
        ),
    )
    .await
    .map_err(|_| protocol_error("daemon connection timed out"))?
    .map_err(protocol_error)?;
    Ok(socket)
}

pub fn protocol_error(error: impl std::fmt::Display) -> Error {
    Error::Unavailable(format!("Codex control connection: {error}"))
}

enum Outgoing {
    Request {
        id: u64,
        method: String,
        params: Value,
        reload: bool,
        activity_revision: Option<u64>,
    },
    Reply {
        id: Value,
        digest: String,
        result: Value,
        written: oneshot::Sender<Result<()>>,
    },
}

pub struct Connection {
    pub(crate) unloaded_threads: Arc<Mutex<HashMap<String, u64>>>,
    thread_activity: Arc<Mutex<HashMap<String, u64>>>,
    outgoing: mpsc::Sender<Outgoing>,
    pub(crate) interactions:
        Mutex<HashMap<String, crate::service::interactions::NativeInteraction>>,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    pub identity: DaemonIdentity,
    pub server_version: Option<String>,
    pub codex_home: PathBuf,
    pending: Pending,
    server_requests: ServerRequests,
    // Preserve request/resolution ordering even when observer broadcasts lag.
    pub(crate) interaction_events: Arc<Mutex<std::collections::VecDeque<(Value, bool)>>>,
    next_id: AtomicU64,
    pub events: broadcast::Sender<Notification>,
}

impl Connection {
    pub async fn connect(path: &Path) -> Result<Arc<Self>> {
        Self::initialize(open(path).await?, Arc::default()).await
    }

    pub(super) async fn initialize(
        mut socket: Socket,
        unloaded_threads: Arc<Mutex<HashMap<String, u64>>>,
    ) -> Result<Arc<Self>> {
        let identity = DaemonIdentity::capture(socket.get_ref())?;
        // Validate the peer's response before exposing a usable control connection.
        socket
            .send(Message::Text(
                json!({"id":0,"method":"initialize","params":{
                    "clientInfo":{"name":"pontia","version":pontia_version::version()},
                    "capabilities":{"experimentalApi":true}
                }})
                .to_string()
                .into(),
            ))
            .await
            .map_err(protocol_error)?;
        let metadata = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match socket.next().await {
                    Some(Ok(Message::Text(text))) => {
                        let value: Value = serde_json::from_str(&text).map_err(protocol_error)?;
                        if value["id"] == 0 && value.get("method").is_none() {
                            if let Some(error) = value.get("error") {
                                return Err(protocol_error(error));
                            }
                            return Ok(value["result"].clone());
                        }
                    }
                    Some(Ok(Message::Ping(data))) => socket
                        .send(Message::Pong(data))
                        .await
                        .map_err(protocol_error)?,
                    Some(Ok(Message::Close(_))) | None => {
                        return Err(protocol_error("daemon disconnected during initialization"));
                    }
                    Some(Err(error)) => {
                        tracing::warn!(%error, "Codex control WebSocket error during initialization");
                        return Err(protocol_error(format!(
                            "daemon disconnected during initialization: {error}"
                        )));
                    }
                    _ => {}
                }
            }
        })
        .await
        .map_err(|_| protocol_error("daemon initialization timed out"))??;
        let version = metadata["userAgent"]
            .as_str()
            .and_then(|agent| agent.split_once('/'))
            .and_then(|(_, rest)| rest.split_whitespace().next());
        let codex_home = metadata["codexHome"]
            .as_str()
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| protocol_error("daemon did not identify its Codex home"))?;
        if metadata["platformOs"] != std::env::consts::OS || metadata["platformFamily"] != "unix" {
            return Err(protocol_error(format!(
                "daemon must run locally on {}",
                std::env::consts::OS
            )));
        }
        if DaemonIdentity::capture(socket.get_ref())? != identity {
            return Err(protocol_error("daemon changed during initialization"));
        }
        socket
            .send(Message::Text(
                json!({"method":"initialized"}).to_string().into(),
            ))
            .await
            .map_err(protocol_error)?;
        let (outgoing, mut incoming) = mpsc::channel(128);
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let (events, _) = broadcast::channel(4096);
        let server_requests: ServerRequests = Arc::new(Mutex::new(HashMap::new()));
        let interaction_events = Arc::new(Mutex::new(std::collections::VecDeque::new()));
        let thread_activity = Arc::new(Mutex::new(HashMap::<String, u64>::new()));
        let connection = Arc::new(Self {
            unloaded_threads: unloaded_threads.clone(),
            thread_activity: thread_activity.clone(),
            outgoing,
            interactions: Mutex::new(HashMap::new()),
            task: Mutex::new(None),
            identity,
            server_version: version.map(str::to_owned),
            codex_home,
            pending: pending.clone(),
            server_requests: server_requests.clone(),
            interaction_events: interaction_events.clone(),
            next_id: AtomicU64::new(1),
            events: events.clone(),
        });
        let task = tokio::spawn(async move {
            let mut notification_sequence = 0u64;
            let mut file_changes = crate::service::interactions::FileChanges::default();
            let mut thread_statuses = HashMap::<String, String>::new();
            loop {
                tokio::select! {
                    message = incoming.recv() => {
                        let Some(message) = message else { break };
                        match message {
                            Outgoing::Request { id, method, params, reload, activity_revision } => {
                                if let Some(expected) = activity_revision {
                                    let thread = params["threadId"].as_str().unwrap_or("");
                                    if thread_activity.lock().await.get(thread).copied().unwrap_or(0) != expected {
                                        if let Some(reply) = pending.lock().await.remove(&id) {
                                            let _ = reply.send(Err(Error::ControlUnknown("Codex thread activity changed after stop confirmation; archive was not sent".into())));
                                        }
                                        continue;
                                    }
                                }
                                // Check at the socket boundary: an unload may have arrived while
                                // a recovery RPC was queued behind other outgoing requests.
                                if method == "thread/resume" {
                                    let thread = params["threadId"].as_str().unwrap_or("");
                                    let mut unloaded = unloaded_threads.lock().await;
                                    if reload {
                                        unloaded.remove(thread);
                                    } else if unloaded.contains_key(thread) {
                                        if let Some(reply) = pending.lock().await.remove(&id) {
                                            let _ = reply.send(Err(Error::Unavailable("Codex thread was unloaded".into())));
                                        }
                                        continue;
                                    }
                                }
                                let message = Message::Text(json!({"id":id,"method":method,"params":params}).to_string().into());
                                if let Err(error) = socket.send(message).await {
                                    tracing::warn!(%error, %method, "Codex control WebSocket send failed");
                                    break;
                                }
                            }
                            Outgoing::Reply { id, digest, result, written } => {
                                let mut requests = server_requests.lock().await;
                                let key = id.to_string();
                                let Some(current) = requests.remove(&key) else {
                                    let _ = written.send(Err(protocol_error("server request is no longer pending")));
                                    continue;
                                };
                                drop(requests);
                                let conflict = crate::service::interactions::approval_digest(&current.notification) != digest;
                                let reply = if conflict {
                                    match crate::service::interactions::denial(&current.notification) {
                                        Ok(denial) => denial,
                                        Err(error) => {
                                            let _ = written.send(Err(error));
                                            continue;
                                        }
                                    }
                                } else {
                                    result
                                };
                                let result = socket.send(Message::Text(json!({"id":id,"result":reply}).to_string().into())).await.map_err(|error| {
                                    tracing::warn!(%error, "Codex control WebSocket reply send failed");
                                    protocol_error(error)
                                });
                                let failed = result.is_err();
                                let result = result.and_then(|()| {
                                    if conflict {
                                        Err(Error::StateConflict("Codex permission changed before delivery".into()))
                                    } else {
                                        Ok(())
                                    }
                                });
                                let _ = written.send(result);
                                if failed { break; }
                            }
                        }
                    }
                    frame = socket.next() => {
                        match frame {
                            Some(Ok(Message::Text(text))) => {
                                let value = match serde_json::from_str::<Value>(&text) {
                                    Ok(value) => value,
                                    Err(error) => {
                                        tracing::warn!(%error, "Codex control WebSocket received invalid JSON");
                                        break;
                                    }
                                };
                                if value.get("method").is_some() {
                                    notification_sequence += 1;
                                    let activity_thread = match value["method"].as_str() {
                                        Some("turn/started") => value["params"]["threadId"].as_str(),
                                        Some("thread/started") => value["params"]["thread"]["id"].as_str(),
                                        Some("thread/status/changed") => {
                                            let thread = value["params"]["threadId"].as_str();
                                            let status = value["params"]["status"]["type"].as_str();
                                            if let (Some(thread), Some(status)) = (thread, status) {
                                                let previous = thread_statuses.insert(thread.into(), status.into());
                                                // The interrupted Turn's ordinary active -> idle
                                                // transition does not start another execution.
                                                if matches!(status, "active" | "systemError")
                                                    || (status == "idle" && previous.as_deref() == Some("notLoaded")) {
                                                    Some(thread)
                                                } else { None }
                                            } else { None }
                                        },
                                        _ => None,
                                    };
                                    if let Some(thread) = activity_thread {
                                        thread_activity.lock().await.insert(thread.into(), notification_sequence);
                                    }
                                    if value["method"] == "thread/status/changed"
                                        && value["params"]["status"]["type"] == "notLoaded"
                                        && let Some(thread) = value["params"]["threadId"].as_str()
                                    {
                                        unloaded_threads.lock().await.insert(thread.into(), notification_sequence);
                                    }
                                    let file_change_paths = file_changes.observe(&value);
                                    if let Some(id) = value.get("id").filter(|id| id.is_string() || id.is_number()) {
                                        let request = ServerRequest {
                                            notification: Notification { value: value.clone(), sequence: notification_sequence },
                                            file_change_paths,
                                        };
                                        server_requests.lock().await.insert(id.to_string(), request);
                                    } else {
                                        server_requests.lock().await.retain(|_, request| {
                                            let request = &request.notification;
                                            let params = &request["params"];
                                            let thread = params["threadId"].as_str().or(params["conversationId"].as_str()).unwrap_or("");
                                            !invalidates_request(&value, &request["id"], thread, params["turnId"].as_str())
                                        });
                                    }
                                    if value.get("id").is_some() || value["method"] == "serverRequest/resolved" {
                                        interaction_events.lock().await.push_back((value.clone(), false));
                                    }
                                    // Requests and notifications are observed without waiting for user input.
                                    let _ = events.send(Notification { value, sequence: notification_sequence });
                                } else if let Some(id) = value["id"].as_u64()
                                    && let Some(reply) = pending.lock().await.remove(&id) {
                                    let response = if let Some(error) = value.get("error") {
                                        RpcResponse::Rejected(error.clone())
                                    } else { RpcResponse::Success(value["result"].clone(), notification_sequence) };
                                    let _ = reply.send(Ok(response));
                                }
                            }
                            Some(Ok(Message::Ping(bytes))) => {
                                if let Err(error) = socket.send(Message::Pong(bytes)).await {
                                    tracing::warn!(%error, "Codex control WebSocket pong failed");
                                    break;
                                }
                            }
                            Some(Ok(Message::Close(_))) | None => break,
                            Some(Err(error)) => {
                                tracing::warn!(%error, "Codex control WebSocket read error");
                                break;
                            }
                            _ => {}
                        }
                    }
                }
            }
            incoming.close();
            server_requests.lock().await.clear();
            for (_, reply) in pending.lock().await.drain() {
                let _ = reply.send(Err(Error::ControlUnknown("Codex disconnected".into())));
            }
            let _ = events.send(Notification {
                value: json!({"method":"pontia/disconnected"}),
                sequence: notification_sequence + 1,
            });
        });
        *connection.task.lock().await = Some(task);
        Ok(connection)
    }

    pub fn is_connected(&self) -> bool {
        !self.outgoing.is_closed()
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.call_observed(method, params)
            .await
            .map(|(value, _)| value)
    }

    /// The boundary is captured by the socket reader, before waking the RPC caller.
    pub(crate) async fn call_observed(&self, method: &str, params: Value) -> Result<(Value, u64)> {
        self.request(method, params, false, None).await
    }

    pub(crate) async fn resume_thread(&self, params: Value, reload: bool) -> Result<(Value, u64)> {
        self.request("thread/resume", params, reload, None).await
    }

    pub(crate) async fn activity_revision(&self, thread: &str) -> u64 {
        self.thread_activity
            .lock()
            .await
            .get(thread)
            .copied()
            .unwrap_or(0)
    }

    pub(crate) async fn confirm_activity(
        &self,
        thread: &str,
        expected: u64,
    ) -> Result<tokio::sync::MutexGuard<'_, HashMap<String, u64>>> {
        let activity = self.thread_activity.lock().await;
        if activity.get(thread).copied().unwrap_or(0) != expected {
            return Err(Error::ControlUnknown(
                "Codex thread activity changed after unload confirmation; exit is incomplete"
                    .into(),
            ));
        }
        Ok(activity)
    }

    pub(crate) async fn archive_thread(&self, thread: &str, activity_revision: u64) -> Result<()> {
        self.request(
            "thread/archive",
            json!({"threadId":thread}),
            false,
            Some(activity_revision),
        )
        .await?;
        Ok(())
    }

    async fn request(
        &self,
        method: &str,
        params: Value,
        reload: bool,
        activity_revision: Option<u64>,
    ) -> Result<(Value, u64)> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().await.insert(id, sender);
        let result = async {
            self.outgoing
                .send(Outgoing::Request {
                    id,
                    method: method.into(),
                    params: params.clone(),
                    reload,
                    activity_revision,
                })
                .await
                .map_err(protocol_error)?;
            tokio::time::timeout(CONTROL_TIMEOUT, receiver)
                .await
                .map_err(|_| Error::ControlUnknown("Codex RPC timed out".into()))?
                .map_err(|error| Error::ControlUnknown(error.to_string()))?
        }
        .await;
        self.pending.lock().await.remove(&id);
        match result? {
            RpcResponse::Success(value, sequence) => Ok((value, sequence)),
            RpcResponse::Rejected(error) => {
                // Codex reports this pre-materialization state without a dedicated error code.
                if error["code"] == -32600
                    && let Some(thread) = params["threadId"].as_str()
                {
                    let rejection = match method {
                        "thread/turns/list" => Some((
                            "codex_thread_not_materialized",
                            format!(
                                "thread {thread} is not materialized yet; thread/turns/list is unavailable before first user message"
                            ),
                        )),
                        "thread/resume" => Some((
                            "codex_thread_not_persisted",
                            format!("no rollout found for thread id {thread}"),
                        )),
                        _ => None,
                    };
                    if let Some((code, message)) = rejection
                        && error["message"].as_str() == Some(&message)
                    {
                        return Err(Error::Conflict { code, message });
                    }
                }
                if params["config"]["mcp_servers"].is_object() {
                    return Err(Error::StateConflict(format!(
                        "Codex rejected {method} with MCP configuration"
                    )));
                }
                Err(Error::StateConflict(format!("Codex RPC: {error}")))
            }
        }
    }

    pub(crate) async fn file_change_paths(&self, id: &Value) -> Option<Vec<PathBuf>> {
        self.server_requests
            .lock()
            .await
            .get(&id.to_string())?
            .file_change_paths
            .clone()
    }

    pub(crate) async fn request_pending(&self, key: &str) -> bool {
        self.server_requests.lock().await.contains_key(key)
    }

    pub(crate) async fn discard_replay(&self, id: &Value, digest: &str) {
        let mut requests = self.server_requests.lock().await;
        let key = id.to_string();
        if requests.get(&key).is_some_and(|request| {
            crate::service::interactions::approval_digest(&request.notification) == digest
        }) {
            requests.remove(&key);
        }
    }

    pub(crate) async fn pending_server_requests(&self) -> Option<Vec<Notification>> {
        let requests = self.server_requests.lock().await;
        if !self.is_connected() {
            return None;
        }
        let mut snapshot: Vec<_> = requests.values().map(|r| r.notification.clone()).collect();
        snapshot.sort_by_key(|request| request.sequence);
        Some(snapshot)
    }

    pub(crate) async fn reply(&self, id: Value, digest: String, result: Value) -> Result<()> {
        let (written, receiver) = oneshot::channel();
        self.outgoing
            .send(Outgoing::Reply {
                id,
                digest,
                result,
                written,
            })
            .await
            .map_err(protocol_error)?;
        receiver.await.map_err(protocol_error)?
    }

    pub async fn close(&self) {
        if let Some(task) = self.task.lock().await.take() {
            task.abort();
            let _ = task.await;
        }
        self.server_requests.lock().await.clear();
        for (_, reply) in self.pending.lock().await.drain() {
            let _ = reply.send(Err(Error::ControlUnknown("Codex connection closed".into())));
        }
        let _ = self.events.send(Notification {
            value: json!({"method":"pontia/disconnected"}),
            sequence: 0,
        });
    }
}
