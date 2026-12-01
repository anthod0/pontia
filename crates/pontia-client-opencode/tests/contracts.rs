use axum::{
    Json, Router,
    extract::{Path, Query, State},
    response::{IntoResponse, Sse, sse::Event},
    routing::{get, post, put},
};
use futures_util::{StreamExt, stream};
use pontia_agent_control::{
    AgentControl, CreateSessionRequest, InputPayload, SendMode,
    client_contract::{ClientOperation, ClientServicePhase},
    clients::{ClientRegistry, ClientServiceTasks},
};
use pontia_client_opencode::service::{ServiceManager, ServiceStarter};
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    convert::Infallible,
    path::{Path as FsPath, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Mutex, mpsc};
use tokio_stream::wrappers::UnboundedReceiverStream;

#[derive(Clone)]
struct FakeState {
    inner: Arc<Mutex<FakeData>>,
    pid: Arc<AtomicU32>,
    timeout_prompts: Arc<AtomicU32>,
    timeout_creates: Arc<AtomicU32>,
    create_requests: Arc<AtomicU32>,
    prompt_status: Arc<AtomicU32>,
}

#[derive(Default)]
struct FakeData {
    sessions: HashMap<String, Value>,
    logs: HashMap<String, Vec<Value>>,
    messages: HashMap<String, Vec<Value>>,
    active: HashSet<String>,
    subscribers: Vec<mpsc::UnboundedSender<Value>>,
    environments: HashMap<String, Value>,
    instructions: HashMap<String, Value>,
    prompt_requests: Vec<Value>,
    seq: HashMap<String, u64>,
}

impl FakeState {
    fn new() -> Self {
        Self {
            inner: Default::default(),
            pid: Arc::new(AtomicU32::new(std::process::id())),
            timeout_prompts: Default::default(),
            timeout_creates: Default::default(),
            create_requests: Default::default(),
            prompt_status: Default::default(),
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
        self.inner
            .lock()
            .await
            .messages
            .entry(native.into())
            .or_default()
            .push(json!({
                "id":format!("msg_assistant_{native}"),
                "type":"assistant",
                "agent":"build",
                "model":{"providerID":"test","id":"model"},
                "content":[{"type":"text","text":text}],
                "time":{"created":1,"completed":2},
            }));
        self.inner.lock().await.active.remove(native);
        self.emit(native, "session.execution.succeeded", json!({}))
            .await;
    }

    async fn disconnect(&self) {
        self.inner.lock().await.subscribers.clear();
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
    let native = body["id"].as_str().unwrap().to_owned();
    let cwd = PathBuf::from(body["location"]["directory"].as_str().unwrap());
    state.insert_session(&native, &cwd, None, false).await;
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
    let message = body["id"].as_str().unwrap().to_owned();
    let is_duplicate = {
        let mut inner = state.inner.lock().await;
        inner.prompt_requests.push(body.clone());
        inner
            .messages
            .entry(native.clone())
            .or_default()
            .iter()
            .any(|item| item["id"] == message)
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
        state.inner.lock().await.active.insert(native.clone());
        state
            .emit(&native, "session.execution.started", json!({}))
            .await;
        state
            .emit(
                &native,
                "session.inbox.delivered",
                json!({"inboxID":message}),
            )
            .await;
        state.finish(&native, "finished").await;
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
    let interrupted = state.inner.lock().await.active.remove(&native);
    if interrupted {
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

async fn global_events(
    State(state): State<FakeState>,
) -> Sse<impl futures_util::Stream<Item = std::result::Result<Event, Infallible>>> {
    let (sender, receiver) = mpsc::unbounded_channel();
    state.inner.lock().await.subscribers.push(sender.clone());
    let _ = sender.send(json!({"type":"server.connected","data":{"streamID":"test"}}));
    Sse::new(
        UnboundedReceiverStream::new(receiver)
            .map(|value| Ok(Event::default().data(value.to_string()))),
    )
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
    let inner = state.inner.lock().await;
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
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let workspace = workspace.canonicalize().unwrap();
        let fake = FakeState::new();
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
            .save("opencode", "default", true)
            .await
            .unwrap();
        let app = AgentControl::builder(pool, root.path().into())
            .clients(clients.clone())
            .build();
        let tasks = clients
            .start_services(app.clone(), ClientServicePhase::Observation)
            .await
            .unwrap();
        wait_until(|| {
            let fake = fake.clone();
            async move { !fake.inner.lock().await.subscribers.is_empty() }
        })
        .await;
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
        let request: CreateSessionRequest = serde_json::from_value(json!({
            "client_type":"opencode",
            "workspace":self.workspace,
            "mode":"yolo",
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

    async fn stop(self) {
        self.app.shutdown().notify();
        tokio::time::timeout(Duration::from_secs(5), self.tasks.join())
            .await
            .unwrap()
            .unwrap();
        self.server.abort();
    }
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
    tokio::time::timeout(Duration::from_secs(8), async {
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
    tokio::time::timeout(Duration::from_secs(8), async {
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
async fn provision_sets_environment_instructions_and_one_binding_despite_created_race() {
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
    assert_eq!(harness.fake.create_requests.load(Ordering::Acquire), 2);
    assert_eq!(inner.environments.len(), 1);
    assert_eq!(inner.instructions.len(), 1);
    assert_eq!(
        inner.instructions[&binding.client_session_key]["value"],
        "Follow the phase two contract"
    );
    drop(inner);
    harness.stop().await;
}

#[tokio::test]
async fn prompt_timeout_retries_the_same_message_id_without_duplicate_input() {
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
            == 2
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
            2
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
    tokio::time::sleep(Duration::from_millis(700)).await;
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
    tokio::time::sleep(Duration::from_millis(200)).await;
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
async fn replacement_service_interrupts_an_unfinished_turn_missing_from_active_sessions() {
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
                pontia_core::domain::EventType::TurnInterrupted,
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
            pontia_core::domain::EventType::TurnInterrupted,
        )
        .await
        .unwrap();
    assert_eq!(turns.len(), 1);
    assert_eq!(
        harness
            .app
            .queries()
            .get_session(&binding.session_id)
            .await
            .unwrap()
            .unwrap()
            .state,
        "interrupted"
    );
    replacement.kill().await.unwrap();
    harness.stop().await;
}

#[tokio::test]
async fn slow_event_consumer_disconnects_and_recovers_every_durable_sequence() {
    let harness = Harness::new().await;
    harness
        .fake
        .create_tui("ses_slow", &harness.workspace, None, false)
        .await;
    let binding = harness.wait_binding("ses_slow").await.unwrap();
    for index in 0..400 {
        harness
            .fake
            .emit(
                "ses_slow",
                "session.metadata.updated",
                json!({"metadata":{"index":index}}),
            )
            .await;
    }
    let expected = harness.fake.inner.lock().await.seq["ses_slow"];
    wait_until(|| async {
        harness
            .app
            .queries()
            .session_metadata(&binding.session_id)
            .await
            .unwrap()
            .and_then(|metadata| metadata["opencode_log_seq"].as_u64())
            == Some(expected)
    })
    .await;
    harness.stop().await;
}
