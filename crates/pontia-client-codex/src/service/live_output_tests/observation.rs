use super::*;
use crate::runtime::SubscriptionState;

fn unloaded() -> Value {
    json!({"method":"thread/status/changed","params":{"threadId":"thread","status":{"type":"notLoaded"}}})
}

async fn wait_unobserved(fixture: &Fixture) {
    let runtime = CodexRuntime::existing(fixture.root.path()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while runtime.subscription(&fixture.session).await.is_some() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn external_turn_after_interruption_resumes_session_and_live_output() {
    let fixture = Fixture::new(turn(json!([])), Vec::new()).await;
    let previous = fixture.turn_id().await;
    fixture.complete_native("interrupted").await;
    tokio::time::timeout(Duration::from_secs(3), async {
        while fixture.session_state().await != "interrupted" {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    let mut next = turn(json!([]));
    next["id"] = json!("next-turn");
    fixture.server_state.turns.lock().await.push(next.clone());
    fixture
        .notify(json!({"method":"turn/started","params":{"threadId":"thread","turn":next}}))
        .await;
    let snapshot = fixture
        .wait_snapshot(|snapshot| snapshot.identity.turn_id != previous)
        .await;
    assert_eq!(fixture.session_state().await, "busy");
    fixture
        .notify(delta("thread", "next-turn", "answer", json!("continued")))
        .await;
    fixture
        .wait_snapshot(|snapshot| snapshot.items == vec![text("answer", "continued")])
        .await;
    assert_eq!(fixture.turn_state().await, "interrupted");
    next["status"] = json!("completed");
    fixture
        .notify(json!({"method":"turn/completed","params":{"threadId":"thread","turn":next}}))
        .await;
    tokio::time::timeout(Duration::from_secs(3), async {
        while fixture.session_state().await != "idle" {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let session = fixture
        .app
        .queries()
        .get_session(&fixture.session)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        session.current_turn_id.as_deref(),
        Some(snapshot.identity.turn_id.as_str())
    );
    fixture.shutdown().await;
}

#[tokio::test]
async fn quiet_connections_and_missing_subscriptions_do_not_trigger_recovery() {
    let fixture = Fixture::new(turn(json!([])), Vec::new()).await;
    let methods = fixture.server_state.methods.lock().await.clone();
    tokio::time::sleep(Duration::from_millis(2200)).await;
    assert_eq!(*fixture.server_state.methods.lock().await, methods);

    let runtime = CodexRuntime::existing(fixture.root.path()).await.unwrap();
    runtime.clear_subscription(&fixture.session).await;
    tokio::time::sleep(Duration::from_millis(2200)).await;
    assert_eq!(*fixture.server_state.methods.lock().await, methods);
    assert_eq!(runtime.subscription(&fixture.session).await, None);
    fixture.shutdown().await;
}

#[tokio::test]
async fn unload_survives_reconnect_until_explicit_exit_and_resume() {
    let mut fixture = Fixture::new(turn(json!([])), Vec::new()).await;
    fixture.notify(unloaded()).await;
    wait_unobserved(&fixture).await;
    assert!(
        fixture
            .app
            .live_output()
            .subscribe_session(&fixture.session)
            .initial_snapshot
            .is_none()
    );
    let before = fixture
        .server_state
        .methods
        .lock()
        .await
        .iter()
        .filter(|m| *m == "thread/resume")
        .count();
    let runtime = CodexRuntime::install_for_test(fixture.root.path(), fixture.socket.clone())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(2200)).await;
    assert_eq!(runtime.subscription(&fixture.session).await, None);
    assert_eq!(
        fixture
            .server_state
            .methods
            .lock()
            .await
            .iter()
            .filter(|m| *m == "thread/resume")
            .count(),
        before
    );
    let state: String = sqlx::query_scalar("SELECT state FROM turns WHERE turn_id=?")
        .bind(fixture.turn_id().await)
        .fetch_one(&fixture.app.db())
        .await
        .unwrap();
    assert_eq!(state, "running");

    // Restart observation with an empty runtime registry, as on pontiad startup.
    fixture.shutdown.send(true).unwrap();
    fixture.observer.await.unwrap();
    CodexRuntime::shutdown(fixture.root.path()).await;
    let runtime = CodexRuntime::install_for_test(fixture.root.path(), fixture.socket.clone())
        .await
        .unwrap();
    fixture.shutdown.send_replace(false);
    fixture.observer = tokio::spawn(
        CodexObserver::new(&fixture.app, fixture.root.path().into())
            .run(fixture.shutdown.subscribe()),
    );
    tokio::time::sleep(Duration::from_millis(2200)).await;
    assert_eq!(runtime.subscription(&fixture.session).await, None);
    assert_eq!(
        fixture
            .server_state
            .methods
            .lock()
            .await
            .iter()
            .filter(|m| *m == "thread/resume")
            .count(),
        before
    );

    fixture
        .app
        .session_commands()
        .terminate_session(&fixture.session)
        .await
        .unwrap();
    fixture
        .app
        .session_commands()
        .resume_session(&fixture.session, fixture.root.path())
        .await
        .unwrap();
    assert_eq!(
        runtime.subscription(&fixture.session).await,
        Some(SubscriptionState::Available)
    );
    let mut resumed_turn =
        turn(json!([{ "type":"agentMessage", "id":"resumed-item", "text":"resumed output" }]));
    resumed_turn["id"] = json!("resumed-turn");
    fixture
        .server_state
        .turns
        .lock()
        .await
        .push(resumed_turn.clone());
    fixture
        .notify(json!({"method":"turn/started","params":{"threadId":"thread","turn":resumed_turn}}))
        .await;
    fixture
        .wait_snapshot(|snapshot| snapshot.items == vec![text("resumed-item", "resumed output")])
        .await;
    fixture.shutdown().await;
}

#[tokio::test]
async fn lost_unload_notification_during_snapshot_does_not_reload_or_finish_the_turn() {
    let fixture = Fixture::new(turn(json!([])), Vec::new()).await;
    let mut notifications = vec![unloaded()];
    notifications.extend((0..4200).map(|_| delta("thread", "native-turn", "item", json!("stale"))));
    *fixture.server_state.before_snapshot.lock().await = notifications;
    fixture.notify(json!({"method":"turn/started","params":{"threadId":"thread","turn":{"id":"native-turn"}}})).await;
    wait_unobserved(&fixture).await;
    tokio::time::sleep(Duration::from_millis(2200)).await;
    assert_eq!(
        fixture
            .server_state
            .methods
            .lock()
            .await
            .iter()
            .filter(|m| *m == "thread/resume")
            .count(),
        1
    );
    assert!(
        fixture
            .app
            .live_output()
            .subscribe_session(&fixture.session)
            .initial_snapshot
            .is_none()
    );
    let state: String = sqlx::query_scalar("SELECT state FROM turns WHERE turn_id=?")
        .bind(fixture.turn_id().await)
        .fetch_one(&fixture.app.db())
        .await
        .unwrap();
    assert_eq!(state, "running");
    fixture.shutdown().await;
}

#[tokio::test]
async fn reconnect_recovers_offline_completion_without_a_dashboard_subscriber() {
    let fixture = Fixture::new(turn(json!([])), Vec::new()).await;
    let mut completed = turn(json!([]));
    completed["status"] = json!("completed");
    *fixture.server_state.turns.lock().await = vec![completed];
    fixture
        .server_state
        .connections
        .lock()
        .await
        .last()
        .unwrap()
        .send(Command::Disconnect)
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let state: String = sqlx::query_scalar("SELECT state FROM turns WHERE turn_id=?")
                .bind(fixture.turn_id().await)
                .fetch_one(&fixture.app.db())
                .await
                .unwrap();
            if state == "completed" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    fixture.shutdown().await;
}

#[tokio::test]
async fn failed_reconnect_does_not_claim_available_or_retry_on_a_timer() {
    let fixture = Fixture::new(turn(json!([])), Vec::new()).await;
    fixture.server_state.rpc_errors.lock().await.insert(
        "thread/resume".into(),
        json!({"code":-32000,"message":"unavailable"}),
    );
    let runtime = CodexRuntime::install_for_test(fixture.root.path(), fixture.socket.clone())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if fixture
                .server_state
                .methods
                .lock()
                .await
                .iter()
                .filter(|m| *m == "thread/resume")
                .count()
                == 2
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(2200)).await;
    assert_eq!(runtime.subscription(&fixture.session).await, None);
    assert_eq!(
        fixture
            .server_state
            .methods
            .lock()
            .await
            .iter()
            .filter(|m| *m == "thread/resume")
            .count(),
        2
    );
    let state: String = sqlx::query_scalar("SELECT state FROM turns WHERE turn_id=?")
        .bind(fixture.turn_id().await)
        .fetch_one(&fixture.app.db())
        .await
        .unwrap();
    assert_eq!(state, "running");
    fixture.shutdown().await;
}

#[tokio::test]
async fn exit_serializes_with_snapshot_recovery_and_cannot_be_overwritten() {
    let fixture = Fixture::new(turn(json!([])), Vec::new()).await;
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, released) = tokio::sync::oneshot::channel();
    *fixture.server_state.snapshot_gate.lock().await = Some((entered, released));
    fixture.notify(json!({"method":"turn/started","params":{"threadId":"thread","turn":{"id":"native-turn"}}})).await;
    tokio::time::timeout(Duration::from_secs(3), waiting)
        .await
        .unwrap()
        .unwrap();
    let app = fixture.app.clone();
    let session = fixture.session.clone();
    let (started, starting) = tokio::sync::oneshot::channel();
    let mut exit = tokio::spawn(async move {
        let commands = app.session_commands();
        let exit = commands.terminate_session(&session);
        tokio::pin!(exit);
        let mut started = Some(started);
        std::future::poll_fn(|cx| {
            let result = std::future::Future::poll(exit.as_mut(), cx);
            if let Some(started) = started.take() {
                let _ = started.send(());
            }
            result
        })
        .await
    });
    starting.await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut exit)
            .await
            .is_err(),
        "exit must wait for in-flight recovery"
    );
    release.send(()).unwrap();
    exit.await.unwrap().unwrap();
    wait_unobserved(&fixture).await;
    assert_eq!(
        fixture
            .app
            .queries()
            .get_session(&fixture.session)
            .await
            .unwrap()
            .unwrap()
            .state,
        "exited"
    );
    assert!(
        fixture
            .app
            .live_output()
            .subscribe_session(&fixture.session)
            .initial_snapshot
            .is_none()
    );
    assert_eq!(
        fixture
            .server_state
            .methods
            .lock()
            .await
            .iter()
            .filter(|m| *m == "thread/resume")
            .count(),
        1
    );
    fixture.shutdown().await;
}

#[tokio::test]
async fn lag_recovers_completion_before_unload_without_reloading() {
    let fixture = Fixture::new(turn(json!([])), Vec::new()).await;
    let mut completed = turn(json!([]));
    completed["status"] = json!("completed");
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, released) = tokio::sync::oneshot::channel();
    *fixture.server_state.snapshot_gate.lock().await = Some((entered, released));
    let mut notifications = vec![
        json!({"method":"turn/completed","params":{"threadId":"thread","turn":completed}}),
        unloaded(),
    ];
    notifications.extend((0..4200).map(|_| delta("thread", "native-turn", "item", json!("stale"))));
    *fixture.server_state.before_snapshot.lock().await = notifications;
    fixture.notify(json!({"method":"turn/started","params":{"threadId":"thread","turn":{"id":"native-turn"}}})).await;
    waiting.await.unwrap();
    *fixture.server_state.turns.lock().await = vec![completed];
    release.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let state: String = sqlx::query_scalar("SELECT state FROM turns WHERE turn_id=?")
                .bind(fixture.turn_id().await)
                .fetch_one(&fixture.app.db())
                .await
                .unwrap();
            if state == "completed" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    wait_unobserved(&fixture).await;
    assert_eq!(
        fixture
            .server_state
            .methods
            .lock()
            .await
            .iter()
            .filter(|m| *m == "thread/resume")
            .count(),
        1
    );
    assert!(
        fixture
            .app
            .live_output()
            .subscribe_session(&fixture.session)
            .initial_snapshot
            .is_none()
    );
    fixture.shutdown().await;
}

#[tokio::test]
async fn exit_and_resume_with_pending_approval_observes_new_execution() {
    let fixture = Fixture::new(
        turn(json!([{"type":"agentMessage","id":"item","text":"existing"}])),
        Vec::new(),
    )
    .await;
    fixture.notify(json!({"id":"pending","method":"item/commandExecution/requestApproval","params":{"threadId":"thread","command":"echo hello"}})).await;
    tokio::time::timeout(Duration::from_secs(3), async {
        while fixture
            .app
            .interactions()
            .list(
                &fixture.session,
                Some(pontia_agent_control::interactions::InteractionState::Pending),
                1,
                None,
            )
            .await
            .unwrap()
            .interactions
            .is_empty()
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    fixture
        .app
        .session_commands()
        .terminate_session(&fixture.session)
        .await
        .unwrap();
    fixture
        .app
        .session_commands()
        .resume_session(&fixture.session, fixture.root.path())
        .await
        .unwrap();
    let mut resumed_turn =
        turn(json!([{"type":"agentMessage","id":"new-item","text":"new output"}]));
    resumed_turn["id"] = json!("resumed-turn");
    fixture
        .server_state
        .turns
        .lock()
        .await
        .push(resumed_turn.clone());
    fixture
        .notify(json!({"method":"turn/started","params":{"threadId":"thread","turn":resumed_turn}}))
        .await;
    fixture
        .wait_snapshot(|snapshot| snapshot.items == vec![text("new-item", "new output")])
        .await;
    fixture.shutdown().await;
}

#[tokio::test]
async fn unload_during_reconnect_retains_real_terminal_history() {
    let fixture = Fixture::new(turn(json!([])), Vec::new()).await;
    let mut completed = turn(json!([]));
    completed["status"] = json!("completed");
    *fixture.server_state.turns.lock().await = vec![completed];
    *fixture.server_state.before_snapshot.lock().await = vec![unloaded()];
    let runtime = CodexRuntime::install_for_test(fixture.root.path(), fixture.socket.clone())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let state: String = sqlx::query_scalar("SELECT state FROM turns WHERE turn_id=?")
                .bind(fixture.turn_id().await)
                .fetch_one(&fixture.app.db())
                .await
                .unwrap();
            if state == "completed" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    wait_unobserved(&fixture).await;
    assert_eq!(runtime.subscription(&fixture.session).await, None);
    assert!(
        fixture
            .app
            .live_output()
            .subscribe_session(&fixture.session)
            .initial_snapshot
            .is_none()
    );
    fixture.shutdown().await;
}

#[tokio::test]
async fn poison_pill_disconnect_does_not_starve_other_sessions_and_recovers_after_backoff() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let root = tempfile::tempdir().unwrap();
    let socket = root.path().join("app-server.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let codex_home = root.path().canonicalize().unwrap();
    let poison_active = Arc::new(AtomicBool::new(true));
    let server_poison = poison_active.clone();
    let connections = Arc::new(Mutex::new(Vec::<mpsc::UnboundedSender<Command>>::new()));
    let server_connections = connections.clone();
    let resumed_threads = Arc::new(Mutex::new(Vec::<String>::new()));
    let server_resumed = resumed_threads.clone();
    let server_home = codex_home.clone();
    let server = tokio::spawn(async move {
        let mut peers = JoinSet::new();
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let poison_active = server_poison.clone();
            let connections = server_connections.clone();
            let resumed = server_resumed.clone();
            let codex_home = server_home.clone();
            peers.spawn(async move {
                let mut wire = accept_async(stream).await.unwrap();
                let (sender, mut commands) = mpsc::unbounded_channel();
                connections.lock().await.push(sender);
                loop {
                    tokio::select! {
                        command = commands.recv() => match command {
                            Some(Command::Notify(value)) => {
                                if wire.send(Message::Text(value.to_string().into())).await.is_err() {
                                    break;
                                }
                            }
                            _ => break,
                        },
                        frame = wire.next() => {
                            let Some(Ok(Message::Text(frame))) = frame else { break };
                            let request: Value = serde_json::from_str(&frame).unwrap();
                            let Some(id) = request.get("id") else { continue };
                            let method = request["method"].as_str().unwrap();
                            let result = match method {
                                "initialize" => json!({
                                    "userAgent":"codex/dev",
                                    "codexHome":codex_home,
                                    "platformFamily":"unix",
                                    "platformOs":std::env::consts::OS
                                }),
                                "config/read" => json!({"config":{}}),
                                "thread/resume" => {
                                    let thread_id = request["params"]["threadId"].as_str().unwrap().to_owned();
                                    resumed.lock().await.push(thread_id.clone());
                                    if thread_id == "thread-poison" && poison_active.load(Ordering::SeqCst) {
                                        // Simulate a poison-pill disconnect triggered during thread/resume.
                                        break;
                                    }
                                    json!({
                                        "thread":{"id":thread_id,"cwd":codex_home,"canAcceptDirectInput":true,"status":{"type":"active"}},
                                        "model":"test-model"
                                    })
                                }
                                "thread/read" => {
                                    let thread_id = request["params"]["threadId"].as_str().unwrap();
                                    json!({
                                        "thread":{"id":thread_id,"cwd":codex_home,"canAcceptDirectInput":true,"status":{"type":"active"}}
                                    })
                                }
                                "thread/turns/list" => {
                                    let thread_id = request["params"]["threadId"].as_str().unwrap();
                                    let mut initial = turn(json!([]));
                                    initial["id"] = json!(format!("turn-{thread_id}"));
                                    json!({"data":[initial],"nextCursor":null})
                                }
                                other => panic!("unexpected RPC {other}"),
                            };
                            if wire
                                .send(Message::Text(json!({"id":id,"result":result}).to_string().into()))
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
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
        codex_home.to_str().unwrap(),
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
        .clients(clients)
        .build();

    let create_bound = |thread_id: &str| {
        let app = app.clone();
        let workspace = root.path().to_path_buf();
        let thread_id = thread_id.to_owned();
        async move {
            let session = app
                .session_commands()
                .create_session(
                    serde_json::from_value::<CreateSessionRequest>(
                        json!({"client_type":"codex","workspace":workspace}),
                    )
                    .unwrap(),
                )
                .await
                .unwrap()
                .session
                .session_id;
            AgentBindingService::new(app.db())
                .upsert_binding(UpsertAgentBindingRequest {
                    session_id: session.clone(),
                    client_type: "codex".into(),
                    launch_cwd: workspace.display().to_string(),
                    client_session_key: thread_id,
                    client_session_file: None,
                    metadata: json!({}),
                })
                .await
                .unwrap();
            session
        }
    };
    let poison_session = create_bound("thread-poison").await;
    let healthy_session = create_bound("thread-healthy").await;

    let (shutdown, receiver) = watch::channel(false);
    let observer = CodexObserver::new(&app, root.path().into())
        .with_disconnect_backoff(Duration::from_secs(3), Duration::from_secs(10));
    observer.prepare().await.unwrap();
    let observer = tokio::spawn(observer.run(receiver));

    // Even though thread-poison disconnects the initial connection, reconnect backs it off
    // and subscribes thread-healthy without starvation.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(runtime) = CodexRuntime::existing(root.path()).await
                && runtime.subscription(&healthy_session).await
                    == Some(SubscriptionState::Available)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    let runtime = CodexRuntime::existing(root.path()).await.unwrap();
    assert_eq!(runtime.subscription(&poison_session).await, None);
    connections
        .lock()
        .await
        .last()
        .unwrap()
        .send(Command::Notify(delta(
            "thread-healthy",
            "turn-thread-healthy",
            "msg-1",
            json!("healthy live delta"),
        )))
        .unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(snapshot) = app
                .live_output()
                .subscribe_session(&healthy_session)
                .initial_snapshot
                && snapshot.items == vec![text("msg-1", "healthy live delta")]
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    // Once the poison condition clears, the deferred backoff retry recovers the session.
    poison_active.store(false, Ordering::SeqCst);
    tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            if let Some(runtime) = CodexRuntime::existing(root.path()).await
                && runtime.subscription(&poison_session).await == Some(SubscriptionState::Available)
                && runtime.subscription(&healthy_session).await
                    == Some(SubscriptionState::Available)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    assert!(
        resumed_threads
            .lock()
            .await
            .iter()
            .filter(|thread| *thread == "thread-poison")
            .count()
            >= 2
    );

    shutdown.send(true).unwrap();
    observer.await.unwrap();
    app.inbox_commands().stop_scheduling().await;
    CodexRuntime::shutdown(root.path()).await;
    server.abort();
    let _ = server.await;
}
