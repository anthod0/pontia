use super::*;
use pontia_storage_sqlite::repositories::session_runtimes::{
    SessionRuntimeRecord, SqliteSessionRuntimeRepository,
};

#[tokio::test]
async fn tui_continuation_recovers_interrupted_session_after_native_reload() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let opened = rpc(&mut cli, "thread/fork", json!({})).await;
    let native = opened["result"]["thread"]["id"].as_str().unwrap();
    let session = f.session(native, "idle").await;
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    f.session(native, "busy").await;
    {
        let mut threads = f.threads.lock().await;
        let thread = threads.get_mut(native).unwrap();
        thread.turns[0]["status"] = json!("interrupted");
        thread.notify(
            json!({"method":"turn/completed","params":{"threadId":native,"turn":thread.turns[0]}}),
        );
    }
    f.session(native, "interrupted").await;
    {
        let mut threads = f.threads.lock().await;
        let thread = threads.get_mut(native).unwrap();
        thread.value["status"]["type"] = json!("notLoaded");
        thread.notify(json!({"method":"thread/status/changed","params":{"threadId":native,"status":{"type":"notLoaded"}}}));
    }
    let runtime = CodexRuntime::existing(f.root.path()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while runtime.subscription(&session).await.is_some() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    // A stale start notification alone must not reload native execution.
    let resumes_before = f
        .calls
        .lock()
        .await
        .iter()
        .filter(|(pontia, method, thread)| *pontia && method == "thread/resume" && thread == native)
        .count();
    f.threads.lock().await[native].notify(
        json!({"method":"turn/started","params":{"threadId":native,"turn":{"id":"turn-0"}}}),
    );
    let barrier = rpc(&mut cli, "thread/fork", json!({})).await;
    f.session(barrier["result"]["thread"]["id"].as_str().unwrap(), "idle")
        .await;
    assert_eq!(f.session(native, "interrupted").await, session);
    assert_eq!(
        f.calls
            .lock()
            .await
            .iter()
            .filter(|(pontia, method, thread)| *pontia
                && method == "thread/resume"
                && thread == native)
            .count(),
        resumes_before
    );

    // Codex can reload execution within the existing TUI connection.
    f.threads.lock().await.get_mut(native).unwrap().value["status"]["type"] = json!("active");
    rpc(&mut cli, "turn/start", json!({"threadId":native})).await;
    assert_eq!(f.session(native, "busy").await, session);
    f.complete(native).await;
    f.session(native, "idle").await;
    let states: Vec<String> =
        sqlx::query_scalar("SELECT state FROM turns WHERE session_id=? ORDER BY turn_id")
            .bind(&session)
            .fetch_all(&f.app.db())
            .await
            .unwrap();
    assert_eq!(states, ["interrupted", "completed"]);
    assert_eq!(f.exit_events(&session).await, 0);
    f.runtimes(&session, 1, 0).await;
    f.stop().await;
}

impl Fixture {
    async fn runtimes(
        &self,
        session: &str,
        running: usize,
        exited: usize,
    ) -> Vec<SessionRuntimeRecord> {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let records = SqliteSessionRuntimeRepository::new(self.app.db())
                    .list(session)
                    .await
                    .unwrap();
                if records
                    .iter()
                    .filter(|record| record.role == "codex_proxy" && record.state == "running")
                    .count()
                    == running
                    && records
                        .iter()
                        .filter(|record| record.role == "codex_proxy" && record.state == "exited")
                        .count()
                        == exited
                {
                    return records;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap()
    }

    async fn exit_events(&self, session: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND event_type='session.exited'",
        )
        .bind(session)
        .fetch_one(&self.app.db())
        .await
        .unwrap()
    }

    async fn management_calls(&self, native: &str) -> Vec<String> {
        self.calls
            .lock()
            .await
            .iter()
            .filter(|(pontia, method, thread)| {
                *pontia
                    && thread == native
                    && matches!(
                        method.as_str(),
                        "thread/unsubscribe"
                            | "turn/interrupt"
                            | "thread/archive"
                            | "thread/unarchive"
                    )
            })
            .map(|(_, method, _)| method.clone())
            .collect()
    }
}

#[tokio::test]
async fn closing_an_empty_tui_does_not_create_a_session() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    rpc(&mut cli, "thread/start", json!({})).await;
    cli.close(None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(_)) = cli.next().await {}
    })
    .await
    .unwrap();
    // A subsequent adoption waits for the close observation to be processed.
    let mut barrier = f.client().await;
    let response = rpc(&mut barrier, "thread/fork", json!({})).await;
    let session = f
        .session(response["result"]["thread"]["id"].as_str().unwrap(), "idle")
        .await;
    f.runtimes(&session, 1, 0).await;
    let sessions: Vec<String> = sqlx::query_scalar("SELECT session_id FROM sessions")
        .fetch_all(&f.app.db())
        .await
        .unwrap();
    assert_eq!(sessions, [session]);
    f.stop().await;
}

#[tokio::test]
async fn last_proxy_unsubscribes_management_without_stopping_native_work() {
    let f = Fixture::new().await;
    let mut first = f.client().await;
    let response = rpc(&mut first, "thread/fork", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    let session = f.session(native, "idle").await;
    let mut second = f.client().await;
    rpc(&mut second, "thread/resume", json!({"threadId":native})).await;
    f.runtimes(&session, 2, 0).await;
    rpc(&mut first, "turn/start", json!({"threadId":native})).await;
    f.session(native, "busy").await;
    rpc(&mut first, "thread/unsubscribe", json!({"threadId":native})).await;
    f.runtimes(&session, 1, 1).await;
    assert!(f.management_calls(native).await.is_empty());
    assert_eq!(f.exit_events(&session).await, 0);
    rpc(
        &mut second,
        "thread/unsubscribe",
        json!({"threadId":native}),
    )
    .await;
    f.session(native, "exited").await;
    f.runtimes(&session, 0, 2).await;
    assert_eq!(f.management_calls(native).await, ["thread/unsubscribe"]);
    assert_eq!(
        f.threads.lock().await[native].turns[0]["status"],
        "inProgress"
    );
    let state: String = sqlx::query_scalar("SELECT state FROM turns WHERE session_id=?")
        .bind(&session)
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    assert_eq!(state, "running");
    rpc(&mut first, "thread/unsubscribe", json!({"threadId":native})).await;
    first.close(None).await.unwrap();
    second.close(None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(_)) = first.next().await {}
        while let Some(Ok(_)) = second.next().await {}
    })
    .await
    .unwrap();
    // Relay completion guarantees both close observations precede this adoption.
    let mut barrier = f.client().await;
    let response = rpc(&mut barrier, "thread/fork", json!({})).await;
    let barrier_session = f
        .session(response["result"]["thread"]["id"].as_str().unwrap(), "idle")
        .await;
    f.runtimes(&barrier_session, 1, 0).await;
    assert_eq!(f.exit_events(&session).await, 1);
    assert_eq!(f.management_calls(native).await, ["thread/unsubscribe"]);
    assert_eq!(f.threads.lock().await[native].subscribers.len(), 0);
    f.stop().await;
}

#[tokio::test]
async fn repeated_resume_reuses_runtime_and_reconnect_gets_a_new_runtime() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let response = rpc(&mut cli, "thread/fork", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    let session = f.session(native, "idle").await;
    let original = f.runtimes(&session, 1, 0).await.remove(0);
    rpc(&mut cli, "thread/resume", json!({"threadId":native})).await;
    rpc(&mut cli, "thread/unsubscribe", json!({"threadId":native})).await;
    f.session(native, "exited").await;
    rpc(&mut cli, "thread/resume", json!({"threadId":native})).await;
    f.session(native, "idle").await;
    let restored = f.runtimes(&session, 1, 0).await.remove(0);
    assert_eq!(original, restored);
    assert!(
        restored.start_command.is_none()
            && restored.tmux_socket_path.is_none()
            && restored.tmux_pane_id.is_none()
    );
    let peer: pontia_runtime::ProcessFingerprint =
        serde_json::from_str(restored.process_fingerprint.as_deref().unwrap()).unwrap();
    assert_eq!(
        Some(peer),
        pontia_runtime::ProcessFingerprint::capture(std::process::id())
    );
    cli.close(None).await.unwrap();
    f.session(native, "exited").await;
    let mut other = f.client().await;
    rpc(&mut other, "thread/resume", json!({"threadId":native})).await;
    assert_eq!(f.session(native, "idle").await, session);
    let records = f.runtimes(&session, 1, 1).await;
    assert_ne!(
        records
            .iter()
            .find(|r| r.state == "running")
            .unwrap()
            .runtime_id,
        original.runtime_id
    );
    f.stop().await;
}

#[tokio::test]
async fn thread_switch_and_normal_close_end_only_the_connections_remaining_associations() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let first = rpc(&mut cli, "thread/start", json!({})).await;
    let a = first["result"]["thread"]["id"].as_str().unwrap();
    rpc(&mut cli, "turn/start", json!({"threadId":a})).await;
    let session_a = f.session(a, "busy").await;
    f.complete(a).await;
    f.session(a, "idle").await;
    let second = rpc(&mut cli, "thread/fork", json!({})).await;
    let b = second["result"]["thread"]["id"].as_str().unwrap();
    let session_b = f.session(b, "idle").await;
    f.runtimes(&session_a, 1, 0).await;
    f.runtimes(&session_b, 1, 0).await;
    rpc(&mut cli, "thread/unsubscribe", json!({"threadId":a})).await;
    f.session(a, "exited").await;
    f.runtimes(&session_a, 0, 1).await;
    f.runtimes(&session_b, 1, 0).await;
    assert!(f.management_calls(b).await.is_empty());
    cli.close(None).await.unwrap();
    f.session(b, "exited").await;
    f.runtimes(&session_b, 0, 1).await;
    assert_eq!(f.exit_events(&session_a).await, 1);
    assert_eq!(f.exit_events(&session_b).await, 1);
    f.stop().await;
}

#[tokio::test]
async fn close_waits_for_queued_registration_and_skips_unadopted_threads() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let response = rpc(&mut cli, "thread/fork", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    let session = f.session(native, "idle").await;
    let runtime = CodexRuntime::existing(f.root.path()).await.unwrap();
    let guard = runtime.lock_session(&session).await;
    let mut second = f.client().await;
    rpc(&mut second, "thread/resume", json!({"threadId":native})).await;
    rpc(&mut second, "thread/start", json!({"ephemeral":true})).await;
    second.close(None).await.unwrap();
    drop(guard);
    f.runtimes(&session, 1, 1).await;
    cli.close(None).await.unwrap();
    f.session(native, "exited").await;
    f.runtimes(&session, 0, 2).await;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM session_runtimes")
        .fetch_one(&f.app.db())
        .await
        .unwrap();
    assert_eq!(count, 2);
    f.stop().await;
}

// Keep a duplicate of the TUI socket in the forwarding child. Terminating just
// the registered PID cannot disconnect this transport or prevent a stale resume.
async fn tui_process(f: &Fixture) -> (tokio::process::Child, crate::runtime::protocol::Socket) {
    let path = f
        .root
        .path()
        .join(pontia_core::ids::new_runtime_id().to_string());
    let listener = UnixListener::bind(&path).unwrap();
    let child = tokio::process::Command::new("python3")
        .arg("-c")
        .arg(
            r#"
import os, select, socket, sys
test = socket.socket(socket.AF_UNIX)
test.connect(sys.argv[1])
proxy = socket.socket(socket.AF_UNIX)
proxy.connect(sys.argv[2])
if os.fork():
    os.wait()
    sys.exit()
while True:
    for source in select.select([test, proxy], [], [])[0]:
        data = source.recv(65536)
        if not data:
            sys.exit()
        (proxy if source == test else test).sendall(data)
"#,
        )
        .arg(path)
        .arg(crate::proxy::socket_path(f.root.path()))
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let wire = tokio::time::timeout(Duration::from_secs(5), async {
        let stream = listener.accept().await.unwrap().0;
        tokio_tungstenite::client_async("ws://localhost/", stream)
            .await
            .unwrap()
            .0
    })
    .await
    .unwrap();
    (child, wire)
}

#[tokio::test]
async fn dashboard_exit_terminates_attached_tuis_and_revokes_their_inherited_connections() {
    let f = Fixture::new().await;
    let (mut first, mut cli) = tui_process(&f).await;
    let response = rpc(&mut cli, "thread/fork", json!({"cwd":f.root.path()})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    let session = f.session(native, "idle").await;
    let (mut second, mut other) = tui_process(&f).await;
    rpc(&mut other, "thread/resume", json!({"threadId":native})).await;
    let records = f.runtimes(&session, 2, 0).await;
    for child in [&first, &second] {
        let process = pontia_runtime::ProcessFingerprint::capture(child.id().unwrap()).unwrap();
        assert!(
            records
                .iter()
                .any(|r| r.process_fingerprint == Some(serde_json::to_string(&process).unwrap()))
        );
    }
    let (mut detached, mut detached_wire) = tui_process(&f).await;
    rpc(
        &mut detached_wire,
        "thread/resume",
        json!({"threadId":native}),
    )
    .await;
    f.runtimes(&session, 3, 0).await;
    rpc(
        &mut detached_wire,
        "thread/unsubscribe",
        json!({"threadId":native}),
    )
    .await;
    f.runtimes(&session, 2, 1).await;
    let runtime = CodexRuntime::existing(f.root.path()).await.unwrap();
    let old_connection = runtime.proxy_peers.attached(&session)[0].close.clone();
    f.app
        .session_commands()
        .terminate_session(&session)
        .await
        .unwrap();
    for child in [&mut first, &mut second] {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(child.wait().await.unwrap().signal(), Some(libc::SIGTERM));
    }
    for wire in [&mut cli, &mut other] {
        let _ = wire
            .send(Message::text(
                json!({"id":2,"method":"thread/resume","params":{"threadId":native}}).to_string(),
            ))
            .await;
        let reply = tokio::time::timeout(Duration::from_secs(2), wire.next())
            .await
            .unwrap();
        assert!(!matches!(reply, Some(Ok(Message::Text(_)))));
    }
    assert!(detached.try_wait().unwrap().is_none());
    f.runtimes(&session, 0, 3).await;
    assert_eq!(f.session(native, "exited").await, session);
    assert_eq!(f.exit_events(&session).await, 1);
    assert_eq!(
        f.management_calls(native).await,
        ["thread/archive", "thread/unarchive"]
    );
    // A delayed receipt from the revoked connection must be discarded even if
    // the native thread is loaded again before the observer reaches the receipt.
    let connection = runtime.connection().await.unwrap();
    let mut unmanaged = crate::runtime::protocol::open(&runtime.socket_path)
        .await
        .unwrap();
    let loaded = rpc(&mut unmanaged, "thread/resume", json!({"threadId":native})).await;
    let (bound, _) = tokio::sync::oneshot::channel();
    let observation = Observation {
        daemon: connection.identity.clone(),
        event: ObservedEvent::ThreadOpened {
            peer: serde_json::from_str(records[0].process_fingerprint.as_deref().unwrap()).unwrap(),
            runtime_id: records[0].runtime_id.clone(),
            operation: crate::proxy::ThreadOperation::Resume,
            result: Box::new(loaded["result"].clone()),
            params: json!({"threadId":native}),
            session_instructions: None,
            reservation: Some(Box::new(crate::proxy::open::Reservation {
                reserved_session_token: None,
                session: session.clone(),
                close: old_connection,
                bound,
            })),
        },
    };
    let service = CodexService::new(f.app.event_ingest_service());
    assert!(matches!(
        observe(&service, f.root.path(), observation).await,
        Err(Error::StateConflict(_))
    ));
    assert_eq!(f.session(native, "exited").await, session);
    let mut fresh = f.client().await;
    rpc(&mut fresh, "thread/resume", json!({"threadId":native})).await;
    assert_eq!(f.session(native, "idle").await, session);
    f.runtimes(&session, 1, 3).await;
    f.stop().await;
}

#[tokio::test]
async fn dashboard_exit_rejects_a_mismatched_tui_fingerprint() {
    let f = Fixture::new().await;
    let (mut child, mut cli) = tui_process(&f).await;
    let response = rpc(&mut cli, "thread/fork", json!({"cwd":f.root.path()})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    let session = f.session(native, "idle").await;
    f.runtimes(&session, 1, 0).await;
    sqlx::query("UPDATE session_runtimes SET process_fingerprint=json_set(process_fingerprint,'$.start_time_seconds',0) WHERE session_id=?")
        .bind(&session).execute(&f.app.db()).await.unwrap();
    assert!(
        f.app
            .session_commands()
            .terminate_session(&session)
            .await
            .is_err()
    );
    assert!(child.try_wait().unwrap().is_none());
    assert!(f.management_calls(native).await.is_empty());
    drop(cli);
    f.stop().await;
}

#[tokio::test]
async fn native_archive_ends_all_proxy_runtimes_and_permits_resubscription() {
    let f = Fixture::new().await;
    let mut cli = f.client().await;
    let response = rpc(&mut cli, "thread/fork", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    let session = f.session(native, "idle").await;
    let mut second = f.client().await;
    rpc(&mut second, "thread/resume", json!({"threadId":native})).await;
    f.runtimes(&session, 2, 0).await;
    rpc(&mut cli, "thread/archive", json!({"threadId":native})).await;
    f.session(native, "exited").await;
    f.runtimes(&session, 0, 2).await;
    assert_eq!(f.exit_events(&session).await, 1);
    assert_eq!(f.management_calls(native).await, ["thread/unsubscribe"]);
    rpc(&mut cli, "thread/unarchive", json!({"threadId":native})).await;
    rpc(&mut cli, "thread/resume", json!({"threadId":native})).await;
    assert_eq!(f.session(native, "idle").await, session);
    f.runtimes(&session, 1, 1).await;
    f.stop().await;
}

#[tokio::test]
async fn concurrent_departures_and_new_subscription_leave_the_new_association_managed() {
    let f = Fixture::new().await;
    let mut first = f.client().await;
    let response = rpc(&mut first, "thread/fork", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    let session = f.session(native, "idle").await;
    let mut second = f.client().await;
    rpc(&mut second, "thread/resume", json!({"threadId":native})).await;
    f.runtimes(&session, 2, 0).await;
    let mut third = f.client().await;
    let runtime = CodexRuntime::existing(f.root.path()).await.unwrap();
    let guard = runtime.lock_session(&session).await;
    tokio::join!(
        rpc(&mut first, "thread/unsubscribe", json!({"threadId":native})),
        rpc(
            &mut second,
            "thread/unsubscribe",
            json!({"threadId":native})
        ),
        rpc(&mut third, "thread/resume", json!({"threadId":native})),
    );
    drop(guard);
    f.runtimes(&session, 1, 2).await;
    assert_eq!(f.session(native, "idle").await, session);
    rpc(&mut third, "turn/start", json!({"threadId":native})).await;
    f.session(native, "busy").await;
    assert_eq!(f.runtimes(&session, 1, 2).await.len(), 3);
    f.stop().await;
}

#[tokio::test]
async fn delayed_archive_notification_does_not_end_a_later_cli_resubscription() {
    let mut f = Fixture::with_observer(false).await;
    let mut cli = f.client().await;
    let response = rpc(&mut cli, "thread/fork", json!({})).await;
    let native = response["result"]["thread"]["id"].as_str().unwrap();
    let session = f.session(native, "idle").await;
    let original = f.runtimes(&session, 1, 0).await.remove(0);
    let runtime = CodexRuntime::existing(f.root.path()).await.unwrap();
    let connection = runtime.connection().await.unwrap();
    let mut events = connection.events.subscribe();
    rpc(&mut cli, "thread/archive", json!({"threadId":native})).await;
    let archived = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let event = events.recv().await.unwrap();
            if event["method"] == "thread/archived" {
                break event;
            }
        }
    })
    .await
    .unwrap();
    rpc(&mut cli, "thread/unarchive", json!({"threadId":native})).await;
    rpc(&mut cli, "thread/resume", json!({"threadId":native})).await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while f.exit_events(&session).await == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(f.session(native, "idle").await, session);
    assert_eq!(f.runtimes(&session, 1, 0).await[0], original);

    let reads_before = f
        .calls
        .lock()
        .await
        .iter()
        .filter(|(_, method, _)| method == "thread/read")
        .count();
    let observer = CodexObserver::new(&f.app, f.root.path().into());
    f.tasks.spawn(observer.run(f.shutdown.subscribe()));
    tokio::time::timeout(Duration::from_secs(5), async {
        while f
            .calls
            .lock()
            .await
            .iter()
            .filter(|(_, method, _)| method == "thread/read")
            .count()
            == reads_before
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    connection.events.send(archived).unwrap();
    f.threads.lock().await[native].notify(json!({"method":"thread/name/updated","params":{"threadId":native,"threadName":"after archive replay"}}));
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let name: Option<String> =
                sqlx::query_scalar("SELECT title FROM sessions WHERE session_id=?")
                    .bind(&session)
                    .fetch_one(&f.app.db())
                    .await
                    .unwrap();
            if name.as_deref() == Some("after archive replay") {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(f.runtimes(&session, 1, 0).await[0], original);
    assert_eq!(f.session(native, "idle").await, session);
    assert_eq!(f.exit_events(&session).await, 1);
    assert_eq!(f.management_calls(native).await, ["thread/unsubscribe"]);
    f.stop().await;
}

#[tokio::test]
async fn managed_unsubscribe_requires_a_matching_confirmed_native_response() {
    for (fault, confirms) in [
        (Some("thread/unsubscribe"), false),
        (Some("unsubscribe_wrong_id"), false),
        (Some("unsubscribe_future_status"), false),
        (None, true),
        (Some("unsubscribe_not_subscribed"), true),
        (Some("unsubscribe_not_loaded"), true),
    ] {
        let f = Fixture::new().await;
        let mut cli = f.client().await;
        let opened = rpc(&mut cli, "thread/fork", json!({})).await;
        let native = opened["result"]["thread"]["id"].as_str().unwrap();
        let session = f.session(native, "idle").await;
        f.runtimes(&session, 1, 0).await;
        if let Some(fault) = fault {
            f.faults.lock().await.insert(fault.into());
        }
        cli.send(Message::text(
            json!({"id":7,"method":"thread/unsubscribe","params":{"threadId":native}}).to_string(),
        ))
        .await
        .unwrap();
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(5), cli.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            let Message::Text(text) = frame else { continue };
            let value: Value = serde_json::from_str(&text).unwrap();
            if value.get("id").is_some() && value.get("method").is_none() {
                assert_eq!(
                    value["id"],
                    if fault == Some("unsubscribe_wrong_id") {
                        json!("unmatched")
                    } else {
                        json!(7)
                    }
                );
                break;
            }
        }
        // A later adoption drains earlier proxy observations before checking their effects.
        let barrier = rpc(&mut cli, "thread/fork", json!({})).await;
        f.session(barrier["result"]["thread"]["id"].as_str().unwrap(), "idle")
            .await;
        f.runtimes(&session, usize::from(!confirms), usize::from(confirms))
            .await;
        assert_eq!(f.exit_events(&session).await, i64::from(confirms));
        f.stop().await;
    }
}
