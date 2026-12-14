use pontia_agent_control::client_contract::conformance;
mod environment;
mod lifecycle;

use super::*;
use crate::service::confirmed_exits;
use crate::{CodexObserver, proxy::Proxy};
use futures_util::{SinkExt, StreamExt};
use pontia_agent_control::{AgentBindingService, AgentControl, clients::ClientRegistry};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::{
    net::UnixListener,
    sync::{Mutex, watch},
    task::JoinSet,
};
use tokio_tungstenite::{accept_async, tungstenite::Message};

struct Thread {
    value: Value,
    materialized: bool,
    last_input: Value,
    developer_instructions: Value,
    config: Value,
    turns: Vec<Value>,
    subscribers: Vec<mpsc::UnboundedSender<Value>>,
}

impl Thread {
    fn notify(&self, event: Value) {
        for peer in &self.subscribers {
            let _ = peer.send(event.clone());
        }
    }
}

struct Fixture {
    app: AgentControl,
    root: tempfile::TempDir,
    threads: Arc<Mutex<HashMap<String, Thread>>>,
    faults: Arc<Mutex<std::collections::HashSet<String>>>,
    calls: Arc<Mutex<Vec<(bool, String, String)>>>,
    tasks: JoinSet<()>,
    shutdown: watch::Sender<bool>,
    configuration: Arc<Mutex<Value>>,
    config_gate: Arc<tokio::sync::Semaphore>,
}

impl Fixture {
    async fn new() -> Self {
        Self::with_observer(true).await
    }

    async fn with_observer(start_observer: bool) -> Self {
        let root = tempfile::tempdir().unwrap();
        let socket = root.path().join("native.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let threads = Arc::new(Mutex::new(HashMap::<String, Thread>::new()));
        let shared = threads.clone();
        let faults = Arc::new(Mutex::new(std::collections::HashSet::<String>::new()));
        let shared_faults = faults.clone();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let shared_calls = calls.clone();
        let home = root.path().canonicalize().unwrap();
        let configuration = Arc::new(Mutex::new(json!({})));
        let native_configuration = configuration.clone();
        let config_gate = Arc::new(tokio::sync::Semaphore::new(1));
        let native_config_gate = config_gate.clone();
        let mut tasks = JoinSet::new();
        tasks.spawn(async move {
            let mut peers = JoinSet::new();
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let threads = shared.clone();
                let faults = shared_faults.clone();
                let home = home.clone();
                let calls = shared_calls.clone();
                let configuration = native_configuration.clone();
                let config_gate = native_config_gate.clone();
                peers.spawn(async move {
                    let mut wire = accept_async(stream).await.unwrap();
                    let (sender, mut events) = mpsc::unbounded_channel::<Value>();
                    let mut pontia = false;
                    loop {
                        let request = tokio::select! {
                            event = events.recv() => {
                                let Some(event) = event else { break };
                                if wire.send(Message::text(event.to_string())).await.is_err() { break; }
                                continue;
                            }
                            frame = wire.next() => {
                                let Some(Ok(Message::Text(frame))) = frame else { break };
                                serde_json::from_str::<Value>(&frame).unwrap()
                            }
                        };
                        let Some(id) = request.get("id") else { continue };
                        let method = request["method"].as_str().unwrap();
                        let params = &request["params"];
                        let native = params["threadId"].as_str().unwrap_or("");
                        calls.lock().await.push((pontia, method.into(), native.into()));
                        let _config_permit = if method == "config/read" {
                            Some(config_gate.acquire().await.unwrap())
                        } else { None };
                        let mut threads = threads.lock().await;
                        let response = if params["reject"] == true || faults.lock().await.contains(method) {
                            json!({"id":id,"error":{"code":-32600,"message":"rejected"}})
                        } else if method == "thread/unsubscribe" && faults.lock().await.contains("unsubscribe_wrong_id") {
                            json!({"id":"unmatched","result":{"status":"unsubscribed"}})
                        } else if method == "thread/unsubscribe" && faults.lock().await.contains("unsubscribe_future_status") {
                            json!({"id":id,"result":{"status":"futureStatus"}})
                        } else if method == "thread/read" && !threads[native].materialized {
                            json!({"id":id,"error":{"code":-32603,"message":"failed to read thread: rollout is empty"}})
                        } else if method == "thread/resume" && !threads[native].materialized {
                            json!({"id":id,"error":{"code":-32600,"message":format!("no rollout found for thread id {native}")}})
                        } else if method == "thread/turns/list" && !threads[native].materialized {
                            json!({"id":id,"error":{"code":-32600,"message":format!("thread {native} is not materialized yet; thread/turns/list is unavailable before first user message")}})
                        } else {
                            let result = match method {
                                "initialize" => {
                                    pontia = params["clientInfo"]["name"] == "pontia";
                                    json!({"userAgent":"codex/test","codexHome":home,"platformFamily":"unix","platformOs":std::env::consts::OS})
                                }
                                "skills/list" => json!({"data":[{"skills":[{"name":"workspace-skill"}]}]}),
                                "config/read" => json!({"config":configuration.lock().await.clone()}),
                                "thread/start" | "thread/fork" => {
                                    let inherited = threads.get(native).map(|parent| {
                                        parent.turns.iter().take_while(|turn| params["beforeTurnId"].is_null() || turn["id"] != params["beforeTurnId"]).cloned().collect::<Vec<_>>()
                                    }).unwrap_or_default();
                                    let parent = params["threadId"].clone();
                                    let native = format!("thread-{}", threads.len());
                                    let value = json!({"id":native,"sessionId":"shared-native-root","forkedFromId":parent,"cwd":params["cwd"].as_str().unwrap_or(home.to_str().unwrap()),"ephemeral":params["ephemeral"] == true,"canAcceptDirectInput":true,"status":{"type":"idle"}});
                                    threads.insert(native, Thread {
                                        value: value.clone(), last_input: Value::Null, materialized: method == "thread/fork",
                                        developer_instructions: params["developerInstructions"].clone(),
                                        config: params["config"].clone(),
                                        turns: inherited, subscribers: vec![sender.clone()],
                                    });
                                    json!({"thread":value,"model":"cli-model"})
                                }
                                "thread/read" => json!({"thread":threads[native].value}),
                                "thread/resume" => {
                                    if pontia {
                                        assert!(params.get("config").is_none(), "proxy attachment must preserve CLI configuration");
                                    }
                                    let thread = threads.get_mut(native).unwrap();
                                    if let Some(config) = params.get("config") { thread.config = config.clone(); }
                                    if let Some(instructions) = params.get("developerInstructions") {
                                        thread.developer_instructions = instructions.clone();
                                    }
                                    thread.value["status"]["type"] = json!("idle");
                                    thread.subscribers.push(sender.clone());
                                    json!({"thread":thread.value,"model":"cli-model"})
                                }
                                "thread/unsubscribe" => {
                                    let status = if let Some(thread) = threads.get_mut(native) {
                                        let subscribed = thread.subscribers.iter().any(|peer| peer.same_channel(&sender));
                                        thread.subscribers.retain(|peer| !peer.same_channel(&sender));
                                        if subscribed { "unsubscribed" } else { "notSubscribed" }
                                    } else { "notLoaded" };
                                    let faults = faults.lock().await;
                                    let status = if faults.contains("unsubscribe_not_subscribed") { "notSubscribed" }
                                        else if faults.contains("unsubscribe_not_loaded") { "notLoaded" } else { status };
                                    json!({"status":status})
                                }
                                "thread/archive" => {
                                    let thread = threads.get_mut(native).unwrap();
                                    thread.value["status"]["type"] = json!("notLoaded");
                                    thread.notify(json!({"method":"thread/archived","params":{"threadId":native}}));
                                    thread.notify(json!({"method":"thread/status/changed","params":{"threadId":native,"status":{"type":"notLoaded"}}}));
                                    thread.subscribers.clear();
                                    json!({})
                                }
                                "thread/unarchive" => json!({"thread":threads[native].value}),
                                "thread/turns/list" => json!({"data":threads[native].turns,"nextCursor":null}),
                                "turn/start" => {
                                    let thread = threads.get_mut(native).unwrap();
                                    thread.last_input = params.clone();
                                    thread.materialized = true;
                                    let turn = json!({"id":format!("turn-{}", thread.turns.len()),"status":"inProgress","items":[{"id":"input","type":"userMessage","content":[{"type":"text","text":params.pointer("/input/0/text").and_then(Value::as_str).unwrap_or("from CLI")}]}]});
                                    thread.turns.push(turn.clone());
                                    thread.notify(json!({"method":"turn/started","params":{"threadId":native,"turn":turn}}));
                                    json!({"turn":turn})
                                }
                                _ => panic!("unexpected method {method}"),
                            };
                            json!({"id":id,"result":result})
                        };
                        drop(threads);
                        if method == "thread/fork" && faults.lock().await.remove("drop_fork_response") { break; }
                        if wire.send(Message::text(response.to_string())).await.is_err() { break; }
                    }
                });
            }
        });
        CodexRuntime::install_for_test(root.path(), socket.clone())
            .await
            .unwrap();
        let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
            .await
            .unwrap();
        pontia_storage_sqlite::run_migrations(&pool).await.unwrap();
        pontia_agent_control::workspaces::upsert_canonical_workspace(
            &pool,
            root.path().canonicalize().unwrap().to_str().unwrap(),
            None,
        )
        .await
        .unwrap();
        pontia_storage_sqlite::repositories::agent_clients::SqliteAgentClientRepository::new(
            pool.clone(),
        )
        .save("codex", "default", true)
        .await
        .unwrap();
        let mut clients = ClientRegistry::default();
        clients.register(crate::registration());
        let app = AgentControl::builder(pool, root.path().into())
            .managed_private_root(root.path().join("bots"))
            .clients(clients)
            .build();
        let (shutdown, stop) = watch::channel(false);
        let observer = CodexObserver::new(&app, root.path().into());
        observer.prepare().await.unwrap();
        if start_observer {
            tasks.spawn(observer.run(stop.clone()));
        }
        let proxy = Proxy::bind(root.path()).await.unwrap();
        let (observations, incoming) = mpsc::channel(128);
        let proxy_state = app.client_context();
        tasks.spawn(async move {
            proxy
                .run(stop, move || Ok(socket.clone()), observations, proxy_state)
                .await
                .unwrap();
        });
        tasks.spawn(run(app.client_context(), incoming));
        Self {
            app,
            root,
            threads,
            faults,
            calls,
            tasks,
            shutdown,
            configuration,
            config_gate,
        }
    }

    async fn client(&self) -> crate::runtime::protocol::Socket {
        let mut wire = crate::runtime::protocol::open(&crate::proxy::socket_path(self.root.path()))
            .await
            .unwrap();
        rpc(
            &mut wire,
            "initialize",
            json!({"clientInfo":{"name":"cli"}}),
        )
        .await;
        wire
    }

    async fn session(&self, thread: &str, expected: &str) -> String {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let row: Option<(String, String)> = sqlx::query_as("SELECT s.session_id,s.state FROM sessions s JOIN agent_bindings a USING(session_id) WHERE a.client_session_key=?")
                    .bind(thread).fetch_optional(&self.app.db()).await.unwrap();
                if let Some((id, state)) = row && state == expected { return id; }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }).await.unwrap()
    }

    async fn complete(&self, native: &str) {
        let mut threads = self.threads.lock().await;
        let thread = threads.get_mut(native).unwrap();
        let turn = thread.turns.last_mut().unwrap();
        turn["status"] = json!("completed");
        turn["items"].as_array_mut().unwrap().push(
            json!({"id":"answer","type":"agentMessage","text":"done","phase":"final_answer"}),
        );
        let turn = turn.clone();
        thread.notify(json!({"method":"turn/completed","params":{"threadId":native,"turn":turn}}));
    }

    async fn stop(mut self) {
        self.shutdown.send(true).unwrap();
        CodexRuntime::shutdown(self.root.path()).await;
        self.tasks.shutdown().await;
        self.app.db().close().await;
    }
}

async fn rpc(
    wire: &mut crate::runtime::protocol::Socket,
    method: &str,
    mut params: Value,
) -> Value {
    if (method == "thread/start" || (method == "thread/fork" && params["threadId"].is_null()))
        && params["cwd"].is_null()
    {
        params["cwd"] = json!(
            wire.get_ref()
                .peer_addr()
                .unwrap()
                .as_pathname()
                .unwrap()
                .parent()
                .unwrap()
        );
    }
    wire.send(Message::text(
        json!({"id":1,"method":method,"params":params}).to_string(),
    ))
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let frame = wire.next().await.unwrap().unwrap();
            if let Message::Text(text) = frame {
                let value: Value = serde_json::from_str(&text).unwrap();
                if value["id"] == 1 && value.get("method").is_none() {
                    return value;
                }
            }
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn cli_start_and_first_input_join_existing_turn_observation() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let response = rpc(&mut cli, "thread/start", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    assert_eq!(count, 0);
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    let session = f.session(native, "busy").await;
    let turn_id: String = sqlx::query_scalar("SELECT turn_id FROM turns WHERE session_id=?")
        .bind(&session)
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while f.app.live_output().snapshot(&session, &turn_id).is_none() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    {
        let threads = f.threads.lock().await;
        threads[native].notify(json!({"method":"item/agentMessage/delta","params":{"threadId":native,"turnId":"turn-0","itemId":"answer","delta":"live from CLI"}}));
    }
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(snapshot) = f.app.live_output().snapshot(&session, &turn_id)
                && snapshot.items
                    == vec![pontia_agent_control::LiveOutputItem::AssistantText {
                        item_id: "answer".into(),
                        text: "live from CLI".into(),
                    }]
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    f.complete(native).await;
    assert_eq!(f.session(native, "idle").await, session);
    conformance::assert_first_ready(&f.app, &session).await;
    conformance::assert_completed_turn_boundaries(&f.app, &session, &turn_id).await;
    let turns: Vec<(String, String)> =
        sqlx::query_as("SELECT state,input_summary FROM turns WHERE session_id=?")
            .bind(&session)
            .fetch_all(&f.app.db())
            .await
            .unwrap();
    assert_eq!(turns, vec![("completed".into(), "from CLI".into())]);
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    assert_eq!(f.session(native, "busy").await, session);
    f.complete(native).await;
    f.session(native, "idle").await;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    assert_eq!(count, 1);
    drop(cli);
    assert_eq!(f.session(native, "exited").await, session);
    f.stop().await;
}

#[tokio::test]
async fn input_adopts_only_its_thread_after_switching_from_an_empty_thread() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let empty = rpc(&mut cli, "thread/start", json!({})).await;
    let empty = empty["result"]["thread"]["id"].as_str().unwrap();
    rpc(&mut cli, "thread/unsubscribe", json!({"threadId":empty})).await;
    let active = rpc(&mut cli, "thread/start", json!({})).await;
    let active = active["result"]["thread"]["id"].as_str().unwrap();
    rpc(&mut cli, "turn/start", json!({"threadId":active})).await;
    f.session(active, "busy").await;
    let native: Vec<String> = sqlx::query_scalar("SELECT client_session_key FROM agent_bindings")
        .fetch_all(&f.app.db())
        .await
        .unwrap();
    assert_eq!(native, [active]);
    f.stop().await;
}

#[tokio::test]
async fn fork_creates_a_distinct_session_and_concurrent_resume_reuses_identity() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let response = rpc(&mut cli, "thread/start", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    let original = f.session(native, "busy").await;
    f.complete(native).await;
    f.session(native, "idle").await;
    let fork = rpc(&mut cli, "thread/fork", json!({"threadId":native})).await;
    let branch = fork["result"]["thread"]["id"].as_str().unwrap();
    let session = f.session(branch, "idle").await;
    assert_ne!(session, original);
    let mut other = f.client().await;
    tokio::join!(
        rpc(&mut cli, "thread/resume", json!({"threadId":branch})),
        rpc(&mut other, "thread/resume", json!({"threadId":branch})),
    );
    // A later input proves both preceding resume receipts were processed.
    rpc(&mut cli, "turn/start", json!({"threadId":branch})).await;
    assert_eq!(f.session(branch, "busy").await, session);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    assert_eq!(count, 2);
    f.stop().await;
}

#[tokio::test]
async fn dashboard_fork_excludes_the_target_and_preserves_running_source() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let response = rpc(&mut cli, "thread/start", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    for _ in 0..2 {
        rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
        f.session(native, "busy").await;
        f.complete(native).await;
        f.session(native, "idle").await;
    }
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    let source = f.session(native, "busy").await;
    f.app
        .mcp_servers()
        .save(
            None,
            serde_json::from_value(json!({
                "name":"fork-server","transport":"stdio","command":"tool",
                "env":{"KEY":{"kind":"secret","value":"fork-private-marker"}}
            }))
            .unwrap(),
        )
        .await
        .unwrap();
    let target: String = sqlx::query_scalar(
        "SELECT turn_id FROM native_turn_bindings WHERE session_id=? AND client_turn_id='turn-1'",
    )
    .bind(&source)
    .fetch_one(&f.app.db())
    .await
    .unwrap();
    let request = || pontia_agent_control::sessions::ForkSessionRequest {
        operation_id: "edit-middle".into(),
        turn_id: target.clone(),
    };
    let result = f
        .app
        .session_commands()
        .fork_session(&source, request())
        .await
        .unwrap();
    let child = result.session_id.unwrap();
    let repeated = f
        .app
        .session_commands()
        .fork_session(&source, request())
        .await
        .unwrap();
    assert_eq!(repeated.session_id.as_deref(), Some(child.as_str()));
    assert_eq!(f.session(native, "busy").await, source);
    let binding = AgentBindingService::new(f.app.db())
        .binding_for_session(&child)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(child, source);
    assert_eq!(
        f.threads.lock().await[&binding.client_session_key].config["mcp_servers"]["fork-server"]["env"]
            ["KEY"],
        "fork-private-marker"
    );
    let metadata = f
        .app
        .queries()
        .session_metadata(&source)
        .await
        .unwrap()
        .unwrap();
    assert!(!metadata.to_string().contains("fork-private-marker"));
    assert_eq!(
        f.threads.lock().await[&binding.client_session_key]
            .turns
            .iter()
            .map(|turn| turn["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["turn-0"]
    );
    let lineage: (String, String, String) = sqlx::query_as("SELECT parent_session_id,forked_from_turn_id,json_extract(metadata,'$.boundary') FROM session_lineage WHERE child_session_id=?")
        .bind(&child).fetch_one(&f.app.db()).await.unwrap();
    assert_eq!(lineage, (source.clone(), target, "before".into()));
    f.app
        .inbox_commands()
        .send(
            &child,
            pontia_agent_control::InputPayload::new("edited prompt").force_queue(),
            pontia_agent_control::SendMode::Queue,
        )
        .await
        .unwrap();
    f.app.inbox_commands().drain_inbox(&child).await.unwrap();
    f.session(&binding.client_session_key, "busy").await;
    f.complete(&binding.client_session_key).await;
    f.session(&binding.client_session_key, "idle").await;
    let inputs: Vec<String> =
        sqlx::query_scalar("SELECT input_summary FROM turns WHERE session_id=? ORDER BY turn_id")
            .bind(&child)
            .fetch_all(&f.app.db())
            .await
            .unwrap();
    assert_eq!(inputs, ["from CLI", "edited prompt"]);
    assert_eq!(f.threads.lock().await.len(), 2);
    f.stop().await;
}

#[tokio::test]
async fn cli_fork_inherits_history_and_resume_keeps_its_boundary() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let response = rpc(&mut cli, "thread/start", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    for _ in 0..2 {
        rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
        f.session(native, "busy").await;
        f.complete(native).await;
        f.session(native, "idle").await;
    }
    let source = f.session(native, "idle").await;
    let fork = rpc(
        &mut cli,
        "thread/fork",
        json!({"threadId":native,"beforeTurnId":"turn-1"}),
    )
    .await;
    let native_child = fork["result"]["thread"]["id"].as_str().unwrap();
    let child = f.session(native_child, "idle").await;
    rpc(&mut cli, "thread/resume", json!({"threadId":native_child})).await;
    rpc(&mut cli, "turn/start", json!({"threadId":native_child})).await;
    f.session(native_child, "busy").await;
    let lineage: (String, String) = sqlx::query_as("SELECT parent_session_id,forked_from_client_node_id FROM session_lineage WHERE child_session_id=?")
        .bind(&child).fetch_one(&f.app.db()).await.unwrap();
    assert_eq!(lineage, (source, "turn-1".into()));
    let turns: Vec<(String, String)> = sqlx::query_as("SELECT b.client_turn_id,t.state FROM native_turn_bindings b JOIN turns t ON b.turn_id=t.turn_id WHERE b.session_id=? ORDER BY t.turn_id")
        .bind(&child).fetch_all(&f.app.db()).await.unwrap();
    assert_eq!(
        turns,
        [
            ("turn-0".into(), "completed".into()),
            ("turn-1".into(), "running".into())
        ]
    );
    f.stop().await;
}

#[tokio::test]
async fn first_turn_fork_is_empty_and_active_turn_is_rejected() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let response = rpc(&mut cli, "thread/start", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    let source = f.session(native, "busy").await;
    let target: String = sqlx::query_scalar("SELECT turn_id FROM turns WHERE session_id=?")
        .bind(&source)
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    let request = || pontia_agent_control::sessions::ForkSessionRequest {
        operation_id: "edit-first".into(),
        turn_id: target.clone(),
    };
    assert!(
        f.app
            .session_commands()
            .fork_session(&source, request())
            .await
            .is_err()
    );
    assert_eq!(f.threads.lock().await.len(), 1);
    f.complete(native).await;
    f.session(native, "idle").await;
    let result = f
        .app
        .session_commands()
        .fork_session(&source, request())
        .await
        .unwrap();
    let child = result.session_id.unwrap();
    let turns: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM turns WHERE session_id=?")
        .bind(&child)
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    assert_eq!(turns, 0);
    assert_eq!(f.threads.lock().await.len(), 2);
    f.stop().await;
}

#[tokio::test]
async fn attachment_retry_reuses_the_confirmed_native_fork_after_command_service_recreation() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let response = rpc(&mut cli, "thread/start", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    let source = f.session(native, "busy").await;
    f.complete(native).await;
    f.session(native, "idle").await;
    let target: String = sqlx::query_scalar("SELECT turn_id FROM turns WHERE session_id=?")
        .bind(&source)
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    let request = || pontia_agent_control::sessions::ForkSessionRequest {
        operation_id: "recover-adoption".into(),
        turn_id: target.clone(),
    };
    f.faults.lock().await.insert("thread/resume".into());
    let partial = f
        .app
        .session_commands()
        .fork_session(&source, request())
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&partial).unwrap()["stage"],
        "session_pending"
    );
    assert!(partial.session_id.is_some());
    assert_eq!(f.threads.lock().await.len(), 2);
    f.faults.lock().await.clear();
    let binding = AgentBindingService::new(f.app.db())
        .binding_for_session(partial.session_id.as_deref().unwrap())
        .await
        .unwrap()
        .unwrap();
    f.threads
        .lock()
        .await
        .get_mut(&binding.client_session_key)
        .unwrap()
        .value["status"]["type"] = json!("notLoaded");
    let restarted = AgentControl::builder(f.app.db(), f.root.path().into())
        .clients(f.app.clients())
        .build();
    let recovered = restarted
        .session_commands()
        .fork_session(&source, request())
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&recovered).unwrap()["stage"],
        "session_created",
        "{}",
        serde_json::to_string(&recovered).unwrap()
    );
    assert_eq!(recovered.session_id, partial.session_id);
    assert_eq!(f.threads.lock().await.len(), 2);
    f.stop().await;
}

#[tokio::test]
async fn native_rejection_and_lost_receipt_do_not_repeat_forks() {
    for (fault, stage, count) in [
        ("thread/fork", "fork_failed", 1),
        ("drop_fork_response", "fork_unconfirmed", 2),
    ] {
        let f = Fixture::new().await;
        let mut cli = f.client().await;
        let response = rpc(&mut cli, "thread/start", json!({})).await;
        let native = response["result"]["thread"]["id"].as_str().unwrap();
        rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
        let source = f.session(native, "busy").await;
        f.complete(native).await;
        f.session(native, "idle").await;
        let target: String = sqlx::query_scalar("SELECT turn_id FROM turns WHERE session_id=?")
            .bind(&source)
            .fetch_one(&f.app.db())
            .await
            .unwrap();
        let request = || pontia_agent_control::sessions::ForkSessionRequest {
            operation_id: "failure".into(),
            turn_id: target.clone(),
        };
        f.faults.lock().await.insert(fault.into());
        let result = f
            .app
            .session_commands()
            .fork_session(&source, request())
            .await
            .unwrap();
        assert_eq!(serde_json::to_value(&result).unwrap()["stage"], stage);
        assert!(result.session_id.is_none());
        f.faults.lock().await.clear();
        let repeated = f
            .app
            .session_commands()
            .fork_session(&source, request())
            .await
            .unwrap();
        assert_eq!(serde_json::to_value(&repeated).unwrap()["stage"], stage);
        assert_eq!(f.threads.lock().await.len(), count);
        let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
            .fetch_one(&f.app.db())
            .await
            .unwrap();
        assert_eq!(sessions, 1);
        f.stop().await;
    }
}

#[tokio::test]
async fn rejected_and_ephemeral_threads_are_not_adopted() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    assert!(
        rpc(&mut cli, "thread/start", json!({"reject":true}))
            .await
            .get("error")
            .is_some()
    );
    rpc(&mut cli, "thread/start", json!({"ephemeral":true})).await;
    let response = rpc(&mut cli, "thread/start", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    f.session(native, "busy").await;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    assert_eq!(count, 1);
    f.stop().await;
}

#[tokio::test]
async fn cli_resume_restores_exited_session_without_changing_turn_history() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let response = rpc(&mut cli, "thread/fork", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    let session = f.session(native, "idle").await;
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    f.session(native, "busy").await;
    f.complete(native).await;
    f.session(native, "idle").await;
    {
        let mut threads = f.threads.lock().await;
        let thread = threads.get_mut(native).unwrap();
        thread.value["status"]["type"] = json!("notLoaded");
        thread.notify(json!({"method":"thread/status/changed","params":{"threadId":native,"status":{"type":"notLoaded"}}}));
    }
    f.app
        .event_ingest_service()
        .report_client_fact(
            &session,
            None,
            pontia_core::domain::EventType::SessionExited,
            json!({"reason":"thread_unloaded"}),
        )
        .await
        .unwrap();
    confirmed_exits().lock().await.insert(session.clone());
    rpc(&mut cli, "thread/resume", json!({"threadId":native})).await;
    assert_eq!(f.session(native, "idle").await, session);
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    f.session(native, "busy").await;
    f.complete(native).await;
    f.session(native, "idle").await;
    let events: Vec<String> = sqlx::query_scalar("SELECT event_type FROM events WHERE session_id=? AND event_type IN ('session.created','session.resuming','turn.completed') ORDER BY rowid")
        .bind(&session).fetch_all(&f.app.db()).await.unwrap();
    assert_eq!(
        events,
        [
            "session.created",
            "turn.completed",
            "session.resuming",
            "turn.completed"
        ]
    );
    f.stop().await;
}

#[tokio::test]
async fn delayed_resume_receipt_does_not_reopen_a_thread_unloaded_again() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let response = rpc(&mut cli, "thread/fork", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    let session = f.session(native, "idle").await;
    f.app
        .event_ingest_service()
        .report_client_fact(
            &session,
            None,
            pontia_core::domain::EventType::SessionExited,
            json!({"reason":"thread_unloaded"}),
        )
        .await
        .unwrap();
    let runtime = CodexRuntime::existing(f.root.path()).await.unwrap();
    let operation = runtime.lock_session(&session).await;
    rpc(&mut cli, "thread/resume", json!({"threadId":native})).await;
    {
        let mut threads = f.threads.lock().await;
        let thread = threads.get_mut(native).unwrap();
        thread.value["status"]["type"] = json!("notLoaded");
        thread.notify(json!({"method":"thread/status/changed","params":{"threadId":native,"status":{"type":"notLoaded"}}}));
    }
    drop(operation);
    // This later receipt is processed after the stale resume on the same proxy connection.
    let next = rpc(&mut cli, "thread/fork", json!({"threadId":native})).await;
    f.session(next["result"]["thread"]["id"].as_str().unwrap(), "idle")
        .await;
    assert_eq!(f.session(native, "exited").await, session);
    let resumed: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM events WHERE session_id=? AND event_type='session.resuming'",
    )
    .bind(&session)
    .fetch_one(&f.app.db())
    .await
    .unwrap();
    assert_eq!(resumed, 0);
    assert_eq!(
        f.threads.lock().await[native].value["status"]["type"],
        "notLoaded"
    );
    f.stop().await;
}

#[tokio::test]
async fn native_start_pins_profile_and_resume_preserves_it_without_profile_queries() {
    let f = Fixture::new().await;
    let default = pontia_agent_control::standalone_session_instructions(f.app.pontia_home());
    let expected = format!("native-user-marker\n\n{default}");
    let mut cli = f.client().await;
    let response = rpc(
        &mut cli,
        "thread/start",
        json!({"developerInstructions":"native-user-marker"}),
    )
    .await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    let session = f.session(native, "busy").await;
    assert_eq!(
        f.threads.lock().await[native].developer_instructions,
        expected
    );
    let binding = crate::instructions::CodexInstructions::new(f.app.store())
        .codex_binding(&session)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(binding.system_prompt.as_deref(), Some(default.as_str()));
    assert_eq!(
        binding.native_developer_instructions.as_deref(),
        Some("native-user-marker")
    );
    f.complete(native).await;
    f.session(native, "idle").await;
    sqlx::query("DROP TABLE agent_profiles")
        .execute(&f.app.db())
        .await
        .unwrap();
    f.threads
        .lock()
        .await
        .get_mut(native)
        .unwrap()
        .developer_instructions = Value::Null;
    let response = rpc(&mut cli, "thread/resume", json!({"threadId":native})).await;
    assert!(response.get("error").is_none(), "{response}");
    assert_eq!(f.session(native, "idle").await, session);
    assert_eq!(
        f.threads.lock().await[native].developer_instructions,
        expected
    );
    f.stop().await;
}

#[tokio::test]
async fn unregistered_and_inactive_threads_stay_native_across_start_resume_and_fork() {
    let f = Fixture::new().await;
    let cwd = f.root.path().join("native-project");
    std::fs::create_dir(&cwd).unwrap();
    for state in [None, Some("archived"), Some("deleted")] {
        if let Some(state) = state {
            pontia_agent_control::workspaces::upsert_canonical_workspace(
                &f.app.db(),
                cwd.to_str().unwrap(),
                None,
            )
            .await
            .unwrap();
            sqlx::query("UPDATE workspaces SET state=? WHERE canonical_path=?")
                .bind(state)
                .bind(cwd.to_str().unwrap())
                .execute(&f.app.db())
                .await
                .unwrap();
        }
        let before: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT workspace_id,state,updated_at FROM workspaces ORDER BY workspace_id",
        )
        .fetch_all(&f.app.db())
        .await
        .unwrap();
        let mut cli = f.client().await;
        let opened = rpc(&mut cli, "thread/start", json!({"cwd":cwd,"developerInstructions":"native only","config":{"model_reasoning_effort":"high"}})).await;
        let native = opened["result"]["thread"]["id"].as_str().unwrap();
        rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
        let resumed = rpc(&mut cli, "thread/resume", json!({"threadId":native})).await;
        assert_eq!(resumed["result"]["thread"]["id"], native);
        let forked = rpc(&mut cli, "thread/fork", json!({"threadId":native})).await;
        let child = forked["result"]["thread"]["id"].as_str().unwrap();
        assert_ne!(child, native);
        {
            let threads = f.threads.lock().await;
            assert_eq!(threads[native].developer_instructions, "native only");
            assert_eq!(
                threads[native].config,
                json!({"model_reasoning_effort":"high"})
            );
            assert!(threads[child].config.is_null());
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
            .fetch_one(&f.app.db())
            .await
            .unwrap();
        assert_eq!(count, 0);
        let after: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT workspace_id,state,updated_at FROM workspaces ORDER BY workspace_id",
        )
        .fetch_all(&f.app.db())
        .await
        .unwrap();
        assert_eq!(after, before);
    }
    f.stop().await;
}

#[tokio::test]
async fn revoked_workspace_cannot_resume_a_previously_adopted_thread() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let opened = rpc(&mut cli, "thread/start", json!({})).await;
    let native = opened["result"]["thread"]["id"].as_str().unwrap();
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    let session = f.session(native, "busy").await;
    f.complete(native).await;
    f.session(native, "idle").await;
    cli.close(None).await.unwrap();
    f.session(native, "exited").await;
    sqlx::query("UPDATE workspaces SET state='deleted'")
        .execute(&f.app.db())
        .await
        .unwrap();
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM session_runtimes")
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    let mut cli = f.client().await;
    rpc(&mut cli, "thread/resume", json!({"threadId":native})).await;
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    assert_eq!(
        f.app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .unwrap()
            .state,
        "exited"
    );
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM session_runtimes")
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    assert_eq!(before, after);
    f.stop().await;
}

#[tokio::test]
async fn failed_workspace_preflight_preserves_native_replies_and_connection() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let opened = rpc(&mut cli, "thread/start", json!({})).await;
    let native = opened["result"]["thread"]["id"].as_str().unwrap();
    // An empty rollout cannot yet be read. Codex must receive and answer the request itself.
    for method in ["thread/resume", "thread/fork"] {
        let response = rpc(&mut cli, method, json!({"threadId":native,"reject":true})).await;
        assert_eq!(response["error"]["code"], -32600);
    }
    assert!(
        rpc(&mut cli, "config/read", json!({}))
            .await
            .get("result")
            .is_some()
    );
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    assert_eq!(count, 0);
    f.stop().await;
}
