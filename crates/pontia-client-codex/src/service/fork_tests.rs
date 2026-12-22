use crate::{CodexObserver, runtime::CodexRuntime};
use futures_util::{SinkExt, StreamExt};
use pontia_agent_control::{AgentBindingService, AgentControl, clients::ClientRegistry};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::{
    net::UnixListener,
    sync::{Mutex, mpsc, watch},
    task::JoinSet,
};
use tokio_tungstenite::{accept_async, tungstenite::Message};

struct Thread {
    value: Value,
    materialized: bool,
    config: Value,
    turns: Vec<Value>,
    subscriber: mpsc::UnboundedSender<Value>,
}

impl Thread {
    fn notify(&self, event: Value) {
        let _ = self.subscriber.send(event);
    }
}

struct Fixture {
    app: AgentControl,
    root: tempfile::TempDir,
    threads: Arc<Mutex<HashMap<String, Thread>>>,
    faults: Arc<Mutex<std::collections::HashSet<String>>>,
    tasks: JoinSet<()>,
    shutdown: watch::Sender<bool>,
}

impl Fixture {
    async fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let socket = root.path().join("native.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let threads = Arc::new(Mutex::new(HashMap::<String, Thread>::new()));
        let shared = threads.clone();
        let faults = Arc::new(Mutex::new(std::collections::HashSet::<String>::new()));
        let shared_faults = faults.clone();
        let home = root.path().canonicalize().unwrap();
        let mut tasks = JoinSet::new();
        tasks.spawn(async move {
            let mut peers = JoinSet::new();
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let threads = shared.clone();
                let faults = shared_faults.clone();
                let home = home.clone();
                peers.spawn(async move {
                    let mut wire = accept_async(stream).await.unwrap();
                    let (sender, mut events) = mpsc::unbounded_channel::<Value>();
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
                        let mut threads = threads.lock().await;
                        let response = if faults.lock().await.contains(method) {
                            json!({"id":id,"error":{"code":-32600,"message":"rejected"}})
                        } else if method == "thread/read" && !threads[native].materialized {
                            json!({"id":id,"error":{"code":-32603,"message":"failed to read thread: rollout is empty"}})
                        } else if method == "thread/resume" && !threads[native].materialized {
                            json!({"id":id,"error":{"code":-32600,"message":format!("no rollout found for thread id {native}")}})
                        } else if method == "thread/turns/list" && !threads[native].materialized {
                            json!({"id":id,"error":{"code":-32600,"message":format!("thread {native} is not materialized yet; thread/turns/list is unavailable before first user message")}})
                        } else {
                            let result = match method {
                                "initialize" => {
                                    json!({"userAgent":"codex/test","codexHome":home,"platformFamily":"unix","platformOs":std::env::consts::OS})
                                }
                                "config/read" => json!({"config":{}}),
                                "skills/list" => json!({"data":[{"skills":[{"name":"workspace-skill"}]}]}),
                                "thread/start" | "thread/fork" => {
                                    let inherited = threads.get(native).map(|parent| {
                                        parent.turns.iter().take_while(|turn| params["beforeTurnId"].is_null() || turn["id"] != params["beforeTurnId"]).cloned().collect::<Vec<_>>()
                                    }).unwrap_or_default();
                                    let parent = params["threadId"].clone();
                                    let native = format!("thread-{}", threads.len());
                                    let value = json!({"id":native,"sessionId":"shared-native-root","forkedFromId":parent,"cwd":params["cwd"].as_str().unwrap_or(home.to_str().unwrap()),"ephemeral":params["ephemeral"] == true,"canAcceptDirectInput":true,"status":{"type":"idle"}});
                                    threads.insert(native, Thread {
                                        value: value.clone(), materialized: method == "thread/fork",
                                        config: params["config"].clone(),
                                        turns: inherited, subscriber: sender.clone(),
                                    });
                                    json!({"thread":value,"model":"test-model"})
                                }
                                "thread/read" => json!({"thread":threads[native].value}),
                                "thread/resume" => {
                                    let thread = threads.get_mut(native).unwrap();
                                    thread.value["status"]["type"] = json!("idle");
                                    assert!(params.get("config").is_none(), "attachment must preserve fork configuration");
                                    thread.subscriber = sender.clone();
                                    json!({"thread":thread.value,"model":"test-model"})
                                }
                                "thread/turns/list" => json!({"data":threads[native].turns,"nextCursor":null}),
                                "turn/start" => {
                                    let thread = threads.get_mut(native).unwrap();
                                    thread.materialized = true;
                                    let turn = json!({"id":format!("turn-{}", thread.turns.len()),"status":"inProgress","items":[{"id":"input","type":"userMessage","content":[{"type":"text","text":params.pointer("/input/0/text").and_then(Value::as_str).unwrap()}]}]});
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
        CodexRuntime::install_for_test(root.path(), socket)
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
        tasks.spawn(observer.run(stop));
        Self {
            app,
            root,
            threads,
            faults,
            tasks,
            shutdown,
        }
    }

    async fn start(&self) -> String {
        let request =
            serde_json::from_value(json!({"client_type":"codex","workspace":self.root.path()}))
                .unwrap();
        let created = self
            .app
            .session_commands()
            .create_session(request)
            .await
            .unwrap();
        created.session.session_id
    }

    async fn input(&self, session: &str) {
        self.app
            .inbox_commands()
            .send(
                session,
                pontia_agent_control::InputPayload::new("source input").force_queue(),
                pontia_agent_control::SendMode::Queue,
            )
            .await
            .unwrap();
        self.app
            .inbox_commands()
            .drain_inbox(session)
            .await
            .unwrap();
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

#[tokio::test]
async fn dashboard_fork_excludes_the_target_and_preserves_running_source() {
    let f = Fixture::new().await;
    let source = f.start().await;
    let native = "thread-0";
    for _ in 0..2 {
        f.input(&source).await;
        f.session(native, "busy").await;
        f.complete(native).await;
        f.session(native, "idle").await;
    }
    f.input(&source).await;
    assert_eq!(f.session(native, "busy").await, source);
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
    assert_eq!(inputs, ["source input", "edited prompt"]);
    assert_eq!(f.threads.lock().await.len(), 2);
    f.stop().await;
}

#[tokio::test]
async fn first_turn_fork_is_empty_and_active_turn_is_rejected() {
    let f = Fixture::new().await;
    let source = f.start().await;
    let native = "thread-0";
    f.input(&source).await;
    assert_eq!(f.session(native, "busy").await, source);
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
    let source = f.start().await;
    let native = "thread-0";
    f.input(&source).await;
    assert_eq!(f.session(native, "busy").await, source);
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
        let source = f.start().await;
        let native = "thread-0";
        f.input(&source).await;
        assert_eq!(f.session(native, "busy").await, source);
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
