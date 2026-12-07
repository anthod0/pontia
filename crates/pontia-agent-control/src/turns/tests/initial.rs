use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use serde_json::json;

struct ReadyRuntimeEvent;
impl crate::client_contract::ClientEventInterpreter for ReadyRuntimeEvent {
    fn accompanying_runtime_event(
        &self,
        event: &pontia_core::domain::DomainEvent,
    ) -> pontia_core::Result<Option<pontia_core::domain::DomainEvent>> {
        if event.event_type != pontia_core::domain::EventType::SessionReady {
            return Ok(None);
        }
        let mut runtime = event.clone();
        runtime.event_id = format!("{}:runtime", event.event_id);
        runtime.event_type = pontia_core::domain::EventType::RuntimeReady;
        runtime.payload["role"] = serde_json::json!("generic_control");
        Ok(Some(runtime))
    }
}

#[tokio::test]
async fn initial_input_uses_the_injected_channel_after_ready() {
    let root = tempfile::Builder::new().prefix("pi-").tempdir().unwrap();
    let pool = connect_sqlite(&format!(
        "sqlite://{}",
        root.path().join("test.db").display()
    ))
    .await
    .unwrap();
    run_migrations(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO sessions (session_id,client_type,state) VALUES ('sess_pi','test-channel','starting')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO session_runtimes(session_id, runtime_id, tmux_socket_path, tmux_pane_id, role, state, created_at) VALUES ('sess_pi', 'rtinst_pi', '/unused/tmux', '%1', 'generic_control', 'running', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))"#).execute(&pool).await.unwrap();
    sqlx::query("UPDATE session_runtimes SET state='starting' WHERE session_id='sess_pi'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO agent_bindings (id,session_id,client_type,launch_cwd,client_session_key,metadata) VALUES ('binding_pi','sess_pi','test-channel','/unused','native_pi','{}')").execute(&pool).await.unwrap();
    let channel = crate::clients::testing::channel();
    let state = crate::AgentControl::builder(pool.clone(), root.path().into())
        .clients({
            let mut clients = crate::clients::testing::clients_with_channel(channel.clone());
            let mut registration = clients.get("test-channel").unwrap().clone();
            registration.events = Some(std::sync::Arc::new(ReadyRuntimeEvent));
            clients.register(registration);
            clients
        })
        .build();
    let events = state.event_ingest_service();
    let delivery = state
        .inbox_commands()
        .send(
            "sess_pi",
            crate::InputPayload::from("initial input"),
            crate::SendMode::Queue,
        )
        .await
        .unwrap();
    let crate::SendOutcome::Queued { message_id } = delivery else {
        panic!("input must remain queued until the Session is ready");
    };
    // The client's ready fact commits Session and runtime readiness together.
    events
        .ingest_reported_event(pontia_core::domain::ReportedEvent::new(
            "evt_ready".into(),
            "sess_pi".into(),
            None,
            pontia_core::domain::EventSource::AgentClient,
            "test-channel".into(),
            pontia_core::domain::EventType::SessionReady,
            json!({"runtime_id":"rtinst_pi"}),
        ))
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let delivered = state
                .inbox_commands()
                .get_message("sess_pi", &message_id)
                .await
                .unwrap()
                .is_none();
            if delivered {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(*channel.input.lock().unwrap(), vec!["initial input"]);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM turns")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    assert!(
        state
            .inbox_commands()
            .get_message("sess_pi", &message_id)
            .await
            .unwrap()
            .is_none()
    );
    state.inbox_commands().stop_scheduling().await;
}

struct ProvisioningSession {
    _root: tempfile::TempDir,
    control: crate::AgentControl,
    channel: std::sync::Arc<crate::clients::testing::Channel>,
    session_id: String,
    finish: tokio::sync::oneshot::Sender<pontia_core::Result<()>>,
    creation: tokio::task::JoinHandle<pontia_core::Result<crate::CreatedSession>>,
}

async fn provisioning_session() -> ProvisioningSession {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    pontia_storage_sqlite::repositories::agent_clients::SqliteAgentClientRepository::new(
        pool.clone(),
    )
    .save("generic", "default", true)
    .await
    .unwrap();
    let channel = crate::clients::testing::channel();
    let (finish, result) = tokio::sync::oneshot::channel();
    *channel.provision_result.lock().unwrap() = Some(result);
    let mut registration = crate::client_contract::test_registration();
    registration.session = Some(channel.clone());
    let mut clients = crate::clients::ClientRegistry::default();
    clients.register(registration);
    let control = crate::AgentControl::builder(pool.clone(), root.path().into())
        .managed_private_root(root.path().into())
        .clients(clients)
        .build();
    let request = serde_json::from_value(json!({
        "client_type": "generic",
        "workspace": root.path(),
        "initial_task": {"input": "first task", "metadata": {"source": "test"}}
    }))
    .unwrap();
    let commands = control.session_commands();
    let mut creation = tokio::spawn(async move { commands.create_session(request).await });
    tokio::select! {
        _ = channel.started.notified() => {}
        result = &mut creation => panic!("creation finished before provision: {result:?}"),
    }
    let session_id = sqlx::query_scalar("SELECT session_id FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    ProvisioningSession {
        _root: root,
        control,
        channel,
        session_id,
        finish,
        creation,
    }
}

#[tokio::test]
async fn initial_task_is_visible_during_provision_and_delivered_afterwards() {
    let session = provisioning_session().await;
    let inbox = session.control.inbox_commands();
    let pending = inbox.list_messages(&session.session_id).await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].input, "first task");
    assert_eq!(pending[0].metadata, json!({"source": "test"}));
    assert!(session.channel.input.lock().unwrap().is_empty());

    session.finish.send(Ok(())).unwrap();
    let created = session.creation.await.unwrap().unwrap();
    let turn = created.initial_turn.unwrap();
    assert_eq!(turn.input.summary.as_deref(), Some("first task"));
    let turns = session
        .control
        .session_commands()
        .queries()
        .list_turns(&session.session_id)
        .await
        .unwrap();
    assert_eq!(turns, [turn]);
    assert_eq!(*session.channel.input.lock().unwrap(), ["first task"]);
    assert!(
        inbox
            .list_messages(&session.session_id)
            .await
            .unwrap()
            .is_empty()
    );
    inbox.stop_scheduling().await;
}

#[tokio::test]
async fn failed_provision_discards_the_initial_task() {
    let session = provisioning_session().await;
    session
        .finish
        .send(Err(pontia_core::Error::Domain("launch failed".into())))
        .unwrap();
    assert!(
        matches!(session.creation.await.unwrap(), Err(pontia_core::Error::Domain(message)) if message == "launch failed")
    );
    let inbox = session.control.inbox_commands();
    assert!(
        inbox
            .list_messages(&session.session_id)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(session.channel.input.lock().unwrap().is_empty());
    inbox.stop_scheduling().await;
}
