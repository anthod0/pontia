use pontia_agent_control::{
    AgentControl, CreateSessionRequest, EventIngestService, PontiaEvent, PontiaEventSource,
    PontiaEventType,
    client_contract::{
        ClientExitMode, ClientExitOutcome, ClientLaunchRequest, ClientOperation, ClientSession,
        ClientSessionDetails, DeliveryError, DeliveryOperation, InputPayload, test_registration,
    },
    clients::ClientRegistry,
    control::InputReceipt,
    runtime::ControlTarget,
};
use pontia_core::{
    Result,
    domain::{EventSource, EventType, ReportedEvent},
};
use pontia_runtime::{GenericRuntimeManager, RuntimeStartRequest, RuntimeStartResult};
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use serde_json::json;
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
};
use tokio::sync::oneshot;

#[derive(Default)]
struct Launcher {
    launches: Mutex<Vec<RuntimeStartRequest>>,
    pause_restart: Mutex<Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>>,
}
impl pontia_agent_control::client_contract::ClientConfiguration for Launcher {
    fn supports_mode(&self, _: &str, _: pontia_core::SessionMode) -> bool {
        true
    }
    fn keys(&self) -> Vec<String> {
        vec!["default".into()]
    }
    fn presentation(&self, _: &str, _: &serde_json::Value) -> (String, String) {
        ("Test".into(), "generic".into())
    }
    fn key(&self, _: &serde_json::Value) -> Result<String> {
        Ok("default".into())
    }
    fn resolve(&self, _: &str) -> Result<serde_json::Value> {
        Ok(json!({}))
    }
}
impl Launcher {
    fn launch(&self, request: ClientLaunchRequest<'_>) -> Result<RuntimeStartResult> {
        self.launches.lock().unwrap().push(request.runtime.clone());
        GenericRuntimeManager.start_in_process(
            request.root,
            request.runtime,
            Default::default(),
            request.restart_count,
        )
    }
}
impl ClientSession for Launcher {
    fn provision<'a>(
        &'a self,
        _events: EventIngestService,
        root: &'a Path,
        request: RuntimeStartRequest,
    ) -> ClientOperation<'a, Option<RuntimeStartResult>> {
        Box::pin(async move {
            self.launch(ClientLaunchRequest {
                root,
                runtime: request,
                restart_count: 0,
                reuse_pane: None,
                native_session_key: None,
                native_session_file: None,
            })
            .map(Some)
        })
    }
    fn resume_with_runtime<'a>(
        &'a self,
        _events: EventIngestService,
        _target: &'a ControlTarget,
        request: ClientLaunchRequest<'a>,
    ) -> ClientOperation<'a, Option<RuntimeStartResult>> {
        Box::pin(async move {
            let pause = self.pause_restart.lock().unwrap().take();
            if let Some((entered, resume)) = pause {
                entered.send(()).unwrap();
                resume.await.unwrap();
            }
            self.launch(request).map(Some)
        })
    }
    fn start_turn<'a>(
        &'a self,
        _events: EventIngestService,
        _target: &'a ControlTarget,
        _payload: &'a InputPayload,
        _turn: Option<&'a str>,
    ) -> DeliveryOperation<'a, InputReceipt> {
        Box::pin(async { Err(DeliveryError::Unsupported("unused".into())) })
    }
    fn exit<'a>(
        &'a self,
        _events: EventIngestService,
        _target: &'a ControlTarget,
        _mode: ClientExitMode,
    ) -> ClientOperation<'a, ClientExitOutcome> {
        Box::pin(async { Ok(ClientExitOutcome::Requested) })
    }
    fn available<'a>(
        &'a self,
        _store: pontia_agent_control::ClientControlStore,
        _session: &'a str,
    ) -> ClientOperation<'a, bool> {
        Box::pin(async { Ok(true) })
    }
    fn details<'a>(
        &'a self,
        _store: pontia_agent_control::ClientControlStore,
        _session: &'a str,
    ) -> ClientOperation<'a, ClientSessionDetails> {
        Box::pin(async { Ok(ClientSessionDetails { data: json!({}) }) })
    }
}
#[tokio::test]
async fn creation_restart_and_recovered_resume_keep_launch_context_out_of_events() {
    check_launch_context(false).await;
}

#[tokio::test]
async fn owned_private_directory_supports_restart_and_resume_but_rejects_fork() {
    check_launch_context(true).await;
}

async fn setup_launcher(
    root: &Path,
    private: bool,
) -> (sqlx::SqlitePool, ClientRegistry, Arc<Launcher>) {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    if !private {
        pontia_agent_control::workspaces::upsert_canonical_workspace(
            &pool,
            root.canonicalize().unwrap().to_str().unwrap(),
            None,
        )
        .await
        .unwrap();
    }
    pontia_storage_sqlite::repositories::agent_clients::SqliteAgentClientRepository::new(
        pool.clone(),
    )
    .save("generic", "default", true)
    .await
    .unwrap();
    let launcher = Arc::new(Launcher::default());
    let mut client = test_registration();
    client.session = Some(launcher.clone());
    client.configuration = Some(launcher.clone());
    let mut clients = ClientRegistry::default();
    clients.register(client);
    (pool, clients, launcher)
}

async fn check_launch_context(private: bool) {
    let root = tempfile::tempdir().unwrap();
    let (pool, clients, launcher) = setup_launcher(root.path(), private).await;
    let mut environment = BTreeMap::from([
        ("CALLER_CONTEXT".to_string(), "context-1".to_string()),
        ("CALLER_EXTENSION".to_string(), "extension-2".to_string()),
        (
            "API_KEY".to_string(),
            "fixture-secret-must-not-leak".to_string(),
        ),
    ]);
    let build = || {
        let builder = AgentControl::builder(pool.clone(), root.path().into());
        let builder = if private {
            builder.managed_private_root(root.path().into())
        } else {
            builder
        };
        builder.clients(clients.clone()).build()
    };
    let control = build();
    let mut notices = control.agent_events().subscribe();
    let directory = if private {
        let path = root.path().join("owned");
        std::fs::create_dir(&path).unwrap();
        path
    } else {
        root.path().to_owned()
    };
    let mut request: CreateSessionRequest = serde_json::from_value(json!({
        "client_type": "generic", "workspace": directory,
        "mode": if private { "bot" } else { "restricted" }
    }))
    .unwrap();
    assert_eq!(request.launch_mode, pontia_core::LaunchMode::Foreground);
    request.launch_mode = pontia_core::LaunchMode::Background;
    request.runtime_environment = environment.clone();
    if private {
        request.ownership = Some(pontia_agent_control::SessionOwnership {
            application_id: "example".into(),
            reference: "task:one".into(),
        });
    }
    let mode = request.mode;
    let outcome = control
        .session_commands()
        .create_session(request)
        .await
        .unwrap();
    let session = outcome.session.session_id.as_str();
    assert_eq!(
        outcome.status,
        pontia_agent_control::SessionCreationStatus::Started
    );
    assert_eq!(outcome.session.workspace_id.is_none(), private);
    if private {
        let fork = control
            .session_commands()
            .fork_session(
                session,
                pontia_agent_control::sessions::ForkSessionRequest {
                    operation_id: "op".into(),
                    turn_id: "turn".into(),
                },
            )
            .await;
        assert!(matches!(fork, Err(pontia_core::Error::StateConflict(_))));
    }
    let created = notices.try_recv().unwrap();
    assert_eq!(created.event_type, PontiaEventType::SessionCreated.into());
    assert_eq!(created.payload["launch_mode"], "background");
    assert!(created.payload.get("runtime_environment").is_none());
    assert!(
        !created
            .payload
            .to_string()
            .contains("fixture-secret-must-not-leak")
    );
    control
        .session_commands()
        .restart_session(session, root.path())
        .await
        .unwrap();
    control
        .event_ingest_service()
        .ingest_pontia_event(PontiaEvent::new(
            session,
            None,
            PontiaEventSource::RuntimeManager,
            "generic",
            PontiaEventType::SessionExited,
            json!({}),
        ))
        .await
        .unwrap();
    let recovered = build();
    recovered
        .session_commands()
        .resume_session(session, root.path())
        .await
        .unwrap();
    let token: String = sqlx::query_scalar("SELECT session_token FROM sessions WHERE session_id=?")
        .bind(session)
        .fetch_one(&recovered.db())
        .await
        .unwrap();
    assert!(token.starts_with("pst_v1_"));
    environment.insert("PONTIA_SESSION_TOKEN".into(), token.clone());
    {
        let launches = launcher.launches.lock().unwrap();
        assert_eq!(launches.len(), 3);
        for launch in launches.iter() {
            assert_eq!(launch.session_id, session);
            assert_eq!(launch.launch_mode, pontia_core::LaunchMode::Background);
            assert_eq!(launch.environment, environment);
            assert_eq!(launch.mode, mode);
            assert_eq!(launch.workspace.as_deref(), directory.to_str());
        }
    }
    let events = recovered
        .event_ingest_service()
        .list_events(session)
        .await
        .unwrap();
    assert!(
        events
            .iter()
            .any(|event| event.event_id == created.event_id)
    );
    for event in events {
        assert!(!event.payload.to_string().contains(&token));
        assert!(event.payload.get("runtime_environment").is_none());
        assert!(
            !event
                .payload
                .to_string()
                .contains("fixture-secret-must-not-leak")
        );
    }
}

#[tokio::test]
async fn restart_allows_unrelated_writes_and_excludes_an_active_turn() {
    let root = tempfile::tempdir().unwrap();
    let (pool, clients, launcher) = setup_launcher(root.path(), false).await;
    let control = AgentControl::builder(pool, root.path().into())
        .clients(clients)
        .build();
    let commands = control.session_commands();
    let session = commands
        .create_session(
            serde_json::from_value(json!({
                "client_type": "generic", "workspace": root.path()
            }))
            .unwrap(),
        )
        .await
        .unwrap()
        .session
        .session_id;
    let (entered, restarting) = oneshot::channel();
    let (resume, paused) = oneshot::channel();
    *launcher.pause_restart.lock().unwrap() = Some((entered, paused));
    let events = control.event_ingest_service();
    let start = ReportedEvent::new(
        "start".into(),
        session.clone(),
        Some("turn".into()),
        EventSource::ExternalApi,
        "generic".into(),
        EventType::TurnStarted,
        json!({}),
    );
    let concurrent_write = async {
        restarting.await.unwrap();
        events
            .ingest_reported_event(ReportedEvent::new(
                "other-created".into(),
                "another-session".into(),
                None,
                EventSource::ExternalApi,
                "generic".into(),
                EventType::SessionCreated,
                json!({}),
            ))
            .await
            .unwrap();
        assert!(matches!(
            events.ingest_reported_event(start.clone()).await,
            Err(pontia_core::Error::StateConflict(_))
        ));
        resume.send(()).unwrap();
    };
    let restart = async {
        let (restart, ()) = tokio::join!(
            commands.restart_session(&session, root.path()),
            concurrent_write
        );
        restart.unwrap();
    };
    tokio::time::timeout(std::time::Duration::from_secs(15), restart)
        .await
        .unwrap();
    events.ingest_reported_event(start).await.unwrap();
    assert!(matches!(
        commands.restart_session(&session, root.path()).await,
        Err(pontia_core::Error::StateConflict(_))
    ));
}

#[test]
fn create_accepts_only_named_session_modes() {
    for mode in ["default", "yolo", "restricted"] {
        let request: CreateSessionRequest =
            serde_json::from_value(json!({"client_type":"generic","mode":mode})).unwrap();
        assert_eq!(serde_json::to_value(request.mode).unwrap(), mode);
    }
    for invalid in [
        json!({"client_type":"generic","mode":"background"}),
        json!({"client_type":"generic","execution_policy":{"yolo":true}}),
    ] {
        assert!(serde_json::from_value::<CreateSessionRequest>(invalid).is_err());
    }
}

#[tokio::test]
async fn unsupported_mode_is_rejected_before_creating_a_session() {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    let mut clients = ClientRegistry::default();
    clients.register(test_registration());
    let app = AgentControl::builder(pool.clone(), root.path().into())
        .clients(clients)
        .build();
    for mode in ["yolo", "restricted"] {
        let request = serde_json::from_value(
            json!({"client_type":"generic", "workspace":root.path(), "mode":mode}),
        )
        .unwrap();
        assert!(matches!(
            app.session_commands().create_session(request).await,
            Err(pontia_core::Error::Unsupported(_))
        ));
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn native_forks_inherit_the_source_mode_after_control_recovery() {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    let app = AgentControl::builder(pool.clone(), root.path().into()).build();
    let mode = json!("restricted");
    for (session, payload) in [
        ("parent", json!({"mode":mode,"launch_mode":"background"})),
        ("legacy", json!({})),
        ("child", json!({})),
        ("grandchild", json!({})),
    ] {
        app.event_ingest_service()
            .ingest_pontia_event(PontiaEvent::new(
                session,
                None,
                PontiaEventSource::RuntimeManager,
                "generic",
                PontiaEventType::SessionCreated,
                payload,
            ))
            .await
            .unwrap();
    }
    for (child, parent) in [("child", "parent"), ("grandchild", "child")] {
        sqlx::query("INSERT INTO session_lineage(child_session_id,parent_session_id,relation_type) VALUES (?,?,'fork')")
            .bind(child).bind(parent).execute(&pool).await.unwrap();
    }
    let recovered = AgentControl::builder(pool, root.path().into()).build();
    assert_eq!(
        recovered
            .queries()
            .session_launch_mode("legacy")
            .await
            .unwrap(),
        pontia_core::LaunchMode::Foreground
    );
    assert_eq!(
        recovered
            .queries()
            .session_launch_mode("grandchild")
            .await
            .unwrap(),
        pontia_core::LaunchMode::Background
    );
    assert_eq!(
        serde_json::to_value(
            recovered
                .queries()
                .session_mode("grandchild")
                .await
                .unwrap()
        )
        .unwrap(),
        mode
    );
}

#[tokio::test]
async fn owned_creation_is_idempotent_and_keeps_the_original_environment() {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite(&format!(
        "sqlite://{}",
        root.path().join("owned.db").display()
    ))
    .await
    .unwrap();
    run_migrations(&pool).await.unwrap();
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
    .save("generic", "default", true)
    .await
    .unwrap();
    let launcher = Arc::new(Launcher::default());
    let mut client = test_registration();
    client.session = Some(launcher.clone());
    let mut clients = ClientRegistry::default();
    clients.register(client);
    let app = AgentControl::builder(pool, root.path().into())
        .clients(clients)
        .build();
    let ownership = pontia_agent_control::SessionOwnership {
        application_id: "example".into(),
        reference: "task:one".into(),
    };
    let mut request: CreateSessionRequest =
        serde_json::from_value(json!({"client_type":"generic","workspace":root.path()})).unwrap();
    request.ownership = Some(ownership.clone());
    request.runtime_environment = BTreeMap::from([("TASK_ID".into(), "one".into())]);
    let service = app.session_commands();
    let (first, second) = tokio::join!(
        service.create_session(request.clone()),
        service.create_session(request)
    );
    let first = first.unwrap();
    let second = second.unwrap();
    assert_eq!(first.session.session_id, second.session.session_id);
    assert_ne!(first.status, second.status);
    assert_eq!(launcher.launches.lock().unwrap().len(), 1);
    assert_eq!(
        app.queries()
            .find_session_by_ownership(&ownership)
            .await
            .unwrap()
            .as_deref(),
        Some(first.session.session_id.as_str())
    );
    assert_eq!(
        app.queries().list_owned_sessions("example").await.unwrap(),
        vec![first.session.session_id.as_str()]
    );
}

#[tokio::test]
async fn bot_creation_requires_ownership_and_a_managed_child_directory() {
    let root = tempfile::tempdir().unwrap();
    let (pool, clients, launcher) = setup_launcher(root.path(), false).await;
    let private = root.path().join("managed");
    let child = private.join("child");
    let nested = child.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    let control = AgentControl::builder(pool, root.path().into())
        .managed_private_root(private)
        .clients(clients)
        .build();
    let mut request: CreateSessionRequest = serde_json::from_value(json!({
        "client_type":"generic", "mode":"bot", "workspace":child
    }))
    .unwrap();
    let commands = control.session_commands();
    assert!(matches!(
        commands.create_session(request.clone()).await,
        Err(pontia_core::Error::Domain(_))
    ));
    request.ownership = Some(pontia_agent_control::SessionOwnership {
        application_id: "example".into(),
        reference: "one".into(),
    });
    request.workspace_id = Some("registered".into());
    request.workspace = None;
    assert!(matches!(
        commands.create_session(request.clone()).await,
        Err(pontia_core::Error::Domain(_))
    ));
    request.workspace_id = None;
    for path in [root.path(), &nested] {
        request.workspace = Some(path.to_str().unwrap().into());
        assert!(matches!(
            commands.create_session(request.clone()).await,
            Err(pontia_core::Error::Domain(_))
        ));
    }
    assert!(launcher.launches.lock().unwrap().is_empty());
}
