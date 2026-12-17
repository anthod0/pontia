use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{Path, Query, State},
    response::{IntoResponse, Response, Sse, sse::Event},
    routing::{delete, get, post, put},
};
use futures_util::{StreamExt, stream};
use pontia_agent_control::{
    AgentControl, CreateSessionRequest, InputPayload, SendMode, TurnTimelineDirection,
    TurnTimelineService, TurnTimelineServiceError,
    client_contract::auth::{
        AuthInput, AuthMethodKind, AuthSessionState, AuthState, StartLoginParams,
    },
    client_contract::{ClientOperation, ClientServicePhase},
    clients::{ClientRegistry, ClientServiceTasks},
    interactions::{Interaction, InteractionResponse, InteractionState},
};
use pontia_client_opencode::service::{ServiceManager, ServiceStarter};
use pontia_storage_sqlite::{
    connect_sqlite, repositories::workspaces::SqliteWorkspaceRepository, run_migrations,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    convert::Infallible,
    path::{Path as FsPath, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio_stream::wrappers::UnboundedReceiverStream;

#[derive(Clone)]
struct FakeState {
    config: PathBuf,
    inner: Arc<Mutex<FakeData>>,
    pid: Arc<AtomicU32>,
    timeout_prompts: Arc<AtomicU32>,
    timeout_creates: Arc<AtomicU32>,
    create_requests: Arc<AtomicU32>,
    prompt_status: Arc<AtomicU32>,
    auto_finish_prompts: Arc<AtomicBool>,
    finish_before_prompt: Arc<AtomicBool>,
    interrupt_state_changed: Arc<AtomicBool>,
    fail_form_replies: Arc<AtomicU32>,
}

#[derive(Default)]
struct FakeData {
    sessions: HashMap<String, Value>,
    replay_gate: Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>,
    replay_requests: Vec<(String, u64)>,
    logs: HashMap<String, Vec<Value>>,
    messages: HashMap<String, Vec<Value>>,
    active: HashSet<String>,
    subscribers: Vec<mpsc::UnboundedSender<Value>>,
    environments: HashMap<String, Value>,
    instructions: HashMap<String, Value>,
    prompt_requests: Vec<Value>,
    session_requests: Vec<Value>,
    seq: HashMap<String, u64>,
    permissions: HashMap<String, Vec<Value>>,
    forms: HashMap<String, Vec<Value>>,
    permission_replies: Vec<Value>,
    form_replies: Vec<Value>,
    form_cancellations: Vec<Value>,
    models: Vec<Value>,
    default_model: Value,
    integrations: Vec<Value>,
    providers: Vec<Value>,
    model_requests: Vec<Value>,
    compact_requests: Vec<String>,
    fork_requests: Vec<Value>,
    key_connections: Vec<Value>,
    oauth_connections: Vec<Value>,
    oauth_completions: Vec<Value>,
    oauth_cancellations: Vec<Value>,
    removed_credentials: Vec<String>,
    credential_list_reads: usize,
}

impl FakeState {
    fn new(config: PathBuf) -> Self {
        let data = FakeData {
            models: vec![
                json!({
                    "id":"gpt-test","providerID":"openai","name":"GPT Test",
                    "enabled":true,"variants":[{"id":"low"},{"id":"high"}],
                    "limit":{"context":1000,"output":100},
                }),
                json!({
                    "id":"disabled","providerID":"openai","name":"Disabled",
                    "enabled":false,"variants":[],"limit":{"context":2000,"output":100},
                }),
                json!({
                    "id":"unknown-limit","providerID":"openai","name":"Unknown Limit",
                    "enabled":true,"variants":[],"limit":{"context":0,"output":100},
                }),
                json!({
                    "id":"unconnected","providerID":"other","name":"Other",
                    "enabled":true,"variants":[],"limit":{"context":3000,"output":100},
                }),
            ],
            default_model: json!({"id":"gpt-test","providerID":"openai"}),
            integrations: vec![
                json!({"id":"openai","name":"OpenAI","methods":[],"connections":[{"type":"env","name":"OPENAI_API_KEY"}]}),
                json!({"id":"other","name":"Other","methods":[],"connections":[]}),
            ],
            providers: vec![json!({"id":"openai"}), json!({"id":"other"})],
            ..Default::default()
        };
        Self {
            config,
            inner: Arc::new(Mutex::new(data)),
            pid: Arc::new(AtomicU32::new(std::process::id())),
            timeout_prompts: Default::default(),
            timeout_creates: Default::default(),
            create_requests: Default::default(),
            prompt_status: Default::default(),
            auto_finish_prompts: Arc::new(AtomicBool::new(true)),
            finish_before_prompt: Default::default(),
            interrupt_state_changed: Default::default(),
            fail_form_replies: Default::default(),
        }
    }

    async fn emit(&self, native: &str, kind: &str, mut data: Value) -> Value {
        let mut inner = self.inner.lock().await;
        let seq = inner.seq.entry(native.into()).or_default();
        *seq += 1;
        data["sessionID"] = json!(native);
        let event = json!({
            "id":format!("evt_{native}_{seq}"),
            "type":kind,
            "created":*seq,
            "data":data,
            "durable":{"aggregateID":native,"seq":*seq,"version":1},
        });
        inner
            .logs
            .entry(native.into())
            .or_default()
            .push(event.clone());
        inner
            .subscribers
            .retain(|subscriber| subscriber.send(event.clone()).is_ok());
        event
    }

    async fn emit_ephemeral(&self, native: &str, kind: &str, mut data: Value) -> Value {
        data["sessionID"] = json!(native);
        let event = json!({
            "id":format!("evt_{native}_ephemeral"),
            "type":kind,
            "created":0,
            "data":data,
        });
        self.inner
            .lock()
            .await
            .subscribers
            .retain(|subscriber| subscriber.send(event.clone()).is_ok());
        event
    }

    async fn insert_session(
        &self,
        native: &str,
        cwd: &FsPath,
        parent: Option<&str>,
        archived: bool,
    ) {
        self.inner.lock().await.sessions.insert(
            native.into(),
            json!({
                "id":native,
                "parentID":parent,
                "projectID":"prj_test",
                "cost":0,
                "tokens":{},
                "time":{"created":1,"updated":1,"archived":archived.then_some(1)},
                "title":format!("Native {native}"),
                "location":{"directory":cwd},
            }),
        );
    }

    async fn create_tui(&self, native: &str, cwd: &FsPath, parent: Option<&str>, archived: bool) {
        self.insert_session(native, cwd, parent, archived).await;
        self.emit(
            native,
            "session.created",
            json!({
                "projectID":"prj_test",
                "location":{"directory":cwd},
                "parentID":parent,
                "slug":"test",
                "title":format!("Native {native}"),
                "version":"2.4.3",
            }),
        )
        .await;
    }

    async fn tui_turn(&self, native: &str, message: &str, text: &str) {
        self.inner.lock().await.active.insert(native.into());
        self.inner
            .lock()
            .await
            .messages
            .entry(native.into())
            .or_default()
            .push(json!({"id":message,"type":"user","text":text,"time":{"created":1}}));
        self.emit(native, "session.execution.started", json!({}))
            .await;
        self.emit(
            native,
            "session.inbox.delivered",
            json!({"inboxID":message}),
        )
        .await;
    }

    async fn finish(&self, native: &str, text: &str) {
        let mut inner = self.inner.lock().await;
        let index = inner.messages.get(native).map(Vec::len).unwrap_or(0);
        let messages = inner.messages.entry(native.into()).or_default();
        messages.push(json!({
            "id":format!("msg_assistant_{index}"),
            "type":"assistant",
            "agent":"build",
            "model":{"providerID":"test","id":"model"},
            "content":[{"type":"text","text":text}],
            "time":{"created":1,"completed":2},
        }));
        messages.push(json!({
            "id":format!("msg_idle_{index}"),
            "type":"idle",
            "outcome":"succeeded",
            "time":{"created":2},
        }));
        inner.active.remove(native);
        if let Some(session) = inner.sessions.get_mut(native) {
            session["time"]["updated"] = json!(index + 2);
        }
        drop(inner);
        self.emit(native, "session.execution.succeeded", json!({}))
            .await;
    }

    async fn pause_replay_on_reconnect(&self) -> oneshot::Sender<()> {
        let (ready, snapshot) = oneshot::channel();
        let (resume, gate) = oneshot::channel();
        self.inner.lock().await.replay_gate = Some((ready, gate));
        self.disconnect().await;
        tokio::time::timeout(Duration::from_secs(10), snapshot)
            .await
            .expect("missing replay request")
            .unwrap();
        resume
    }

    async fn wait_for_subscription(&self) {
        wait_until(|| async {
            self.inner
                .lock()
                .await
                .subscribers
                .iter()
                .any(|sender| !sender.is_closed())
        })
        .await;
    }

    async fn disconnect(&self) {
        self.inner.lock().await.subscribers.clear();
    }

    async fn interrupt_tui(&self, native: &str) {
        let mut inner = self.inner.lock().await;
        let index = inner.messages.get(native).map(Vec::len).unwrap_or(0);
        inner.messages.entry(native.into()).or_default().push(json!({
            "id":format!("msg_idle_{index}"),"type":"idle","outcome":"interrupted","time":{"created":2}
        }));
        inner.active.remove(native);
        drop(inner);
        self.emit(
            native,
            "session.execution.interrupted",
            json!({"reason":"user"}),
        )
        .await;
    }

    async fn ask_permission(&self, native: &str, id: &str) {
        let request = json!({
            "id":id,
            "sessionID":native,
            "action":"shell",
            "resources":["cargo test"],
            "message":"Run tests?",
        });
        self.inner
            .lock()
            .await
            .permissions
            .entry(native.into())
            .or_default()
            .push(request.clone());
        self.emit_ephemeral(native, "permission.asked", request)
            .await;
    }

    async fn settle_permission_tui(&self, native: &str, id: &str, reply: &str) {
        self.inner
            .lock()
            .await
            .permissions
            .entry(native.into())
            .or_default()
            .retain(|request| request["id"] != id);
        self.emit_ephemeral(
            native,
            "permission.replied",
            json!({"requestID":id,"reply":reply}),
        )
        .await;
    }

    async fn ask_form(&self, native: &str, form: Value) {
        self.inner
            .lock()
            .await
            .forms
            .entry(native.into())
            .or_default()
            .push(form.clone());
        self.emit_ephemeral(native, "form.created", json!({"form":form}))
            .await;
    }

    async fn settle_form_tui(&self, native: &str, id: &str, cancelled: bool) {
        self.inner
            .lock()
            .await
            .forms
            .entry(native.into())
            .or_default()
            .retain(|form| form["id"] != id);
        self.emit_ephemeral(
            native,
            if cancelled {
                "form.cancelled"
            } else {
                "form.replied"
            },
            json!({"id":id,"answer":{}}),
        )
        .await;
    }
}

struct NoopStarter;

impl ServiceStarter for NoopStarter {
    fn start<'a>(&'a self) -> ClientOperation<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}

async fn info(State(state): State<FakeState>) -> Json<Value> {
    Json(json!({"version":"2.4.3","pid":state.pid.load(Ordering::Acquire),"urls":[]}))
}

async fn create_session(State(state): State<FakeState>, Json(body): Json<Value>) -> Json<Value> {
    state.create_requests.fetch_add(1, Ordering::AcqRel);
    state.inner.lock().await.session_requests.push(body.clone());
    let native = body["id"].as_str().unwrap().to_owned();
    let cwd = PathBuf::from(body["location"]["directory"].as_str().unwrap());
    state.insert_session(&native, &cwd, None, false).await;
    if !body["model"].is_null() {
        state.inner.lock().await.sessions.get_mut(&native).unwrap()["model"] =
            body["model"].clone();
    }
    let info = state.inner.lock().await.sessions[&native].clone();
    state
        .emit(
            &native,
            "session.created",
            json!({
                "projectID":"prj_test",
                "location":{"directory":cwd},
                "slug":"test",
                "version":"2.4.3",
                "metadata":body["metadata"],
                "permissions":body["permissions"],
            }),
        )
        .await;
    if state
        .timeout_creates
        .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
            count.checked_sub(1)
        })
        .is_ok()
    {
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    Json(json!({"data":info}))
}

async fn get_session(
    State(state): State<FakeState>,
    Path(native): Path<String>,
) -> impl IntoResponse {
    let value = state.inner.lock().await.sessions.get(&native).cloned();
    match value {
        Some(value) => (axum::http::StatusCode::OK, Json(json!({"data":value}))).into_response(),
        None => (
            axum::http::StatusCode::NOT_FOUND,
            Json(json!({"error":"missing"})),
        )
            .into_response(),
    }
}

async fn active(State(state): State<FakeState>) -> Json<Value> {
    let inner = state.inner.lock().await;
    let active = inner
        .active
        .iter()
        .map(|native| (native.clone(), json!({"busy":true})))
        .collect::<serde_json::Map<_, _>>();
    Json(json!({"data":active}))
}

async fn environment(
    State(state): State<FakeState>,
    Path(native): Path<String>,
    Json(body): Json<Value>,
) -> axum::http::StatusCode {
    state.inner.lock().await.environments.insert(native, body);
    axum::http::StatusCode::NO_CONTENT
}

async fn instructions(
    State(state): State<FakeState>,
    Path((native, _)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> axum::http::StatusCode {
    state.inner.lock().await.instructions.insert(native, body);
    axum::http::StatusCode::NO_CONTENT
}

async fn prompt(
    State(state): State<FakeState>,
    Path(native): Path<String>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    let status = state.prompt_status.swap(0, Ordering::AcqRel);
    if status != 0 {
        return (
            axum::http::StatusCode::from_u16(status as u16).unwrap(),
            Json(json!({"error":"prompt rejected"})),
        )
            .into_response();
    }
    if state.finish_before_prompt.swap(false, Ordering::AcqRel) {
        state.finish(&native, "finished before steer").await;
    }
    let message = body["id"].as_str().unwrap().to_owned();
    let (is_duplicate, was_active) = {
        let mut inner = state.inner.lock().await;
        inner.prompt_requests.push(body.clone());
        let duplicate = inner
            .messages
            .entry(native.clone())
            .or_default()
            .iter()
            .any(|item| item["id"] == message);
        (duplicate, inner.active.contains(&native))
    };
    if !is_duplicate {
        state
            .inner
            .lock()
            .await
            .messages
            .entry(native.clone())
            .or_default()
            .push(json!({"id":message,"type":"user","text":body["text"],"time":{"created":1}}));
        if !was_active {
            state.inner.lock().await.active.insert(native.clone());
            state
                .emit(&native, "session.execution.started", json!({}))
                .await;
        }
        state
            .emit(
                &native,
                "session.inbox.delivered",
                json!({"inboxID":message}),
            )
            .await;
        if state.auto_finish_prompts.load(Ordering::Acquire) {
            state.finish(&native, "finished").await;
        }
    }
    if state
        .timeout_prompts
        .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
            count.checked_sub(1)
        })
        .is_ok()
    {
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    Json(json!({"data":{"id":message,"type":"user","text":body["text"]}})).into_response()
}

async fn interrupt(State(state): State<FakeState>, Path(native): Path<String>) -> Json<Value> {
    if state.interrupt_state_changed.swap(false, Ordering::AcqRel) {
        state.finish(&native, "finished before interrupt").await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        return Json(json!({"interrupted":false}));
    }
    let interrupted = state.inner.lock().await.active.remove(&native);
    if interrupted {
        let mut inner = state.inner.lock().await;
        let index = inner.messages.get(&native).map(Vec::len).unwrap_or(0);
        inner.messages.entry(native.clone()).or_default().push(json!({
            "id":format!("msg_idle_{index}"),"type":"idle","outcome":"interrupted","time":{"created":2}
        }));
        drop(inner);
        state
            .emit(
                &native,
                "session.execution.interrupted",
                json!({"reason":"user"}),
            )
            .await;
    }
    Json(json!({"interrupted":interrupted}))
}

async fn messages(State(state): State<FakeState>, Path(native): Path<String>) -> Json<Value> {
    Json(json!({
        "data":state.inner.lock().await.messages.get(&native).cloned().unwrap_or_default(),
        "cursor":{},
    }))
}

async fn fork_session(
    State(state): State<FakeState>,
    Path(native): Path<String>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    let (cwd, source, child, copied) = {
        let mut inner = state.inner.lock().await;
        let Some(source) = inner.sessions.get(&native).cloned() else {
            return axum::http::StatusCode::NOT_FOUND.into_response();
        };
        inner
            .fork_requests
            .push(json!({"sessionID":native,"body":body}));
        let child = format!("ses_forked_{}", inner.fork_requests.len());
        let source_messages = inner.messages.get(&native).cloned().unwrap_or_default();
        let copied = match body["before"].as_str() {
            Some(before) => source_messages
                .into_iter()
                .take_while(|message| message["id"] != before)
                .collect(),
            None => source_messages,
        };
        let cwd = source["location"]["directory"].clone();
        let child_info = json!({
            "id":child,
            "parentID":null,
            "fork":{"sessionID":native,"boundary":body["before"]},
            "projectID":"prj_test",
            "cost":0,
            "tokens":{},
            "time":{"created":10,"updated":10,"archived":null},
            "title":format!("Fork of {native}"),
            "location":{"directory":cwd},
        });
        inner.sessions.insert(child.clone(), child_info.clone());
        inner.messages.insert(child.clone(), copied.clone());
        (cwd, child_info, child, copied)
    };
    let _ = (cwd, copied);
    state
        .emit(
            &child,
            "session.forked",
            json!({"parentID":native,"boundary":body["before"]}),
        )
        .await;
    Json(json!({"data":source})).into_response()
}

async fn models(State(state): State<FakeState>) -> Json<Value> {
    Json(json!({"data":state.inner.lock().await.models.clone()}))
}

async fn reload(State(state): State<FakeState>) -> axum::http::StatusCode {
    let config: Value = serde_json::from_slice(&std::fs::read(&state.config).unwrap()).unwrap();
    let (provider, id) = config["model"].as_str().unwrap().split_once('/').unwrap();
    state.inner.lock().await.default_model = json!({"providerID":provider,"id":id});
    axum::http::StatusCode::NO_CONTENT
}

async fn default_model(State(state): State<FakeState>) -> Json<Value> {
    Json(json!({"data":state.inner.lock().await.default_model.clone()}))
}

async fn integrations(State(state): State<FakeState>) -> Json<Value> {
    Json(json!({"data":state.inner.lock().await.integrations.clone()}))
}

async fn providers(State(state): State<FakeState>) -> Json<Value> {
    Json(json!({"data":state.inner.lock().await.providers.clone()}))
}

async fn connect_key(
    State(state): State<FakeState>,
    Path(integration): Path<String>,
    Json(body): Json<Value>,
) -> axum::http::StatusCode {
    let mut inner = state.inner.lock().await;
    inner
        .key_connections
        .push(json!({"integrationID":integration,"body":body}));
    let credential = format!("cred_{integration}_key");
    if let Some(info) = inner
        .integrations
        .iter_mut()
        .find(|info| info["id"] == integration)
    {
        info["connections"] = json!([{
            "type":"credential","id":credential,"label":"API key","method":"key"
        }]);
    }
    axum::http::StatusCode::NO_CONTENT
}

async fn start_oauth(
    State(state): State<FakeState>,
    Path(integration): Path<String>,
    Json(body): Json<Value>,
) -> Json<Value> {
    state
        .inner
        .lock()
        .await
        .oauth_connections
        .push(json!({"integrationID":integration,"body":body}));
    Json(json!({"data":{
        "attemptID":"attempt_test","url":"https://provider.test/authorize",
        "instructions":"Authorize OpenCode","mode":"code",
        "time":{"created":1000,"expires":601000}
    }}))
}

async fn complete_oauth(
    State(state): State<FakeState>,
    Path((integration, attempt)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> axum::http::StatusCode {
    let mut inner = state.inner.lock().await;
    inner.oauth_completions.push(json!({
        "integrationID":integration,"attemptID":attempt,"body":body
    }));
    let credential = format!("cred_{integration}_oauth");
    if let Some(info) = inner
        .integrations
        .iter_mut()
        .find(|info| info["id"] == integration)
    {
        info["connections"] = json!([{
            "type":"credential","id":credential,"label":"OAuth","method":"oauth"
        }]);
    }
    axum::http::StatusCode::NO_CONTENT
}

async fn cancel_oauth(
    State(state): State<FakeState>,
    Path((integration, attempt)): Path<(String, String)>,
) -> axum::http::StatusCode {
    state
        .inner
        .lock()
        .await
        .oauth_cancellations
        .push(json!({"integrationID":integration,"attemptID":attempt}));
    axum::http::StatusCode::NO_CONTENT
}

async fn remove_credential(
    State(state): State<FakeState>,
    Path(credential): Path<String>,
) -> axum::http::StatusCode {
    let mut inner = state.inner.lock().await;
    inner.removed_credentials.push(credential.clone());
    for integration in &mut inner.integrations {
        if let Some(connections) = integration["connections"].as_array_mut() {
            connections.retain(|connection| connection["id"] != credential);
        }
    }
    axum::http::StatusCode::NO_CONTENT
}

async fn credential_list(State(state): State<FakeState>) -> Json<Value> {
    state.inner.lock().await.credential_list_reads += 1;
    Json(json!({"data":[{"id":"secret","value":{"type":"key","key":"must-not-read"}}]}))
}

async fn set_model(
    State(state): State<FakeState>,
    Path(native): Path<String>,
    Json(body): Json<Value>,
) -> axum::http::StatusCode {
    state.inner.lock().await.model_requests.push(json!({
        "sessionID":native,
        "body":body,
    }));
    state.inner.lock().await.sessions.get_mut(&native).unwrap()["model"] = body["model"].clone();
    state
        .emit(
            &native,
            "session.model.selected",
            json!({"model":body["model"]}),
        )
        .await;
    axum::http::StatusCode::NO_CONTENT
}

async fn compact(
    State(state): State<FakeState>,
    Path(native): Path<String>,
    Json(body): Json<Value>,
) -> Json<Value> {
    assert_eq!(body, json!({}));
    state
        .inner
        .lock()
        .await
        .compact_requests
        .push(native.clone());
    state
        .emit(
            &native,
            "session.compaction.started",
            json!({"reason":"manual"}),
        )
        .await;
    state
        .emit(
            &native,
            "session.compaction.ended",
            json!({
                "reason":"manual","text":"summary","model":{"providerID":"openai","id":"gpt-test"},
                "cost":0,"tokens":{"input":1,"output":1,"reasoning":0,"cache":{"read":0,"write":0}},
                "native":{},
            }),
        )
        .await;
    Json(json!({"data":{"id":"msg_compaction","type":"compaction"}}))
}

async fn permission_requests(State(state): State<FakeState>) -> Json<Value> {
    Json(json!({
        "data":state.inner.lock().await.permissions.values().flatten().cloned().collect::<Vec<_>>()
    }))
}

async fn session_permissions(
    State(state): State<FakeState>,
    Path(native): Path<String>,
) -> Json<Value> {
    Json(json!({
        "data":state.inner.lock().await.permissions.get(&native).cloned().unwrap_or_default()
    }))
}

async fn permission_reply(
    State(state): State<FakeState>,
    Path((native, request)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> axum::http::StatusCode {
    {
        let mut inner = state.inner.lock().await;
        inner.permission_replies.push(json!({
            "sessionID":native,
            "requestID":request,
            "body":body,
        }));
        inner
            .permissions
            .entry(native.clone())
            .or_default()
            .retain(|value| value["id"] != request);
    }
    state
        .emit_ephemeral(
            &native,
            "permission.replied",
            json!({"requestID":request,"reply":body["decision"]}),
        )
        .await;
    axum::http::StatusCode::NO_CONTENT
}

async fn forms(State(state): State<FakeState>) -> Json<Value> {
    Json(json!({
        "data":state.inner.lock().await.forms.values().flatten().cloned().collect::<Vec<_>>()
    }))
}

async fn session_forms(State(state): State<FakeState>, Path(native): Path<String>) -> Json<Value> {
    Json(json!({
        "data":state.inner.lock().await.forms.get(&native).cloned().unwrap_or_default()
    }))
}

async fn form_reply(
    State(state): State<FakeState>,
    Path((native, form)): Path<(String, String)>,
    Json(body): Json<Value>,
) -> axum::http::StatusCode {
    if state
        .fail_form_replies
        .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
            count.checked_sub(1)
        })
        .is_ok()
    {
        return axum::http::StatusCode::INTERNAL_SERVER_ERROR;
    }
    {
        let mut inner = state.inner.lock().await;
        inner.form_replies.push(json!({
            "sessionID":native,
            "formID":form,
            "body":body,
        }));
        inner
            .forms
            .entry(native.clone())
            .or_default()
            .retain(|value| value["id"] != form);
    }
    state
        .emit_ephemeral(
            &native,
            "form.replied",
            json!({"id":form,"answer":body["answer"]}),
        )
        .await;
    axum::http::StatusCode::NO_CONTENT
}

async fn form_cancel(
    State(state): State<FakeState>,
    Path((native, form)): Path<(String, String)>,
) -> axum::http::StatusCode {
    {
        let mut inner = state.inner.lock().await;
        inner.form_cancellations.push(json!({
            "sessionID":native,
            "formID":form,
        }));
        inner
            .forms
            .entry(native.clone())
            .or_default()
            .retain(|value| value["id"] != form);
    }
    state
        .emit_ephemeral(&native, "form.cancelled", json!({"id":form}))
        .await;
    axum::http::StatusCode::NO_CONTENT
}

async fn global_events(State(state): State<FakeState>) -> Response {
    let (sender, receiver) = mpsc::unbounded_channel();
    state.inner.lock().await.subscribers.push(sender.clone());
    let _ = sender.send(json!({"type":"server.connected","data":{"streamID":"test"}}));
    let stream = UnboundedReceiverStream::new(receiver).flat_map(|value| {
        let frame = if value["type"] == "error" {
            format!("event: error\ndata: {}\n\n", value["data"])
        } else {
            format!("data: {value}\n\n")
        }
        .into_bytes();
        let chunks = if let Some(at) = frame.iter().position(|byte| !byte.is_ascii()) {
            vec![
                Ok::<_, Infallible>(Bytes::copy_from_slice(&frame[..at + 1])),
                Ok(Bytes::copy_from_slice(&frame[at + 1..])),
            ]
        } else {
            vec![Ok(Bytes::from(frame))]
        };
        stream::iter(chunks)
    });
    Response::builder()
        .header("content-type", "text/event-stream")
        .body(Body::from_stream(stream))
        .unwrap()
}

async fn log_events(
    State(state): State<FakeState>,
    Path(native): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Sse<impl futures_util::Stream<Item = std::result::Result<Event, Infallible>>> {
    let after = query
        .get("after")
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let mut inner = state.inner.lock().await;
    inner.replay_requests.push((native.clone(), after));
    let mut values = inner
        .logs
        .get(&native)
        .into_iter()
        .flatten()
        .filter(|event| {
            event
                .pointer("/durable/seq")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                > after
        })
        .cloned()
        .collect::<Vec<_>>();
    values.push(json!({"type":"log.synced","aggregateID":native,"seq":inner.seq.get(&native).copied().unwrap_or(0)}));
    let gate = inner.replay_gate.take();
    drop(inner);
    if let Some((ready, resume)) = gate {
        ready.send(()).unwrap();
        resume.await.unwrap();
    }
    Sse::new(stream::iter(
        values
            .into_iter()
            .map(|value| Ok(Event::default().data(value.to_string()))),
    ))
}

async fn start_fake(state: FakeState) -> (String, tokio::task::JoinHandle<()>) {
    let app = Router::new()
        .route("/api/info", get(info))
        .route("/api/event", get(global_events))
        .route("/api/session", post(create_session))
        .route("/api/session/active", get(active))
        .route("/api/session/{native}", get(get_session))
        .route("/api/session/{native}/environment", put(environment))
        .route("/api/session/{native}/prompt", post(prompt))
        .route("/api/session/{native}/interrupt", post(interrupt))
        .route("/api/session/{native}/message", get(messages))
        .route("/api/session/{native}/fork", post(fork_session))
        .route("/api/session/{native}/model", post(set_model))
        .route("/api/session/{native}/compact", post(compact))
        .route("/api/model", get(models))
        .route("/api/location/reload", post(reload))
        .route("/api/model/default", get(default_model))
        .route("/api/integration", get(integrations))
        .route("/api/provider", get(providers))
        .route(
            "/api/integration/{integration}/connect/key",
            post(connect_key),
        )
        .route(
            "/api/integration/{integration}/connect/oauth",
            post(start_oauth),
        )
        .route(
            "/api/integration/{integration}/connect/oauth/{attempt}/complete",
            post(complete_oauth),
        )
        .route(
            "/api/integration/{integration}/connect/oauth/{attempt}",
            delete(cancel_oauth),
        )
        .route("/api/credential", get(credential_list))
        .route("/api/credential/{credential}", delete(remove_credential))
        .route("/api/permission/request", get(permission_requests))
        .route("/api/form", get(forms))
        .route("/api/session/{native}/permission", get(session_permissions))
        .route(
            "/api/session/{native}/permission/{request}/reply",
            post(permission_reply),
        )
        .route("/api/session/{native}/form", get(session_forms))
        .route("/api/session/{native}/form/{form}/reply", post(form_reply))
        .route("/api/session/{native}/form/{form}", delete(form_cancel))
        .route(
            "/api/experimental/session/{native}/instructions/entries/{key}",
            put(instructions),
        )
        .route("/api/experimental/session/{native}/log", get(log_events))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (url, task)
}

struct Harness {
    root: tempfile::TempDir,
    workspace: PathBuf,
    app: AgentControl,
    fake: FakeState,
    tasks: ClientServiceTasks,
    server: tokio::task::JoinHandle<()>,
}

impl Harness {
    async fn new() -> Self {
        Self::new_with_enabled(true).await
    }

    async fn new_with_enabled(enabled: bool) -> Self {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let workspace = workspace.canonicalize().unwrap();
        let fake = FakeState::new(root.path().join(".config/opencode/opencode.json"));
        let (url, server) = start_fake(fake.clone()).await;
        let state_home = root.path().join("state");
        std::fs::create_dir_all(state_home.join("opencode")).unwrap();
        write_service_record(&state_home, &url, std::process::id());
        let pool = connect_sqlite("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pontia_agent_control::workspaces::upsert_canonical_workspace(
            &pool,
            workspace.to_str().unwrap(),
            None,
        )
        .await
        .unwrap();
        let manager = ServiceManager::new(state_home.clone(), Arc::new(NoopStarter));
        let mut clients = ClientRegistry::default();
        clients.register(pontia_client_opencode::registration_with_manager(manager));
        pontia_agent_control::agent_clients::AgentClientService::new(pool.clone(), clients.clone())
            .save("opencode", "default", enabled)
            .await
            .unwrap();
        let app = AgentControl::builder(pool, root.path().into())
            .managed_private_root(root.path().join("bots"))
            .clients(clients.clone())
            .build();
        let tasks = clients
            .start_services(app.clone(), ClientServicePhase::Observation)
            .await
            .unwrap();
        if enabled {
            fake.wait_for_subscription().await;
        }
        Self {
            root,
            workspace,
            app,
            fake,
            tasks,
            server,
        }
    }

    async fn create(&self, instructions: Option<&str>) -> String {
        self.create_mode(instructions, "yolo").await
    }

    async fn create_mode(&self, instructions: Option<&str>, mode: &str) -> String {
        let request: CreateSessionRequest = serde_json::from_value(json!({
            "client_type":"opencode",
            "workspace":self.workspace,
            "mode":mode,
            "system_instructions":instructions,
            "initial_task":{"input":"build it"},
        }))
        .unwrap();
        let created = self
            .app
            .session_commands()
            .create_session(request)
            .await
            .unwrap();
        let session = created.session.session_id;
        wait_until(|| async {
            self.fake
                .inner
                .lock()
                .await
                .prompt_requests
                .iter()
                .any(|request| request["text"] == "build it")
        })
        .await;
        wait_until(|| async {
            !self
                .app
                .queries()
                .list_turn_payloads_by_type(&session, pontia_core::domain::EventType::TurnCompleted)
                .await
                .unwrap()
                .is_empty()
        })
        .await;
        self.wait_state(&session, "idle").await;
        session
    }

    async fn create_with_model(&self, model: &str, reasoning_effort: &str) -> String {
        let request: CreateSessionRequest = serde_json::from_value(json!({
            "client_type":"opencode",
            "workspace":self.workspace,
            "mode":"yolo",
            "model":model,
            "reasoning_effort":reasoning_effort,
            "initial_task":{"input":"build it"},
        }))
        .unwrap();
        let created = self
            .app
            .session_commands()
            .create_session(request)
            .await
            .unwrap();
        let session = created.session.session_id;
        wait_until(|| async {
            self.fake
                .inner
                .lock()
                .await
                .prompt_requests
                .iter()
                .any(|request| request["text"] == "build it")
        })
        .await;
        wait_until(|| async {
            !self
                .app
                .queries()
                .list_turn_payloads_by_type(&session, pontia_core::domain::EventType::TurnCompleted)
                .await
                .unwrap()
                .is_empty()
        })
        .await;
        wait_until(|| async {
            self.app
                .queries()
                .get_session(&session)
                .await
                .unwrap()
                .is_some_and(|session| session.state == "idle")
        })
        .await;
        session
    }

    async fn interactions(
        &self,
        session: &str,
        state: Option<InteractionState>,
    ) -> Vec<Interaction> {
        self.app
            .interactions()
            .list(session, state, 200, None)
            .await
            .unwrap()
            .interactions
    }

    async fn wait_interactions(
        &self,
        session: &str,
        state: Option<InteractionState>,
        count: usize,
    ) -> Vec<Interaction> {
        wait_until_value(|| async {
            let interactions = self.interactions(session, state.clone()).await;
            (interactions.len() == count).then_some(interactions)
        })
        .await
        .unwrap()
    }

    async fn respond(&self, session: &str, interaction: &str, response: InteractionResponse) {
        self.app
            .interactions()
            .respond_with(&self.app, session, interaction, &response)
            .await
            .unwrap();
    }

    async fn wait_state(&self, session: &str, state: &str) {
        wait_until(|| async {
            self.app
                .queries()
                .get_session(session)
                .await
                .unwrap()
                .is_some_and(|session| session.state == state)
        })
        .await;
    }

    async fn wait_binding(&self, native: &str) -> Option<pontia_agent_control::AgentBinding> {
        wait_until_value(|| async {
            self.app
                .store()
                .bindings()
                .binding_for_client_session("opencode", native)
                .await
                .unwrap()
        })
        .await
    }

    async fn timeline(&self, session: &str) -> pontia_agent_control::TurnTimelinePage {
        TurnTimelineService::new(self.app.event_ingest_service())
            .page(session.into(), TurnTimelineDirection::Forward, None, 100)
            .await
            .unwrap()
    }

    async fn start_tui_turn(
        &self,
        native: &str,
        message: &str,
        text: &str,
    ) -> (pontia_agent_control::AgentBinding, String) {
        self.fake
            .create_tui(native, &self.workspace, None, false)
            .await;
        let binding = self.wait_binding(native).await.unwrap();
        self.fake.tui_turn(native, message, text).await;
        self.wait_state(&binding.session_id, "busy").await;
        let turn = self
            .app
            .queries()
            .get_session(&binding.session_id)
            .await
            .unwrap()
            .unwrap()
            .current_turn_id
            .unwrap();
        (binding, turn)
    }

    async fn stop(self) {
        self.app.shutdown().notify();
        tokio::time::timeout(Duration::from_secs(5), self.tasks.join())
            .await
            .unwrap()
            .unwrap();
        self.server.abort();
    }

    async fn restart(self) -> Self {
        self.app.shutdown().notify();
        tokio::time::timeout(Duration::from_secs(5), self.tasks.join())
            .await
            .unwrap()
            .unwrap();
        let pool = self.app.db();
        let manager = ServiceManager::new(self.root.path().join("state"), Arc::new(NoopStarter));
        let mut clients = ClientRegistry::default();
        clients.register(pontia_client_opencode::registration_with_manager(manager));
        let app = AgentControl::builder(pool, self.root.path().into())
            .clients(clients.clone())
            .build();
        let tasks = clients
            .start_services(app.clone(), ClientServicePhase::Observation)
            .await
            .unwrap();
        wait_until(|| {
            let fake = self.fake.clone();
            async move {
                fake.inner
                    .lock()
                    .await
                    .subscribers
                    .iter()
                    .any(|subscriber| !subscriber.is_closed())
            }
        })
        .await;
        Self {
            root: self.root,
            workspace: self.workspace,
            app,
            fake: self.fake,
            tasks,
            server: self.server,
        }
    }

    async fn start_replacement(&self) -> (AgentControl, ClientServiceTasks) {
        let manager = ServiceManager::new(self.root.path().join("state"), Arc::new(NoopStarter));
        let mut clients = ClientRegistry::default();
        clients.register(pontia_client_opencode::registration_with_manager(manager));
        let app = AgentControl::builder(self.app.db(), self.root.path().into())
            .clients(clients.clone())
            .build();
        let tasks = clients
            .start_services(app.clone(), ClientServicePhase::Observation)
            .await
            .unwrap();
        wait_until(|| {
            let fake = self.fake.clone();
            async move {
                fake.inner
                    .lock()
                    .await
                    .subscribers
                    .iter()
                    .filter(|subscriber| !subscriber.is_closed())
                    .count()
                    >= 2
            }
        })
        .await;
        (app, tasks)
    }
}

#[tokio::test]
async fn client_enablement_wakes_observation_and_disablement_returns_it_to_idle() {
    let harness = Harness::new_with_enabled(false).await;
    assert!(harness.fake.inner.lock().await.subscribers.is_empty());
    let settings = pontia_agent_control::agent_clients::AgentClientService::with_control_changes(
        harness.app.db(),
        harness.app.clients(),
        harness.app.control_changes(),
    );
    settings.save("opencode", "default", true).await.unwrap();
    wait_until(|| {
        let fake = harness.fake.clone();
        async move {
            fake.inner
                .lock()
                .await
                .subscribers
                .iter()
                .any(|subscriber| !subscriber.is_closed())
        }
    })
    .await;

    settings.save("opencode", "default", false).await.unwrap();
    wait_until(|| {
        let fake = harness.fake.clone();
        async move {
            fake.inner
                .lock()
                .await
                .subscribers
                .iter()
                .all(mpsc::UnboundedSender::is_closed)
        }
    })
    .await;
    harness.stop().await;
}

fn write_service_record(state_home: &FsPath, url: &str, pid: u32) {
    std::fs::write(
        state_home.join("opencode/service.json"),
        json!({"id":format!("service-{pid}"),"version":"2.4.3","url":url,"pid":pid}).to_string(),
    )
    .unwrap();
}

async fn wait_until<F, Fut>(mut check: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    tokio::time::timeout(Duration::from_secs(30), async {
        while !check().await {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

async fn wait_until_value<F, Fut, T>(mut check: F) -> Option<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Some(value) = check().await {
                return Some(value);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn slow_provision_sets_sanitized_environment_without_retrying() {
    let harness = Harness::new().await;
    harness.fake.timeout_creates.store(1, Ordering::Release);
    let session = harness.create(Some("Follow the phase two contract")).await;
    let binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    let inner = harness.fake.inner.lock().await;
    assert!(binding.client_session_key.starts_with("ses_"));
    assert_eq!(harness.fake.create_requests.load(Ordering::Acquire), 1);
    assert_eq!(inner.environments.len(), 1);
    let variables = &inner.environments[&binding.client_session_key]["variables"];
    assert_eq!(variables["PONTIA_SESSION_ID"], session);
    for inherited in [
        "PONTIA_CLIENT_TYPE",
        "PONTIA_RUNTIME_INSTANCE_ID",
        "PONTIA_WORKSPACE",
        "PONTIA_RUNTIME_LOG",
        "PONTIA_BOT_ID",
    ] {
        assert!(variables.get(inherited).is_none());
    }
    assert_eq!(inner.instructions.len(), 1);
    assert_eq!(
        inner.instructions[&binding.client_session_key]["value"],
        "Follow the phase two contract"
    );
    drop(inner);
    harness.stop().await;
}

#[tokio::test]
async fn slow_prompt_uses_the_operational_timeout_without_retrying() {
    let harness = Harness::new().await;
    let session = harness.create(None).await;
    harness.fake.timeout_prompts.store(1, Ordering::Release);
    harness
        .app
        .inbox_commands()
        .send(
            &session,
            InputPayload::from("retry me"),
            SendMode::Immediate,
        )
        .await
        .unwrap();
    wait_until(|| async {
        harness
            .fake
            .inner
            .lock()
            .await
            .prompt_requests
            .iter()
            .filter(|request| request["text"] == "retry me")
            .count()
            == 1
    })
    .await;
    harness.wait_state(&session, "idle").await;
    {
        let inner = harness.fake.inner.lock().await;
        let last = inner
            .prompt_requests
            .iter()
            .find(|request| request["text"] == "retry me")
            .unwrap()["id"]
            .clone();
        assert_eq!(
            inner
                .prompt_requests
                .iter()
                .filter(|request| request["id"] == last)
                .count(),
            1
        );
    }
    harness.stop().await;
}

#[tokio::test]
async fn prompt_http_failures_map_to_rejected_state_changed_and_offline() {
    let harness = Harness::new().await;
    let session = harness.create(None).await;
    let clients = harness.app.clients();
    let client = clients.get("opencode").unwrap().session.as_ref().unwrap();
    let target = harness.app.resolve_target(&session, None).await.unwrap();
    harness.fake.prompt_status.store(404, Ordering::Release);
    let rejected = client
        .start_turn(
            harness.app.event_ingest_service(),
            &target,
            &InputPayload::from("missing native session"),
            None,
        )
        .await
        .unwrap_err();
    assert!(matches!(
        rejected,
        pontia_agent_control::DeliveryError::Rejected(_)
    ));

    harness.fake.prompt_status.store(409, Ordering::Release);
    let changed = client
        .start_turn(
            harness.app.event_ingest_service(),
            &target,
            &InputPayload::from("stale state"),
            None,
        )
        .await
        .unwrap_err();
    assert!(matches!(
        changed,
        pontia_agent_control::DeliveryError::StateChanged(_)
    ));

    harness.server.abort();
    let offline = client
        .start_turn(
            harness.app.event_ingest_service(),
            &target,
            &InputPayload::from("offline"),
            None,
        )
        .await
        .unwrap_err();
    assert!(matches!(
        offline,
        pontia_agent_control::DeliveryError::Offline(_)
    ));
    harness.app.shutdown().notify();
    tokio::time::timeout(Duration::from_secs(5), harness.tasks.join())
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn reconnect_backfills_log_once_and_advances_cursor_monotonically() {
    let harness = Harness::new().await;
    let native = "ses_backfill";
    harness
        .fake
        .create_tui(native, &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding(native).await.unwrap();
    harness.fake.disconnect().await;
    harness
        .fake
        .tui_turn(native, "msg_backfill", "offline input")
        .await;
    harness.fake.finish(native, "offline output").await;
    wait_until(|| async {
        harness
            .app
            .queries()
            .session_metadata(&binding.session_id)
            .await
            .unwrap()
            .and_then(|metadata| metadata["opencode_log_seq"].as_u64())
            .is_some_and(|seq| seq >= 4)
    })
    .await;
    let first = harness
        .app
        .queries()
        .session_metadata(&binding.session_id)
        .await
        .unwrap()
        .unwrap()["opencode_log_seq"]
        .as_u64()
        .unwrap();
    harness.fake.disconnect().await;
    harness.fake.wait_for_subscription().await;
    // Live processing starts only after log.synced.
    let mut history = harness.app.agent_events().subscribe_history();
    harness
        .fake
        .emit_ephemeral(native, "session.revert.committed", json!({}))
        .await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(10), history.recv())
            .await
            .unwrap()
            .unwrap(),
        binding.session_id
    );
    let second = harness
        .app
        .queries()
        .session_metadata(&binding.session_id)
        .await
        .unwrap()
        .unwrap()["opencode_log_seq"]
        .as_u64()
        .unwrap();
    assert!(second >= first);
    assert_eq!(
        harness
            .app
            .queries()
            .list_turn_payloads_by_type(
                &binding.session_id,
                pontia_core::domain::EventType::TurnCompleted
            )
            .await
            .unwrap()
            .len(),
        1
    );
    harness.stop().await;
}

#[tokio::test]
async fn stale_cursor_replay_deduplicates_durable_turn_facts() {
    let harness = Harness::new().await;
    let session = harness.create(None).await;
    let binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    let final_seq = harness.fake.inner.lock().await.seq[&binding.client_session_key];
    harness
        .app
        .store()
        .metadata()
        .update_key(&session, "opencode_log_seq", |_| Ok(json!(0)))
        .await
        .unwrap();
    harness.fake.disconnect().await;
    wait_until(|| async {
        harness
            .app
            .queries()
            .session_metadata(&session)
            .await
            .unwrap()
            .and_then(|metadata| metadata["opencode_log_seq"].as_u64())
            .is_some_and(|cursor| cursor >= final_seq)
    })
    .await;
    assert_eq!(
        harness
            .app
            .queries()
            .list_turn_payloads_by_type(&session, pontia_core::domain::EventType::TurnCompleted)
            .await
            .unwrap()
            .len(),
        1
    );
    harness.stop().await;
}

#[tokio::test]
async fn failure_before_delivery_is_reported_without_a_phantom_turn() {
    let harness = Harness::new().await;
    let native = "ses_early_failure";
    harness
        .fake
        .create_tui(native, &harness.workspace, None, false)
        .await;
    let session = harness.wait_binding(native).await.unwrap().session_id;
    harness
        .fake
        .emit(native, "session.execution.started", json!({}))
        .await;
    let error = json!({"name":"APIError","code":"expired_token","statusCode":401,"message":"Sign in again"});
    harness
        .fake
        .emit(native, "session.execution.failed", json!({"error":error}))
        .await;
    harness.wait_state(&session, "error").await;
    let view = harness
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    let failure = view.failure.unwrap();
    assert_eq!(failure.category, pontia_core::domain::FailureCategory::Auth);
    assert_eq!(failure.code.as_deref(), Some("expired_token"));
    assert_eq!(
        serde_json::from_str::<Value>(&failure.detail.unwrap()).unwrap(),
        error
    );
    assert!(
        harness
            .app
            .queries()
            .list_turns(&session)
            .await
            .unwrap()
            .is_empty()
    );
    harness.fake.tui_turn(native, "msg_retry", "retry").await;
    harness.wait_state(&session, "busy").await;
    assert!(
        harness
            .app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .unwrap()
            .failure
            .is_none()
    );
    harness.stop().await;
}

#[tokio::test]
async fn session_scoped_sse_error_preserves_the_provider_diagnostic() {
    let harness = Harness::new().await;
    let native = "ses_sse_error";
    harness
        .fake
        .create_tui(native, &harness.workspace, None, false)
        .await;
    let session = harness.wait_binding(native).await.unwrap().session_id;
    harness
        .fake
        .emit_ephemeral(
            native,
            "error",
            json!({"error":{"type":"provider.transport","message":"Connection lost"}}),
        )
        .await;
    harness.wait_state(&session, "error").await;
    let failure = harness
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap()
        .failure
        .unwrap();
    assert_eq!(
        failure.category,
        pontia_core::domain::FailureCategory::Network
    );
    assert_eq!(failure.code.as_deref(), Some("provider.transport"));
    assert!(failure.retryable);
    harness.stop().await;
}

#[tokio::test]
async fn fork_replays_failure_and_interruption() {
    let harness = Harness::new().await;
    let native = "ses_fork_failure";
    harness
        .fake
        .create_tui(native, &harness.workspace, None, false)
        .await;
    let session = harness.wait_binding(native).await.unwrap().session_id;
    harness.fake.tui_turn(native, "msg_first", "first").await;
    harness.fake.interrupt_tui(native).await;
    harness.wait_state(&session, "interrupted").await;
    harness.fake.tui_turn(native, "msg_second", "second").await;
    let error = json!({"type":"provider.rate-limit","message":"Limit reached","status":429});
    harness
        .fake
        .inner
        .lock()
        .await
        .messages
        .get_mut(native)
        .unwrap()
        .push(json!({
            "id":"msg_failed","type":"idle","outcome":"failed","error":error,"time":{"created":3}
        }));
    harness
        .fake
        .emit(native, "session.execution.failed", json!({"error":error}))
        .await;
    harness.wait_state(&session, "idle").await;
    let turns = harness.app.queries().list_turns(&session).await.unwrap();
    let failure = turns[1].failure.as_ref().unwrap();
    assert_eq!(
        failure.category,
        pontia_core::domain::FailureCategory::Quota
    );
    assert_eq!(failure.code.as_deref(), Some("provider.rate-limit"));
    let outcome = harness
        .app
        .session_commands()
        .fork_session(
            &session,
            pontia_agent_control::sessions::ForkSessionRequest {
                operation_id: "fork-failure".into(),
                turn_id: turns[1].turn_id.clone(),
            },
        )
        .await
        .unwrap();
    let copied = harness
        .app
        .queries()
        .list_turns(&outcome.session_id.unwrap())
        .await
        .unwrap();
    assert_eq!(copied[0].state, "interrupted");
    assert_eq!(copied[1].state, "failed");
    assert_eq!(copied[1].failure.as_ref(), Some(failure));
    harness.stop().await;
}

#[tokio::test]
async fn inputless_execution_does_not_create_a_turn() {
    let harness = Harness::new().await;
    let native = "ses_compaction";
    harness
        .fake
        .create_tui(native, &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding(native).await.unwrap();
    harness
        .fake
        .emit(native, "session.execution.started", json!({}))
        .await;
    harness
        .fake
        .emit(native, "session.execution.succeeded", json!({}))
        .await;
    wait_until(|| async {
        harness
            .app
            .queries()
            .session_metadata(&binding.session_id)
            .await
            .unwrap()
            .and_then(|metadata| metadata["opencode_log_seq"].as_u64())
            .is_some_and(|cursor| cursor >= 3)
    })
    .await;
    assert!(
        harness
            .app
            .queries()
            .list_turn_payloads_by_type(
                &binding.session_id,
                pontia_core::domain::EventType::TurnCompleted,
            )
            .await
            .unwrap()
            .is_empty()
    );
    harness.stop().await;
}

#[tokio::test]
async fn discovery_adopts_only_active_workspace_root_sessions_without_overrides() {
    let harness = Harness::new().await;
    let outside = harness.root.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    harness
        .fake
        .create_tui("ses_root", &harness.workspace, None, false)
        .await;
    harness
        .fake
        .create_tui("ses_outside", &outside, None, false)
        .await;
    harness
        .fake
        .create_tui("ses_child", &harness.workspace, Some("ses_root"), false)
        .await;
    harness
        .fake
        .create_tui("ses_archived", &harness.workspace, None, true)
        .await;
    assert!(harness.wait_binding("ses_root").await.is_some());
    // EOF drains every session processor before the next subscription.
    harness.fake.disconnect().await;
    harness.fake.wait_for_subscription().await;
    for native in ["ses_outside", "ses_child", "ses_archived"] {
        assert!(
            harness
                .app
                .store()
                .bindings()
                .binding_for_client_session("opencode", native)
                .await
                .unwrap()
                .is_none()
        );
    }
    let inner = harness.fake.inner.lock().await;
    assert!(!inner.environments.contains_key("ses_root"));
    assert!(!inner.instructions.contains_key("ses_root"));
    drop(inner);
    assert!(
        pontia_agent_control::workspaces::require_active_workspace(
            &harness.app.db(),
            outside.to_str().unwrap()
        )
        .await
        .is_err()
    );
    harness.stop().await;
}

#[tokio::test]
async fn fork_and_lazy_execution_adoption_record_lineage_and_spontaneous_turn() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_parent", &harness.workspace, None, false)
        .await;
    let parent = harness.wait_binding("ses_parent").await.unwrap();
    harness
        .fake
        .insert_session("ses_fork", &harness.workspace, Some("ses_parent"), false)
        .await;
    harness
        .fake
        .emit(
            "ses_fork",
            "session.forked",
            json!({"parentID":"ses_parent","boundary":{}}),
        )
        .await;
    let fork = harness.wait_binding("ses_fork").await.unwrap();
    wait_until(|| async {
        harness
            .app
            .queries()
            .get_session(&fork.session_id)
            .await
            .unwrap()
            .is_some_and(|session| session.lineage.is_some())
    })
    .await;
    let view = harness
        .app
        .queries()
        .get_session(&fork.session_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view.lineage.unwrap().parent_session_id, parent.session_id);

    harness
        .fake
        .tui_turn("ses_parent", "msg_parent_turn", "parent prompt")
        .await;
    harness.fake.finish("ses_parent", "parent answer").await;
    wait_until(|| async {
        let turns = harness
            .app
            .queries()
            .list_turns(&parent.session_id)
            .await
            .unwrap();
        turns.len() == 1 && turns[0].state == "completed"
    })
    .await;
    let turn = harness
        .app
        .queries()
        .list_turns(&parent.session_id)
        .await
        .unwrap();
    let explicit_fork = harness
        .app
        .session_commands()
        .fork_session(
            &parent.session_id,
            pontia_agent_control::sessions::ForkSessionRequest {
                operation_id: "fork-discovered-parent".into(),
                turn_id: turn[0].turn_id.clone(),
            },
        )
        .await
        .unwrap()
        .session_id
        .unwrap();
    let explicit_binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&explicit_fork)
        .await
        .unwrap()
        .unwrap();
    assert!(
        !harness
            .fake
            .inner
            .lock()
            .await
            .environments
            .contains_key(&explicit_binding.client_session_key)
    );

    harness
        .fake
        .insert_session("ses_lazy", &harness.workspace, None, false)
        .await;
    harness
        .fake
        .tui_turn("ses_lazy", "msg_lazy", "continued in TUI")
        .await;
    harness.fake.finish("ses_lazy", "done").await;
    let lazy = harness.wait_binding("ses_lazy").await.unwrap();
    wait_until(|| async {
        harness
            .app
            .queries()
            .list_turn_payloads_by_type(
                &lazy.session_id,
                pontia_core::domain::EventType::TurnCompleted,
            )
            .await
            .unwrap()
            .len()
            == 1
    })
    .await;
    assert_eq!(
        harness
            .app
            .queries()
            .list_turn_payloads_by_type(
                &lazy.session_id,
                pontia_core::domain::EventType::TurnCompleted
            )
            .await
            .unwrap()
            .len(),
        1
    );
    harness.stop().await;
}

#[tokio::test]
async fn reconnect_active_scan_adopts_running_root_but_not_idle_history() {
    let harness = Harness::new().await;
    harness
        .fake
        .insert_session("ses_active", &harness.workspace, None, false)
        .await;
    harness
        .fake
        .insert_session("ses_idle_old", &harness.workspace, None, false)
        .await;
    harness
        .fake
        .inner
        .lock()
        .await
        .active
        .insert("ses_active".into());
    harness.fake.disconnect().await;
    assert!(harness.wait_binding("ses_active").await.is_some());
    assert!(
        harness
            .app
            .store()
            .bindings()
            .binding_for_client_session("opencode", "ses_idle_old")
            .await
            .unwrap()
            .is_none()
    );
    harness.stop().await;
}

#[tokio::test]
async fn native_delete_exits_and_tui_input_resumes_an_unsubscribed_session() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_resume", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_resume").await.unwrap();
    harness
        .app
        .session_commands()
        .terminate_session(&binding.session_id)
        .await
        .unwrap();
    harness.wait_state(&binding.session_id, "exited").await;
    harness
        .fake
        .tui_turn("ses_resume", "msg_resume", "wake up")
        .await;
    wait_until(|| async {
        harness
            .app
            .queries()
            .get_session(&binding.session_id)
            .await
            .unwrap()
            .is_some_and(|session| session.state == "busy")
    })
    .await;
    harness.fake.finish("ses_resume", "awake").await;
    harness.wait_state(&binding.session_id, "idle").await;

    harness
        .fake
        .emit("ses_resume", "session.deleted", json!({}))
        .await;
    harness.wait_state(&binding.session_id, "exited").await;
    harness.stop().await;
}

#[tokio::test]
async fn tui_input_does_not_resume_a_session_in_a_deleted_workspace() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_inactive_workspace", &harness.workspace, None, false)
        .await;
    let binding = harness
        .wait_binding("ses_inactive_workspace")
        .await
        .unwrap();
    harness
        .app
        .session_commands()
        .terminate_session(&binding.session_id)
        .await
        .unwrap();
    harness.wait_state(&binding.session_id, "exited").await;
    let workspaces = SqliteWorkspaceRepository::new(harness.app.db());
    let workspace = workspaces
        .get_workspace_record_by_canonical_path(harness.workspace.to_str().unwrap())
        .await
        .unwrap()
        .unwrap();
    workspaces
        .mark_deleted(&workspace.workspace_id)
        .await
        .unwrap();

    harness
        .fake
        .tui_turn(
            "ses_inactive_workspace",
            "msg_inactive_workspace",
            "do not resume",
        )
        .await;
    wait_until(|| {
        let fake = harness.fake.clone();
        async move {
            fake.inner
                .lock()
                .await
                .subscribers
                .iter()
                .any(mpsc::UnboundedSender::is_closed)
        }
    })
    .await;
    assert_eq!(
        harness
            .app
            .queries()
            .get_session(&binding.session_id)
            .await
            .unwrap()
            .unwrap()
            .state,
        "exited"
    );
    harness.stop().await;
}

#[tokio::test]
async fn explicit_resume_reuses_the_native_session_and_replays_pontia_environment() {
    let harness = Harness::new().await;
    let session = harness.create(None).await;
    let binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    harness
        .app
        .session_commands()
        .terminate_session(&session)
        .await
        .unwrap();
    harness.wait_state(&session, "exited").await;
    harness
        .app
        .session_commands()
        .resume_session(&session, harness.root.path())
        .await
        .unwrap();
    harness.wait_state(&session, "idle").await;
    assert!(
        harness
            .fake
            .inner
            .lock()
            .await
            .environments
            .contains_key(&binding.client_session_key)
    );
    assert_eq!(
        harness
            .app
            .store()
            .bindings()
            .binding_for_session(&session)
            .await
            .unwrap()
            .unwrap()
            .client_session_key,
        binding.client_session_key
    );
    harness.stop().await;
}

#[tokio::test]
async fn conditional_exit_refuses_busy_and_unconditional_exit_unsubscribes() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_exit", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_exit").await.unwrap();
    harness.wait_state(&binding.session_id, "idle").await;
    harness
        .fake
        .inner
        .lock()
        .await
        .active
        .insert("ses_exit".into());
    assert!(
        !harness
            .app
            .session_commands()
            .exit_if_idle(&binding.session_id)
            .await
            .unwrap()
    );
    assert_eq!(
        harness
            .app
            .queries()
            .get_session(&binding.session_id)
            .await
            .unwrap()
            .unwrap()
            .state,
        "idle"
    );
    assert!(
        !harness
            .app
            .session_commands()
            .request_exit(&binding.session_id, None)
            .await
            .unwrap()
            .state
            .is_empty()
    );
    harness.wait_state(&binding.session_id, "exited").await;
    harness.stop().await;
}

#[tokio::test]
async fn replacement_service_fails_an_unfinished_turn_missing_from_active_sessions() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_restart", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_restart").await.unwrap();
    harness
        .fake
        .tui_turn("ses_restart", "msg_restart", "still running")
        .await;
    wait_until(|| async {
        harness
            .app
            .queries()
            .get_session(&binding.session_id)
            .await
            .unwrap()
            .is_some_and(|session| session.state == "busy")
    })
    .await;

    let mut command = tokio::process::Command::new("sleep");
    command.arg("30").kill_on_drop(true);
    let mut replacement = command.spawn().unwrap();
    let pid = replacement.id().unwrap();
    harness.fake.pid.store(pid, Ordering::Release);
    let url = {
        let record =
            std::fs::read_to_string(harness.root.path().join("state/opencode/service.json"))
                .unwrap();
        serde_json::from_str::<Value>(&record).unwrap()["url"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    write_service_record(&harness.root.path().join("state"), &url, pid);
    harness.fake.inner.lock().await.active.remove("ses_restart");
    harness.fake.disconnect().await;
    wait_until(|| async {
        !harness
            .app
            .queries()
            .list_turn_payloads_by_type(
                &binding.session_id,
                pontia_core::domain::EventType::TurnFailed,
            )
            .await
            .unwrap()
            .is_empty()
    })
    .await;
    let turns = harness
        .app
        .queries()
        .list_turn_payloads_by_type(
            &binding.session_id,
            pontia_core::domain::EventType::TurnFailed,
        )
        .await
        .unwrap();
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].1["failure"]["category"], "client_process");
    assert_eq!(turns[0].1["failure"]["code"], "opencode_service_restarted");
    assert_eq!(
        harness
            .app
            .queries()
            .get_session(&binding.session_id)
            .await
            .unwrap()
            .unwrap()
            .state,
        "idle"
    );
    replacement.kill().await.unwrap();
    harness.stop().await;
}

#[tokio::test]
async fn daemon_restart_rehydrates_an_active_execution_until_its_terminal_event() {
    let harness = Harness::new().await;
    let session = harness.create(None).await;
    let binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    harness
        .fake
        .auto_finish_prompts
        .store(false, Ordering::Release);
    harness
        .app
        .inbox_commands()
        .send(
            &session,
            InputPayload::from("survive pontiad restart"),
            SendMode::Immediate,
        )
        .await
        .unwrap();
    harness.wait_state(&session, "busy").await;

    let harness = harness.restart().await;
    harness
        .fake
        .finish(&binding.client_session_key, "still delivered")
        .await;
    harness.wait_state(&session, "idle").await;
    assert_eq!(
        harness
            .app
            .queries()
            .list_turn_payloads_by_type(&session, pontia_core::domain::EventType::TurnCompleted,)
            .await
            .unwrap()
            .len(),
        2
    );
    harness.stop().await;
}

#[tokio::test]
async fn slow_event_consumer_disconnects_and_recovers_every_durable_sequence() {
    let harness = Harness::new().await;
    let native = "ses_slow";
    harness
        .fake
        .create_tui(native, &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding(native).await.unwrap();
    // Hold the log snapshot so the live reader queues events without draining.
    let resume = harness.fake.pause_replay_on_reconnect().await;
    let subscriber = harness
        .fake
        .inner
        .lock()
        .await
        .subscribers
        .last()
        .unwrap()
        .clone();
    let mut history = harness.app.agent_events().subscribe_history();
    const REPLAY_EVENTS: usize = 256;
    for index in 0..REPLAY_EVENTS {
        if index == 129 {
            tokio::time::timeout(Duration::from_secs(10), subscriber.closed())
                .await
                .expect("full live queue did not disconnect");
        }
        harness
            .fake
            .emit(
                native,
                "session.revert.committed",
                json!({"messageID":format!("msg_{index}")}),
            )
            .await;
    }
    let expected = harness.fake.inner.lock().await.seq[native];
    resume.send(()).unwrap();
    harness.fake.wait_for_subscription().await;
    // This live notification follows all 256 replay effects and log.synced.
    harness
        .fake
        .emit_ephemeral(native, "session.revert.committed", json!({}))
        .await;
    tokio::time::timeout(Duration::from_secs(30), async {
        for _ in 0..=REPLAY_EVENTS {
            assert_eq!(history.recv().await.unwrap(), binding.session_id);
        }
    })
    .await
    .expect("missing replay or live notification");
    assert_eq!(
        harness.fake.inner.lock().await.replay_requests,
        [(native.to_owned(), 1), (native.to_owned(), 1)]
    );
    assert_eq!(
        harness
            .app
            .queries()
            .session_metadata(&binding.session_id)
            .await
            .unwrap()
            .unwrap()["opencode_log_seq"],
        expected
    );
    harness.stop().await;
}

#[tokio::test]
async fn steer_stays_on_the_running_turn_and_an_idle_race_creates_a_spontaneous_turn() {
    let harness = Harness::new().await;
    harness
        .fake
        .auto_finish_prompts
        .store(false, Ordering::Release);
    harness
        .fake
        .create_tui("ses_steer", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_steer").await.unwrap();
    harness
        .fake
        .tui_turn("ses_steer", "msg_first", "first")
        .await;
    harness.wait_state(&binding.session_id, "busy").await;

    assert_eq!(
        harness
            .app
            .inbox_commands()
            .send(
                &binding.session_id,
                InputPayload::from("steer current"),
                SendMode::Immediate,
            )
            .await
            .unwrap(),
        pontia_agent_control::SendOutcome::Delivered
    );
    wait_until(|| async { harness.fake.inner.lock().await.prompt_requests.len() == 1 }).await;
    assert_eq!(
        harness
            .app
            .queries()
            .list_turns(&binding.session_id)
            .await
            .unwrap()
            .len(),
        1
    );

    harness
        .fake
        .finish_before_prompt
        .store(true, Ordering::Release);
    assert_eq!(
        harness
            .app
            .inbox_commands()
            .send(
                &binding.session_id,
                InputPayload::from("steer after idle"),
                SendMode::Immediate,
            )
            .await
            .unwrap(),
        pontia_agent_control::SendOutcome::Delivered
    );
    wait_until(|| async {
        harness
            .app
            .queries()
            .list_turns(&binding.session_id)
            .await
            .unwrap()
            .len()
            == 2
    })
    .await;
    harness.wait_state(&binding.session_id, "busy").await;
    {
        let inner = harness.fake.inner.lock().await;
        assert_eq!(inner.prompt_requests.len(), 2);
        assert!(
            inner
                .prompt_requests
                .iter()
                .all(|request| { request["delivery"] == "steer" && request["resume"] == true })
        );
    }
    harness.fake.finish("ses_steer", "done").await;
    harness.wait_state(&binding.session_id, "idle").await;
    harness.stop().await;
}

#[tokio::test]
async fn interrupt_state_change_rechecks_inbox_and_delivers_after_native_completion() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_interrupt_race", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_interrupt_race").await.unwrap();
    harness
        .fake
        .tui_turn("ses_interrupt_race", "msg_running", "running")
        .await;
    harness.wait_state(&binding.session_id, "busy").await;
    harness
        .fake
        .interrupt_state_changed
        .store(true, Ordering::Release);

    let outcome = harness
        .app
        .inbox_commands()
        .send(
            &binding.session_id,
            InputPayload::from("deliver after interrupt race"),
            SendMode::Interrupt,
        )
        .await
        .unwrap();
    assert_eq!(outcome, pontia_agent_control::SendOutcome::Delivered);
    wait_until(|| async {
        harness
            .fake
            .inner
            .lock()
            .await
            .prompt_requests
            .iter()
            .any(|request| request["text"] == "deliver after interrupt race")
    })
    .await;
    harness.wait_state(&binding.session_id, "idle").await;
    let target = harness
        .app
        .resolve_target(&binding.session_id, None)
        .await
        .unwrap();
    let clients = harness.app.clients();
    let client = clients.get("opencode").unwrap().session.as_ref().unwrap();
    assert!(matches!(
        client
            .interrupt(harness.app.event_ingest_service(), &target)
            .await,
        Err(pontia_agent_control::DeliveryError::StateChanged(_))
    ));
    harness.stop().await;
}

#[tokio::test]
async fn tui_interrupt_updates_the_pontia_turn_immediately() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_tui_interrupt", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_tui_interrupt").await.unwrap();
    harness
        .fake
        .tui_turn("ses_tui_interrupt", "msg_running", "running")
        .await;
    harness.wait_state(&binding.session_id, "busy").await;
    harness.fake.interrupt_tui("ses_tui_interrupt").await;
    harness.wait_state(&binding.session_id, "interrupted").await;
    assert_eq!(
        harness
            .app
            .queries()
            .list_turn_payloads_by_type(
                &binding.session_id,
                pontia_core::domain::EventType::TurnInterrupted,
            )
            .await
            .unwrap()
            .len(),
        1
    );
    harness.stop().await;
}

#[tokio::test]
async fn tui_user_text_and_reasoning_stream_into_pontia() {
    let harness = Harness::new().await;
    let (binding, turn) = harness
        .start_tui_turn("ses_live_text", "msg_user", "from TUI")
        .await;
    for (kind, data, ephemeral) in [
        (
            "session.text.started",
            json!({"assistantMessageID":"msg_assistant","ordinal":0}),
            false,
        ),
        (
            "session.text.delta",
            json!({"assistantMessageID":"msg_assistant","ordinal":0,"delta":"hel"}),
            true,
        ),
        (
            "session.text.ended",
            json!({"assistantMessageID":"msg_assistant","ordinal":0,"text":"hello"}),
            false,
        ),
        (
            "session.reasoning.started",
            json!({"assistantMessageID":"msg_assistant","ordinal":1}),
            false,
        ),
        (
            "session.reasoning.delta",
            json!({"assistantMessageID":"msg_assistant","ordinal":1,"delta":"why"}),
            true,
        ),
        (
            "session.reasoning.ended",
            json!({"assistantMessageID":"msg_assistant","ordinal":1,"text":"why"}),
            false,
        ),
    ] {
        if ephemeral {
            harness
                .fake
                .emit_ephemeral("ses_live_text", kind, data)
                .await;
        } else {
            harness.fake.emit("ses_live_text", kind, data).await;
        }
    }
    let final_seq = harness.fake.inner.lock().await.seq["ses_live_text"];
    wait_until(|| async {
        harness
            .app
            .queries()
            .session_metadata(&binding.session_id)
            .await
            .unwrap()
            .and_then(|metadata| metadata["opencode_log_seq"].as_u64())
            == Some(final_seq)
    })
    .await;
    let items = serde_json::to_value(
        harness
            .app
            .live_output()
            .snapshot(&binding.session_id, &turn)
            .unwrap()
            .items,
    )
    .unwrap();
    let items = items.as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert!(
        items
            .iter()
            .any(|item| item["kind"] == "user_input" && item["text"] == "from TUI")
    );
    assert!(
        items
            .iter()
            .any(|item| item["kind"] == "assistant_text" && item["text"] == "hello")
    );
    assert!(
        items
            .iter()
            .any(|item| item["kind"] == "reasoning" && item["text"] == "why")
    );
    harness.fake.finish("ses_live_text", "hello").await;
    harness.wait_state(&binding.session_id, "idle").await;
    harness.stop().await;
}

#[tokio::test]
async fn tui_tool_lifecycle_maps_managed_calls_and_results() {
    let harness = Harness::new().await;
    let (binding, turn) = harness
        .start_tui_turn("ses_live_tools", "msg_user", "use tools")
        .await;
    let calls = [
        ("tool_search", "websearch", json!({"query":"rust"})),
        (
            "tool_read",
            "read",
            json!({"path":"src/main.rs","offset":4,"limit":3}),
        ),
        (
            "tool_edit",
            "edit",
            json!({"path":"src/main.rs","oldString":"old","newString":"new"}),
        ),
        (
            "tool_write",
            "write",
            json!({"path":"notes.txt","content":"value"}),
        ),
        (
            "tool_patch",
            "patch",
            json!({"patchText":"*** Begin Patch\n*** Update File: src/main.rs\n*** Move to: src/lib.rs\n@@\n-old\n+new\n*** End Patch"}),
        ),
        (
            "tool_shell",
            "shell",
            json!({"command":"false","timeout":1000}),
        ),
    ];
    for (call_id, name, input) in calls {
        harness
            .fake
            .emit(
                "ses_live_tools",
                "session.tool.input.started",
                json!({"assistantMessageID":"msg_assistant","id":call_id,"name":name}),
            )
            .await;
        if name == "edit" {
            harness
                .fake
                .emit_ephemeral(
                    "ses_live_tools",
                    "session.tool.input.delta",
                    json!({"assistantMessageID":"msg_assistant","id":call_id,"delta":"{}"}),
                )
                .await;
        }
        harness
            .fake
            .emit(
                "ses_live_tools",
                "session.tool.input.ended",
                json!({"assistantMessageID":"msg_assistant","id":call_id,"text":"{}"}),
            )
            .await;
        harness.fake.emit("ses_live_tools", "session.tool.called", json!({"assistantMessageID":"msg_assistant","id":call_id,"input":input,"executed":true})).await;
    }
    harness
        .fake
        .emit_ephemeral(
            "ses_live_tools",
            "session.tool.progress",
            json!({"assistantMessageID":"msg_assistant","id":"tool_edit","metadata":{}}),
        )
        .await;
    wait_until(|| async {
        harness
            .app
            .live_output()
            .snapshot(&binding.session_id, &turn)
            .is_some_and(|snapshot| {
                snapshot.items.len() == 7
                    && serde_json::to_value(snapshot.items)
                        .unwrap()
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|item| {
                            item["call_id"] == "tool_edit" && item["status"]["phase"] == "running"
                        })
            })
    })
    .await;
    harness.fake.emit("ses_live_tools", "session.tool.success", json!({"assistantMessageID":"msg_assistant","id":"tool_edit","content":[{"type":"text","text":"Edited"}],"metadata":{"files":[{"file":"src/main.rs","patch":"raw diff","additions":1,"deletions":1,"status":"modified"}]},"executed":true})).await;
    harness.fake.emit("ses_live_tools", "session.tool.failed", json!({"assistantMessageID":"msg_assistant","id":"tool_shell","error":{"message":"exit 1"},"content":[{"type":"text","text":"partial"}],"executed":true})).await;
    wait_until(|| async {
        harness
            .app
            .live_output()
            .snapshot(&binding.session_id, &turn)
            .is_some_and(|snapshot| {
                serde_json::to_value(snapshot.items)
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|item| item["status"]["phase"] == "ended")
                    .count()
                    == 2
            })
    })
    .await;
    let items = serde_json::to_value(
        harness
            .app
            .live_output()
            .snapshot(&binding.session_id, &turn)
            .unwrap()
            .items,
    )
    .unwrap();
    let items = items.as_array().unwrap();
    let tool = |id: &str| items.iter().find(|item| item["call_id"] == id).unwrap();
    assert_eq!(
        tool("tool_search")["managed_tool_use"]["input"],
        json!({"type":"web_search","query":"rust"})
    );
    assert_eq!(
        tool("tool_read")["managed_tool_use"]["input"],
        json!({"type":"read","path":"src/main.rs","start_line":4,"end_line":6})
    );
    assert_eq!(
        tool("tool_write")["managed_tool_use"]["input"],
        json!({"type":"write","path":"notes.txt"})
    );
    assert_eq!(
        tool("tool_patch")["managed_tool_use"]["input"]["type"],
        "file_changes"
    );
    assert_eq!(
        tool("tool_patch")["managed_tool_use"]["input"]["changes"][0]["move_path"],
        "src/lib.rs"
    );
    assert_eq!(tool("tool_edit")["status"]["outcome"], "succeeded");
    assert_eq!(tool("tool_edit")["result"]["content"], "Edited");
    assert_eq!(
        tool("tool_shell")["managed_tool_use"]["input"],
        json!({"type":"bash","command":"false","timeout":1000})
    );
    assert_eq!(tool("tool_shell")["status"]["outcome"], "failed");
    assert_eq!(tool("tool_shell")["result"]["content"], "partial");
    assert_eq!(tool("tool_shell")["result"]["error"]["message"], "exit 1");
    harness.fake.finish("ses_live_tools", "done").await;
    harness.wait_state(&binding.session_id, "idle").await;
    harness.stop().await;
}

#[tokio::test]
async fn tui_title_and_model_changes_update_the_pontia_session() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_metadata", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_metadata").await.unwrap();
    harness
        .fake
        .emit(
            "ses_metadata",
            "session.renamed",
            json!({"title":"你好 from TUI"}),
        )
        .await;
    harness
        .fake
        .emit(
            "ses_metadata",
            "session.model.selected",
            json!({"model":{"providerID":"openai","id":"gpt-test"}}),
        )
        .await;
    wait_until(|| async {
        harness
            .app
            .queries()
            .get_session(&binding.session_id)
            .await
            .unwrap()
            .is_some_and(|session| {
                session.title.as_deref() == Some("你好 from TUI")
                    && session.model.as_deref() == Some("openai/gpt-test")
            })
    })
    .await;
    harness.stop().await;
}

#[tokio::test]
async fn reconnect_uses_text_ended_to_correct_missing_ephemeral_deltas() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_text_recovery", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_text_recovery").await.unwrap();
    harness
        .fake
        .tui_turn("ses_text_recovery", "msg_user", "recover output")
        .await;
    harness.wait_state(&binding.session_id, "busy").await;
    let turn = harness
        .app
        .queries()
        .get_session(&binding.session_id)
        .await
        .unwrap()
        .unwrap()
        .current_turn_id
        .unwrap();
    harness
        .fake
        .emit(
            "ses_text_recovery",
            "session.text.started",
            json!({"assistantMessageID":"msg_assistant","ordinal":0}),
        )
        .await;
    wait_until(|| async {
        harness
            .app
            .live_output()
            .snapshot(&binding.session_id, &turn)
            .is_some()
    })
    .await;
    harness.fake.disconnect().await;
    harness
        .fake
        .emit_ephemeral(
            "ses_text_recovery",
            "session.text.delta",
            json!({"assistantMessageID":"msg_assistant","ordinal":0,"delta":"lost"}),
        )
        .await;
    harness
        .fake
        .emit(
            "ses_text_recovery",
            "session.text.ended",
            json!({"assistantMessageID":"msg_assistant","ordinal":0,"text":"complete snapshot"}),
        )
        .await;
    wait_until(|| async {
        harness
            .app
            .live_output()
            .snapshot(&binding.session_id, &turn)
            .is_some_and(|snapshot| {
                serde_json::to_value(snapshot.items)
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| {
                        item["kind"] == "assistant_text" && item["text"] == "complete snapshot"
                    })
            })
    })
    .await;
    harness
        .fake
        .finish("ses_text_recovery", "complete snapshot")
        .await;
    harness.wait_state(&binding.session_id, "idle").await;
    harness.stop().await;
}

#[tokio::test]
async fn session_modes_send_default_yolo_and_memory_permission_rules() {
    let harness = Harness::new().await;
    harness.create_mode(None, "default").await;
    harness.create_mode(None, "yolo").await;
    harness.create_mode(None, "memory").await;
    let requests = harness.fake.inner.lock().await.session_requests.clone();
    assert!(requests[0].get("permissions").is_none());
    assert_eq!(
        requests[1]["permissions"],
        json!([{"action":"*","resource":"*","effect":"allow"}])
    );
    assert_eq!(
        requests[2]["permissions"],
        json!([
            {"action":"*","resource":"*","effect":"deny"},
            {"action":"read","resource":"*","effect":"allow"},
            {"action":"grep","resource":"*","effect":"allow"},
            {"action":"glob","resource":"*","effect":"allow"},
            {"action":"shell","resource":"*","effect":"allow"},
        ])
    );
    assert!(!harness.workspace.join("opencode.json").exists());
    harness.stop().await;
}

#[tokio::test]
async fn bot_create_and_resume_install_location_permissions_atomically() {
    let harness = Harness::new().await;
    let directory = harness.root.path().join("bots/alice");
    std::fs::create_dir_all(&directory).unwrap();
    let config = directory.join("opencode.json");
    let mut request: CreateSessionRequest = serde_json::from_value(json!({
        "client_type":"opencode", "workspace":directory, "mode":"bot",
    }))
    .unwrap();
    request.ownership = Some(pontia_agent_control::SessionOwnership {
        application_id: "bot".into(),
        reference: "alice".into(),
    });
    let session = harness
        .app
        .session_commands()
        .create_session(request)
        .await
        .unwrap()
        .session
        .session_id;
    harness.wait_state(&session, "idle").await;
    let requests = harness.fake.inner.lock().await.session_requests.clone();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["location"]["directory"], json!(directory));
    assert!(requests[0].get("permissions").is_none());

    let installed = std::fs::read(&config).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&installed).unwrap(),
        json!({
            "permissions":[
                {"action":"*","resource":"*","effect":"deny"},
                {"action":"read","resource":"*","effect":"allow"},
                {"action":"glob","resource":"*","effect":"allow"},
                {"action":"grep","resource":"*","effect":"allow"},
                {"action":"shell","resource":"*","effect":"allow"},
                {"action":"external_directory","resource":"*","effect":"allow"},
                {"action":"edit","resource":"*","effect":"allow"},
                {"action":"edit","resource":"/*","effect":"deny"},
                {"action":"edit","resource":"../*","effect":"deny"},
            ]
        })
    );

    harness
        .app
        .session_commands()
        .terminate_session(&session)
        .await
        .unwrap();
    harness.wait_state(&session, "exited").await;
    let previous = directory.join("previous");
    std::fs::hard_link(&config, &previous).unwrap();
    std::fs::write(&config, b"stale").unwrap();
    harness
        .app
        .session_commands()
        .resume_session(&session, harness.root.path())
        .await
        .unwrap();
    harness.wait_state(&session, "idle").await;
    assert_eq!(std::fs::read(&config).unwrap(), installed);
    assert_eq!(std::fs::read(previous).unwrap(), b"stale");
    assert_eq!(harness.fake.inner.lock().await.session_requests.len(), 1);
    harness
        .app
        .session_commands()
        .terminate_session(&session)
        .await
        .unwrap();
    harness.wait_state(&session, "exited").await;
    std::fs::remove_file(&config).unwrap();
    let native = requests[0]["id"].as_str().unwrap();
    harness
        .fake
        .tui_turn(native, "msg_bot_resume", "wake up")
        .await;
    harness.wait_state(&session, "busy").await;
    assert_eq!(std::fs::read(config).unwrap(), installed);
    harness.stop().await;
}

#[tokio::test]
async fn permission_settles_from_pontia_and_tui_without_expiring_the_local_reply() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_permission", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_permission").await.unwrap();

    harness
        .fake
        .ask_permission("ses_permission", "per_pontia")
        .await;
    let first = harness
        .wait_interactions(&binding.session_id, Some(InteractionState::Pending), 1)
        .await
        .remove(0);
    assert_eq!(
        first
            .options
            .iter()
            .map(|option| option.key.as_str())
            .collect::<Vec<_>>(),
        vec!["once", "always", "reject"]
    );
    assert!(first.allows_custom_text);
    harness
        .respond(
            &binding.session_id,
            &first.interaction_id,
            InteractionResponse::Choice {
                option_key: None,
                custom_text: Some("Use a safer command".into()),
            },
        )
        .await;
    wait_until(|| async {
        harness
            .app
            .interactions()
            .get(&binding.session_id, &first.interaction_id)
            .await
            .is_ok_and(|item| item.state == InteractionState::Resolved)
    })
    .await;
    assert_eq!(
        harness.fake.inner.lock().await.permission_replies[0],
        json!({
            "sessionID":"ses_permission",
            "requestID":"per_pontia",
            "body":{"decision":"reject","message":"Use a safer command"},
        })
    );

    harness
        .fake
        .ask_permission("ses_permission", "per_tui")
        .await;
    let second = harness
        .wait_interactions(&binding.session_id, Some(InteractionState::Pending), 1)
        .await
        .remove(0);
    harness
        .fake
        .settle_permission_tui("ses_permission", "per_tui", "reject")
        .await;
    wait_until(|| async {
        harness
            .app
            .interactions()
            .get(&binding.session_id, &second.interaction_id)
            .await
            .is_ok_and(|item| item.state == InteractionState::Expired)
    })
    .await;
    let unblocked = harness
        .app
        .event_ingest_service()
        .list_events(&binding.session_id)
        .await
        .unwrap()
        .into_iter()
        .filter(|event| event.event_type == pontia_core::domain::EventType::InteractionUnblocked)
        .count();
    assert_eq!(unblocked, 2);
    harness.stop().await;
}

#[tokio::test]
async fn multi_field_form_collects_typed_answers_and_expires_false_when_field() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_form", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_form").await.unwrap();
    harness
        .fake
        .ask_form(
            "ses_form",
            json!({
                "id":"frm_multi",
                "sessionID":"ses_form",
                "title":"Project setup",
                "fields":[
                    {"key":"kind","type":"string","required":true,"default":"js","options":[{"value":"rust","label":"Rust"},{"value":"js","label":"JavaScript"}]},
                    {"key":"name","type":"string","required":true},
                    {"key":"ratio","type":"number","required":true,"minimum":0,"maximum":1},
                    {"key":"count","type":"integer","required":true,"minimum":1},
                    {"key":"agree","type":"boolean","required":true},
                    {"key":"oauth","type":"external","url":"https://example.test/connect","title":"Connect account","description":"Authorize access"},
                    {"key":"tags","type":"multiselect","required":true,"options":[{"value":"fast","label":"Fast"},{"value":"safe","label":"Safe"}],"custom":true,"when":[{"key":"kind","op":"eq","value":"rust"}]},
                    {"key":"modern","type":"string","required":true,"when":[{"key":"kind","op":"ne","value":"js"}]},
                    {"key":"legacy","type":"string","required":true,"when":[{"key":"kind","op":"eq","value":"js"}]},
                    {"key":"obsolete","type":"string","required":true,"when":[{"key":"kind","op":"eq","value":"js"}]}
                ]
            }),
        )
        .await;
    let initial = harness
        .wait_interactions(&binding.session_id, Some(InteractionState::Pending), 8)
        .await;
    assert!(
        initial
            .iter()
            .find(|item| item.title == "Connect account")
            .unwrap()
            .description
            .as_deref()
            .unwrap()
            .contains("https://example.test/connect")
    );
    let legacy = initial.iter().find(|item| item.title == "legacy").unwrap();
    harness
        .respond(
            &binding.session_id,
            &legacy.interaction_id,
            InteractionResponse::Text {
                text: "answered before condition".into(),
            },
        )
        .await;
    let kind = initial.iter().find(|item| item.title == "kind").unwrap();
    harness
        .respond(
            &binding.session_id,
            &kind.interaction_id,
            InteractionResponse::choice("rust"),
        )
        .await;
    wait_until(|| async {
        harness
            .interactions(&binding.session_id, Some(InteractionState::Expired))
            .await
            .iter()
            .any(|item| item.title == "obsolete")
    })
    .await;

    let pending = harness
        .interactions(&binding.session_id, Some(InteractionState::Pending))
        .await;
    for item in pending {
        let response = match item.title.as_str() {
            "name" => InteractionResponse::Text {
                text: "pontia".into(),
            },
            "ratio" => InteractionResponse::Text { text: "0.5".into() },
            "count" => InteractionResponse::Text { text: "3".into() },
            "agree" => InteractionResponse::choice("true"),
            "Connect account" => InteractionResponse::Text {
                text: "done".into(),
            },
            "tags" => InteractionResponse::MultiSelect {
                option_keys: vec!["fast".into()],
                custom_text: Some("portable".into()),
            },
            "modern" => InteractionResponse::Text {
                text: "v2 schema".into(),
            },
            title => panic!("unexpected pending form field {title}"),
        };
        harness
            .respond(&binding.session_id, &item.interaction_id, response)
            .await;
    }
    wait_until(|| async { harness.fake.inner.lock().await.form_replies.len() == 1 }).await;
    assert_eq!(
        harness.fake.inner.lock().await.form_replies[0],
        json!({
            "sessionID":"ses_form",
            "formID":"frm_multi",
            "body":{"answer":{
                "kind":"rust",
                "name":"pontia",
                "ratio":0.5,
                "count":3.0,
                "agree":true,
                "oauth":true,
                "tags":["fast","portable"],
                "modern":"v2 schema"
            }}
        })
    );
    assert_eq!(
        harness
            .interactions(&binding.session_id, Some(InteractionState::Resolved))
            .await
            .len(),
        9
    );
    wait_until(|| async {
        harness
            .app
            .event_ingest_service()
            .list_events(&binding.session_id)
            .await
            .unwrap()
            .into_iter()
            .filter(|event| {
                event.event_type == pontia_core::domain::EventType::InteractionUnblocked
            })
            .count()
            == 10
    })
    .await;
    harness.stop().await;
}

#[tokio::test]
async fn daemon_restart_replays_resolved_form_fields_before_submitting() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_form_restart", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_form_restart").await.unwrap();
    harness
        .fake
        .ask_form(
            "ses_form_restart",
            json!({
                "id":"frm_restart",
                "sessionID":"ses_form_restart",
                "title":"Restarted form",
                "fields":[
                    {"key":"first","type":"string","required":true},
                    {"key":"second","type":"string","required":true}
                ]
            }),
        )
        .await;
    let fields = harness
        .wait_interactions(&binding.session_id, Some(InteractionState::Pending), 2)
        .await;
    let first = fields.iter().find(|field| field.title == "first").unwrap();
    harness
        .respond(
            &binding.session_id,
            &first.interaction_id,
            InteractionResponse::Text {
                text: "saved".into(),
            },
        )
        .await;

    let (replacement, replacement_tasks) = harness.start_replacement().await;
    let second = replacement
        .interactions()
        .list(
            &binding.session_id,
            Some(InteractionState::Pending),
            200,
            None,
        )
        .await
        .unwrap()
        .interactions
        .into_iter()
        .find(|field| field.title == "second")
        .unwrap();
    let resolver = replacement
        .clients()
        .get("opencode")
        .unwrap()
        .interactions
        .clone()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            match resolver
                .resolve(
                    replacement.event_ingest_service(),
                    &binding.session_id,
                    &second.interaction_id,
                    &InteractionResponse::Text {
                        text: "continued".into(),
                    },
                )
                .await
            {
                Ok(()) => break,
                Err(pontia_core::Error::StateConflict(_)) => tokio::task::yield_now().await,
                Err(error) => panic!("replacement form resolution failed: {error}"),
            }
        }
    })
    .await
    .unwrap();
    wait_until(|| async { harness.fake.inner.lock().await.form_replies.len() == 1 }).await;
    assert_eq!(
        harness.fake.inner.lock().await.form_replies[0]["body"]["answer"],
        json!({"first":"saved","second":"continued"})
    );
    replacement.shutdown().notify();
    tokio::time::timeout(Duration::from_secs(5), replacement_tasks.join())
        .await
        .unwrap()
        .unwrap();
    harness.stop().await;
}

#[tokio::test]
async fn optional_fields_are_presented_and_answered_before_form_submission() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_optional_form", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_optional_form").await.unwrap();
    harness
        .fake
        .ask_form(
            "ses_optional_form",
            json!({
                "id":"frm_optional",
                "sessionID":"ses_optional_form",
                "title":"Optional form",
                "fields":[{"key":"note","type":"string","required":false}]
            }),
        )
        .await;
    let field = harness
        .wait_interactions(&binding.session_id, Some(InteractionState::Pending), 1)
        .await
        .remove(0);
    assert!(harness.fake.inner.lock().await.form_replies.is_empty());
    harness
        .respond(
            &binding.session_id,
            &field.interaction_id,
            InteractionResponse::Text {
                text: "optional answer".into(),
            },
        )
        .await;
    wait_until(|| async { harness.fake.inner.lock().await.form_replies.len() == 1 }).await;
    harness.stop().await;
}

#[tokio::test]
async fn failed_form_submission_expires_the_response_without_recording_a_reply() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_failed_form", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_failed_form").await.unwrap();
    harness
        .fake
        .ask_form(
            "ses_failed_form",
            json!({
                "id":"frm_failed",
                "sessionID":"ses_failed_form",
                "title":"Failed form",
                "fields":[{"key":"answer","type":"string","required":true}]
            }),
        )
        .await;
    let field = harness
        .wait_interactions(&binding.session_id, Some(InteractionState::Pending), 1)
        .await
        .remove(0);
    harness.fake.fail_form_replies.store(1, Ordering::Release);
    let result = harness
        .app
        .interactions()
        .respond_with(
            &harness.app,
            &binding.session_id,
            &field.interaction_id,
            &InteractionResponse::Text {
                text: "not submitted".into(),
            },
        )
        .await;
    assert!(matches!(
        result,
        Err(pontia_agent_control::interactions::InteractionError::Expired)
    ));
    assert!(harness.fake.inner.lock().await.form_replies.is_empty());
    harness
        .fake
        .settle_form_tui("ses_failed_form", "frm_failed", true)
        .await;
    harness.stop().await;
}

#[tokio::test]
async fn child_permission_and_form_bind_to_root_but_reply_to_child_routes() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_root_interaction", &harness.workspace, None, false)
        .await;
    let root = harness.wait_binding("ses_root_interaction").await.unwrap();
    harness
        .fake
        .create_tui(
            "ses_child_interaction",
            &harness.workspace,
            Some("ses_root_interaction"),
            false,
        )
        .await;

    harness
        .fake
        .ask_permission("ses_child_interaction", "per_child")
        .await;
    let permission = harness
        .wait_interactions(&root.session_id, Some(InteractionState::Pending), 1)
        .await
        .remove(0);
    harness
        .respond(
            &root.session_id,
            &permission.interaction_id,
            InteractionResponse::choice("always"),
        )
        .await;

    harness
        .fake
        .ask_form(
            "ses_child_interaction",
            json!({
                "id":"frm_child",
                "sessionID":"ses_child_interaction",
                "title":"Child question",
                "fields":[{"key":"answer","type":"string","required":true}]
            }),
        )
        .await;
    let form = harness
        .wait_interactions(&root.session_id, Some(InteractionState::Pending), 1)
        .await
        .remove(0);
    harness
        .respond(
            &root.session_id,
            &form.interaction_id,
            InteractionResponse::Text { text: "yes".into() },
        )
        .await;
    let inner = harness.fake.inner.lock().await;
    assert_eq!(
        inner.permission_replies[0]["sessionID"],
        "ses_child_interaction"
    );
    assert_eq!(inner.form_replies[0]["sessionID"], "ses_child_interaction");
    drop(inner);
    harness.stop().await;
}

#[tokio::test]
async fn tui_form_reply_and_cancel_expire_every_corresponding_interaction() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_tui_forms", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_tui_forms").await.unwrap();
    for (id, cancelled) in [("frm_replied", false), ("frm_cancelled", true)] {
        harness
            .fake
            .ask_form(
                "ses_tui_forms",
                json!({
                    "id":id,
                    "sessionID":"ses_tui_forms",
                    "title":"TUI form",
                    "fields":[
                        {"key":"first","type":"string","required":true},
                        {"key":"second","type":"boolean","required":true}
                    ]
                }),
            )
            .await;
        harness
            .wait_interactions(&binding.session_id, Some(InteractionState::Pending), 2)
            .await;
        harness
            .fake
            .settle_form_tui("ses_tui_forms", id, cancelled)
            .await;
        harness
            .wait_interactions(&binding.session_id, Some(InteractionState::Pending), 0)
            .await;
    }
    assert_eq!(
        harness
            .interactions(&binding.session_id, Some(InteractionState::Expired))
            .await
            .len(),
        4
    );
    harness.stop().await;
}

#[tokio::test]
async fn hidden_and_global_forms_are_cancelled_without_interactions() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_cancel_forms", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_cancel_forms").await.unwrap();
    harness
        .fake
        .ask_form(
            "ses_cancel_forms",
            json!({
                "id":"frm_hidden",
                "sessionID":"ses_cancel_forms",
                "title":"Hidden",
                "fields":[{"key":"secret","type":"string","hidden":true,"required":true}]
            }),
        )
        .await;
    harness
        .fake
        .ask_form(
            "global",
            json!({
                "id":"frm_global",
                "sessionID":"global",
                "title":"Global",
                "fields":[{"key":"answer","type":"string","required":true}]
            }),
        )
        .await;
    wait_until(|| async { harness.fake.inner.lock().await.form_cancellations.len() == 2 }).await;
    assert!(
        harness
            .interactions(&binding.session_id, Some(InteractionState::Pending))
            .await
            .is_empty()
    );
    harness.stop().await;
}

#[tokio::test]
async fn reconnect_preserves_pending_interaction_then_expires_it_after_sixty_seconds_offline() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_reconnect_interaction", &harness.workspace, None, false)
        .await;
    let binding = harness
        .wait_binding("ses_reconnect_interaction")
        .await
        .unwrap();
    harness
        .fake
        .ask_permission("ses_reconnect_interaction", "per_reconnect")
        .await;
    let original = harness
        .wait_interactions(&binding.session_id, Some(InteractionState::Pending), 1)
        .await
        .remove(0);
    harness.fake.disconnect().await;
    wait_until(|| {
        let fake = harness.fake.clone();
        async move { !fake.inner.lock().await.subscribers.is_empty() }
    })
    .await;
    let unavailable_reason = || async {
        harness
            .app
            .queries()
            .get_session(&binding.session_id)
            .await
            .unwrap()
            .unwrap()
            .client_details["opencode"]["unavailable_reason"]
            .clone()
    };
    wait_until(|| async { unavailable_reason().await.is_null() }).await;
    let reconnected = harness
        .wait_interactions(&binding.session_id, Some(InteractionState::Pending), 1)
        .await
        .remove(0);
    assert_eq!(reconnected.interaction_id, original.interaction_id);

    harness.server.abort();
    harness.fake.disconnect().await;
    wait_until(|| async { unavailable_reason().await == "opencode_service_reconnecting" }).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(58)).await;
    tokio::time::resume();
    assert_eq!(
        harness
            .app
            .interactions()
            .get(&binding.session_id, &original.interaction_id)
            .await
            .unwrap()
            .state,
        InteractionState::Pending
    );
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(3)).await;
    tokio::time::resume();
    let expired = harness
        .wait_interactions(&binding.session_id, Some(InteractionState::Expired), 1)
        .await;
    assert_eq!(expired[0].interaction_id, original.interaction_id);
    harness.app.shutdown().notify();
    tokio::time::timeout(Duration::from_secs(5), harness.tasks.join())
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn changing_default_reloads_the_running_service() {
    let harness = Harness::new().await;
    let service = pontia_agent_control::agent_clients::AgentClientService::new(
        harness.app.db(),
        harness.app.clients(),
    );
    let context = pontia_agent_control::client_contract::ModelContext {
        pontia_home: harness.root.path(),
        workspace_dir: Some(&harness.workspace),
        vars: &std::collections::HashMap::from([(
            "HOME".into(),
            harness.root.path().display().to_string(),
        )]),
    };
    service
        .set_default_model("opencode", "default", "openai/unknown-limit", None, context)
        .await
        .unwrap();
    assert_eq!(
        harness.fake.inner.lock().await.default_model["id"],
        "unknown-limit"
    );
    harness.stop().await;
}

#[tokio::test]
async fn model_catalog_filters_connections_and_reuses_the_saved_catalog() {
    let harness = Harness::new().await;
    let service = pontia_agent_control::agent_clients::AgentClientService::new(
        harness.app.db(),
        harness.app.clients(),
    );
    let context = pontia_agent_control::client_contract::ModelContext {
        pontia_home: harness.root.path(),
        workspace_dir: Some(&harness.workspace),
        vars: &std::collections::HashMap::from([(
            "HOME".into(),
            harness.root.path().display().to_string(),
        )]),
    };
    let first = service
        .model_catalog("opencode", "default", context, false)
        .await
        .unwrap();
    assert_eq!(
        first.catalog.default_model.as_deref(),
        Some("openai/gpt-test")
    );
    assert_eq!(first.catalog.models.len(), 2);
    assert_eq!(first.catalog.models[0].id, "openai/gpt-test");
    assert_eq!(first.catalog.models[1].id, "openai/unknown-limit");
    assert_eq!(
        first.catalog.models[0]
            .reasoning_efforts
            .iter()
            .map(|effort| effort.id.as_str())
            .collect::<Vec<_>>(),
        ["low", "high"]
    );

    harness.fake.inner.lock().await.models.clear();
    let cached = service
        .model_catalog("opencode", "default", context, true)
        .await
        .unwrap();
    assert_eq!(cached.catalog.models.len(), 2);
    assert_eq!(cached.catalog.models[0].id, "openai/gpt-test");
    harness.stop().await;
}

#[tokio::test]
async fn startup_and_runtime_variants_use_structured_models_and_tui_changes_sync() {
    let harness = Harness::new().await;
    let session = harness.create_with_model("openai/gpt-test", "high").await;
    let binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    let request = harness
        .fake
        .inner
        .lock()
        .await
        .session_requests
        .last()
        .cloned()
        .unwrap();
    assert_eq!(
        request["model"],
        json!({"providerID":"openai","id":"gpt-test","variant":"high"})
    );

    harness
        .app
        .session_commands()
        .set_reasoning_effort(
            &session,
            pontia_agent_control::SetSessionReasoningEffortRequest {
                reasoning_effort: "low".into(),
            },
        )
        .await
        .unwrap();
    wait_until(|| async {
        harness
            .app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .is_some_and(|session| session.reasoning_effort.as_deref() == Some("low"))
    })
    .await;
    assert_eq!(
        harness.fake.inner.lock().await.model_requests[0]["body"],
        json!({"model":{"providerID":"openai","id":"gpt-test","variant":"low"}})
    );

    harness
        .fake
        .emit(
            &binding.client_session_key,
            "session.model.selected",
            json!({"model":{"providerID":"openai","id":"gpt-test","variant":"high"}}),
        )
        .await;
    wait_until(|| async {
        harness
            .app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .is_some_and(|session| {
                session.model.as_deref() == Some("openai/gpt-test")
                    && session.reasoning_effort.as_deref() == Some("high")
            })
    })
    .await;
    harness.stop().await;
}

#[tokio::test]
async fn usage_events_report_exact_context_and_keep_cumulative_usage_in_details() {
    let harness = Harness::new().await;
    let session = harness.create(None).await;
    let binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    harness
        .fake
        .emit_ephemeral(
            &binding.client_session_key,
            "session.usage.updated",
            json!({
                "cost":1.25,
                "tokens":{"input":600,"output":40,"reasoning":10,"cache":{"read":100,"write":50}},
            }),
        )
        .await;
    harness
        .fake
        .emit(
            &binding.client_session_key,
            "session.step.ended",
            json!({
                "assistantMessageID":"msg_assistant",
                "finish":"stop","cost":0.5,
                "tokens":{"input":600,"output":40,"reasoning":10,"cache":{"read":100,"write":50}},
            }),
        )
        .await;
    wait_until(|| async {
        harness
            .app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .is_some_and(|session| {
                session
                    .context_usage
                    .is_some_and(|usage| usage.used_tokens == Some(750))
                    && session.client_details["opencode"]["usage"]["cost"] == 1.25
            })
    })
    .await;
    let view = harness
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    let usage = view.context_usage.unwrap();
    assert_eq!(usage.max_tokens, Some(1000));
    assert_eq!(usage.remaining_tokens, Some(250));
    assert_eq!(usage.input_tokens, Some(600));
    assert_eq!(usage.output_tokens, Some(40));
    assert_eq!(usage.cache_tokens, Some(150));
    assert_eq!(usage.confidence, "exact");
    assert_eq!(view.model.as_deref(), Some("openai/gpt-test"));
    assert_eq!(
        view.client_details["opencode"]["usage"]["tokens"]["output"],
        40
    );
    harness.stop().await;
}

#[tokio::test]
async fn manual_and_automatic_compaction_report_started_completed_and_failed() {
    let harness = Harness::new().await;
    let session = harness.create_with_model("openai/gpt-test", "high").await;
    let binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    let accepted = harness
        .app
        .session_commands()
        .compact_session(&session)
        .await
        .unwrap();
    wait_until(|| async {
        harness
            .app
            .queries()
            .list_session_events(&session)
            .await
            .unwrap()
            .iter()
            .any(|event| event.event_type == "session.compaction_completed")
    })
    .await;
    let events = harness
        .app
        .queries()
        .list_session_events(&session)
        .await
        .unwrap();
    let manual = events
        .iter()
        .filter(|event| event.payload["operation_id"] == accepted.operation_id)
        .collect::<Vec<_>>();
    assert_eq!(manual.len(), 2);
    assert!(
        manual
            .iter()
            .all(|event| event.payload["trigger"] == "manual")
    );
    assert_eq!(
        harness.fake.inner.lock().await.compact_requests.as_slice(),
        std::slice::from_ref(&binding.client_session_key)
    );

    harness
        .fake
        .emit(
            &binding.client_session_key,
            "session.compaction.started",
            json!({"reason":"auto"}),
        )
        .await;
    harness
        .fake
        .emit(
            &binding.client_session_key,
            "session.compaction.failed",
            json!({
                "reason":"auto","error":{"message":"context overflow"},"cost":0,
                "tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}},
            }),
        )
        .await;
    wait_until(|| async {
        harness
            .app
            .queries()
            .list_session_events(&session)
            .await
            .unwrap()
            .iter()
            .any(|event| event.event_type == "session.compaction_failed")
    })
    .await;
    let events = harness
        .app
        .queries()
        .list_session_events(&session)
        .await
        .unwrap();
    let failed = events
        .iter()
        .find(|event| event.event_type == "session.compaction_failed")
        .unwrap();
    assert_eq!(failed.payload["trigger"], "threshold");
    assert_eq!(failed.payload["error_message"], "context overflow");
    harness.stop().await;
}

#[tokio::test]
async fn native_timeline_renders_messages_and_compaction_checkpoints() {
    let harness = Harness::new().await;
    let session = harness.create(None).await;
    let binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    {
        let mut inner = harness.fake.inner.lock().await;
        let messages = inner.messages.get_mut(&binding.client_session_key).unwrap();
        messages.insert(
            1,
            json!({
                "id":"msg_compaction_fixture","type":"compaction","status":"completed",
                "reason":"auto","summary":"compacted context","time":{"created":1},
            }),
        );
        messages.push(json!({
            "id":"msg_compaction_tail","type":"compaction","status":"completed",
            "reason":"manual","summary":"tail checkpoint","time":{"created":2},
        }));
        inner.sessions.get_mut(&binding.client_session_key).unwrap()["time"]["updated"] = json!(20);
    }
    let page = harness.timeline(&session).await;
    assert_eq!(
        page.items
            .iter()
            .map(|item| (item.turn_id.as_deref(), item.item.kind.as_str()))
            .collect::<Vec<_>>(),
        [
            (Some(page.items[0].turn_id.as_deref().unwrap()), "user"),
            (None, "context_compaction"),
            (Some(page.items[0].turn_id.as_deref().unwrap()), "assistant"),
            (None, "context_compaction"),
        ]
    );
    assert_eq!(page.items[1].item.content_preview, "compacted context");
    assert_eq!(page.items[3].item.content_preview, "tail checkpoint");

    harness
        .fake
        .create_tui("ses_checkpoint_only", &harness.workspace, None, false)
        .await;
    let checkpoint_only = harness.wait_binding("ses_checkpoint_only").await.unwrap();
    {
        let mut inner = harness.fake.inner.lock().await;
        inner.messages.insert(
            "ses_checkpoint_only".into(),
            vec![json!({
                "id":"msg_only_compaction","type":"compaction","status":"completed",
                "reason":"manual","summary":"checkpoint without a Turn","time":{"created":3},
            })],
        );
        inner.sessions.get_mut("ses_checkpoint_only").unwrap()["time"]["updated"] = json!(3);
    }
    let page = harness.timeline(&checkpoint_only.session_id).await;
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].turn_id, None);
    assert_eq!(
        page.items[0].item.content_preview,
        "checkpoint without a Turn"
    );
    harness.stop().await;
}

#[tokio::test]
async fn timeline_cache_uses_and_invalidates_the_http_fingerprint() {
    let harness = Harness::new().await;
    let session = harness.create(None).await;
    let binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    let first = harness.timeline(&session).await;
    assert!(
        first
            .items
            .iter()
            .any(|item| item.item.content_preview == "finished")
    );
    {
        let mut inner = harness.fake.inner.lock().await;
        let assistant = inner
            .messages
            .get_mut(&binding.client_session_key)
            .unwrap()
            .iter_mut()
            .find(|message| message["type"] == "assistant")
            .unwrap();
        assistant["content"][0]["text"] = json!("changed without fingerprint");
    }
    let cached = harness.timeline(&session).await;
    assert!(
        cached
            .items
            .iter()
            .any(|item| item.item.content_preview == "finished")
    );
    {
        let mut inner = harness.fake.inner.lock().await;
        inner.sessions.get_mut(&binding.client_session_key).unwrap()["time"]["updated"] = json!(99);
    }
    let invalidated = harness.timeline(&session).await;
    assert!(
        invalidated
            .items
            .iter()
            .any(|item| item.item.content_preview == "changed without fingerprint")
    );
    harness.stop().await;
}

#[tokio::test]
async fn revert_notifies_history_consumers() {
    let harness = Harness::new().await;
    let session = harness.create(None).await;
    let binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    let mut history = harness.app.agent_events().subscribe_history();
    harness
        .fake
        .emit(
            &binding.client_session_key,
            "session.revert.committed",
            json!({"messageID":"msg_reverted"}),
        )
        .await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), history.recv())
            .await
            .unwrap()
            .unwrap(),
        session
    );
    harness.stop().await;
}

#[tokio::test]
async fn deleted_native_session_makes_history_unavailable() {
    let harness = Harness::new().await;
    let session = harness.create(None).await;
    let binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    harness
        .fake
        .inner
        .lock()
        .await
        .sessions
        .remove(&binding.client_session_key);
    let error = TurnTimelineService::new(harness.app.event_ingest_service())
        .page(session, TurnTimelineDirection::Forward, None, 100)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        TurnTimelineServiceError::SourceUnavailable
            | TurnTimelineServiceError::Inner(pontia_core::Error::Unavailable(_))
    ));
    harness.stop().await;
}

#[tokio::test]
async fn fork_from_a_middle_turn_copies_history_environment_and_lineage() {
    let harness = Harness::new().await;
    let session = harness.create(None).await;
    assert_eq!(
        harness
            .app
            .inbox_commands()
            .send(
                &session,
                InputPayload::from("second prompt"),
                SendMode::Immediate,
            )
            .await
            .unwrap(),
        pontia_agent_control::SendOutcome::Delivered
    );
    wait_until(|| async {
        harness
            .app
            .queries()
            .list_turns(&session)
            .await
            .unwrap()
            .len()
            == 2
    })
    .await;
    harness.wait_state(&session, "idle").await;
    let turns = harness.app.queries().list_turns(&session).await.unwrap();
    let outcome = harness
        .app
        .session_commands()
        .fork_session(
            &session,
            pontia_agent_control::sessions::ForkSessionRequest {
                operation_id: "fork-middle".into(),
                turn_id: turns[0].turn_id.clone(),
            },
        )
        .await
        .unwrap();
    let child = outcome.session_id.unwrap();
    let child_turns = harness.app.queries().list_turns(&child).await.unwrap();
    assert_eq!(child_turns.len(), 1);
    assert_eq!(child_turns[0].input.summary.as_deref(), Some("build it"));
    let lineage = harness
        .app
        .queries()
        .get_session(&child)
        .await
        .unwrap()
        .unwrap()
        .lineage
        .unwrap();
    assert_eq!(lineage.parent_session_id, session);
    assert_eq!(
        lineage.forked_from_turn_id.as_deref(),
        Some(turns[0].turn_id.as_str())
    );
    let child_binding = harness
        .app
        .store()
        .bindings()
        .binding_for_session(&child)
        .await
        .unwrap()
        .unwrap();
    let inner = harness.fake.inner.lock().await;
    let request = inner.fork_requests.last().unwrap();
    assert_eq!(request["body"]["before"], inner.prompt_requests[1]["id"]);
    assert!(
        inner
            .environments
            .contains_key(&child_binding.client_session_key)
    );
    drop(inner);
    let page = harness.timeline(&child).await;
    assert!(
        page.items
            .iter()
            .any(|item| item.item.content_preview == "build it")
    );
    harness.stop().await;
}

#[tokio::test]
async fn daemon_restart_adopts_a_fork_from_its_durable_receipt() {
    let harness = Harness::new().await;
    let session = harness.create(None).await;
    let turn = harness.app.queries().list_turns(&session).await.unwrap()[0]
        .turn_id
        .clone();
    let client = harness
        .app
        .clients()
        .get("opencode")
        .unwrap()
        .session
        .clone()
        .unwrap();
    let native = client
        .fork_session(harness.app.event_ingest_service(), &session, &turn)
        .await
        .unwrap();

    let harness = harness.restart().await;
    let client = harness
        .app
        .clients()
        .get("opencode")
        .unwrap()
        .session
        .clone()
        .unwrap();
    let child = client
        .adopt_fork(harness.app.event_ingest_service(), &session, &native)
        .await
        .unwrap();
    let lineage = harness
        .app
        .queries()
        .get_session(&child)
        .await
        .unwrap()
        .unwrap()
        .lineage
        .unwrap();
    assert_eq!(lineage.parent_session_id, session);
    assert_eq!(lineage.forked_from_turn_id.as_deref(), Some(turn.as_str()));
    harness.stop().await;
}

#[tokio::test]
async fn auth_status_intersects_providers_without_reading_credential_secrets() {
    let harness = Harness::new().await;
    {
        let mut inner = harness.fake.inner.lock().await;
        inner.providers = vec![json!({"id":"openai"}), json!({"id":"github"})];
        inner.integrations = vec![
            json!({
                "id":"openai","name":"OpenAI",
                "methods":[{"type":"key","label":"OpenAI API key","form":[{
                    "key":"organization","type":"string","title":"Organization"
                }]}],
                "connections":[{"type":"credential","id":"cred_openai","label":"Work","method":"key"}]
            }),
            json!({
                "id":"github","name":"GitHub Copilot",
                "methods":[{"id":"github-code","type":"oauth","label":"GitHub OAuth"}],
                "connections":[]
            }),
            json!({
                "id":"not-a-provider","name":"Unrelated integration",
                "methods":[{"type":"key","label":"Secret"}],
                "connections":[{"type":"credential","id":"cred_other","label":"Other","method":"key"}]
            }),
        ];
    }
    let status = harness
        .app
        .client_auth()
        .status("opencode", "default")
        .await
        .unwrap();
    assert_eq!(status.state, AuthState::Authenticated);
    assert_eq!(status.account.unwrap().label.as_deref(), Some("OpenAI"));
    assert!(status.supports_logout);
    assert_eq!(status.methods.len(), 2);
    assert!(status.methods.iter().any(|method| {
        method.kind == AuthMethodKind::ApiKey
            && method
                .start_fields
                .iter()
                .any(|field| field.name == "api_key")
            && method
                .start_fields
                .iter()
                .any(|field| field.name == "organization")
    }));
    assert!(status.methods.iter().any(|method| {
        method.kind == AuthMethodKind::OAuthCodePaste && method.remote_compatible
    }));
    assert_eq!(harness.fake.inner.lock().await.credential_list_reads, 0);
    harness.stop().await;
}

#[tokio::test]
async fn api_key_login_uses_integration_form_and_never_lists_credentials() {
    let harness = Harness::new().await;
    harness.fake.inner.lock().await.integrations = vec![json!({
        "id":"openai","name":"OpenAI",
        "methods":[{"type":"key","label":"OpenAI API key","form":[{
            "key":"organization","type":"string","title":"Organization","required":true
        }]}],
        "connections":[]
    })];
    let started = harness
        .app
        .client_auth()
        .start_login(
            "opencode",
            "default",
            "openai:key",
            StartLoginParams {
                fields: BTreeMap::from([
                    ("api_key".into(), "sk-test".into()),
                    ("organization".into(), "org-test".into()),
                ]),
            },
        )
        .await
        .unwrap();
    wait_until(|| async {
        harness
            .app
            .client_auth()
            .snapshot("opencode", "default", &started.session_id)
            .is_ok_and(|snapshot| snapshot.state == AuthSessionState::Succeeded)
    })
    .await;
    let inner = harness.fake.inner.lock().await;
    assert_eq!(inner.key_connections.len(), 1);
    assert_eq!(inner.key_connections[0]["body"]["key"], "sk-test");
    assert_eq!(
        inner.key_connections[0]["body"]["answer"]["organization"],
        "org-test"
    );
    assert_eq!(inner.credential_list_reads, 0);
    drop(inner);
    harness.stop().await;
}

#[tokio::test]
async fn login_form_applies_conditions_and_hidden_defaults() {
    let harness = Harness::new().await;
    let mut inner = harness.fake.inner.lock().await;
    inner.providers = vec![json!({"id":"github-copilot"})];
    inner.integrations = vec![json!({
        "id":"github-copilot","name":"GitHub Copilot",
        "methods":[{"type":"key","form":[
            {"key":"deploymentType","type":"string","required":true,
             "options":[{"label":"GitHub.com","value":"github.com"},{"label":"Enterprise","value":"enterprise"}]},
            {"key":"enterpriseUrl","type":"string","required":true,
             "when":[{"key":"deploymentType","op":"eq","value":"enterprise"}]},
            {"key":"tenant","type":"string","required":true,"hidden":true,"default":"public"}
        ]}],
        "connections":[]
    })];
    drop(inner);
    let status = harness
        .app
        .client_auth()
        .status("opencode", "default")
        .await
        .unwrap();
    let method = status
        .methods
        .iter()
        .find(|method| method.id == "github-copilot:key")
        .unwrap();
    assert!(
        method
            .start_fields
            .iter()
            .find(|field| field.name == "enterpriseUrl")
            .is_some_and(|field| !field.required)
    );
    assert!(
        !method
            .start_fields
            .iter()
            .any(|field| field.name == "tenant")
    );

    for fields in [
        BTreeMap::from([
            ("api_key".into(), "github-key".into()),
            ("deploymentType".into(), "github.com".into()),
        ]),
        BTreeMap::from([
            ("api_key".into(), "enterprise-key".into()),
            ("deploymentType".into(), "enterprise".into()),
            ("enterpriseUrl".into(), "company.ghe.com".into()),
        ]),
    ] {
        let started = harness
            .app
            .client_auth()
            .start_login(
                "opencode",
                "default",
                "github-copilot:key",
                StartLoginParams { fields },
            )
            .await
            .unwrap();
        wait_until(|| async {
            harness
                .app
                .client_auth()
                .snapshot("opencode", "default", &started.session_id)
                .is_ok_and(|snapshot| snapshot.state == AuthSessionState::Succeeded)
        })
        .await;
    }

    let inner = harness.fake.inner.lock().await;
    assert_eq!(inner.key_connections.len(), 2);
    assert_eq!(
        inner.key_connections[0]["body"]["answer"],
        json!({"deploymentType":"github.com","tenant":"public"})
    );
    assert_eq!(
        inner.key_connections[1]["body"]["answer"],
        json!({
            "deploymentType":"enterprise",
            "enterpriseUrl":"company.ghe.com",
            "tenant":"public"
        })
    );
    drop(inner);
    harness.stop().await;
}

#[tokio::test]
async fn oauth_code_login_completes_and_logout_removes_connection_credential() {
    let harness = Harness::new().await;
    harness.fake.inner.lock().await.integrations = vec![json!({
        "id":"openai","name":"OpenAI",
        "methods":[{"id":"authorization-code","type":"oauth","label":"OpenAI OAuth"}],
        "connections":[]
    })];
    let auth = harness.app.client_auth();
    let started = auth
        .start_login(
            "opencode",
            "default",
            "openai:oauth:authorization-code",
            StartLoginParams::default(),
        )
        .await
        .unwrap();
    let awaiting = wait_until_value(|| async {
        auth.snapshot("opencode", "default", &started.session_id)
            .ok()
            .filter(|snapshot| snapshot.state == AuthSessionState::AwaitingUser)
    })
    .await
    .unwrap();
    assert_eq!(awaiting.state, AuthSessionState::AwaitingUser);
    assert!(matches!(
        awaiting.step,
        pontia_agent_control::client_contract::auth::AuthStep::BrowserRedirect { .. }
    ));
    auth.submit_input(
        "opencode",
        "default",
        &started.session_id,
        AuthInput::AuthCode {
            code: "oauth-test-code".into(),
        },
    )
    .await
    .unwrap();
    wait_until(|| async {
        auth.snapshot("opencode", "default", &started.session_id)
            .is_ok_and(|snapshot| snapshot.state == AuthSessionState::Succeeded)
    })
    .await;
    let status = auth.logout("opencode", "default", None).await.unwrap();
    assert_eq!(status.state, AuthState::Unauthenticated);
    let inner = harness.fake.inner.lock().await;
    assert_eq!(inner.oauth_connections.len(), 1);
    assert_eq!(
        inner.oauth_connections[0]["body"]["methodID"],
        "authorization-code"
    );
    assert_eq!(inner.oauth_completions.len(), 1);
    assert_eq!(
        inner.oauth_completions[0]["body"]["code"],
        "oauth-test-code"
    );
    assert_eq!(inner.removed_credentials, ["cred_openai_oauth"]);
    assert_eq!(inner.credential_list_reads, 0);
    drop(inner);
    harness.stop().await;
}
