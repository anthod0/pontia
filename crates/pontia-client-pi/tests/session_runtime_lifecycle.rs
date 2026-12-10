mod support;
use pontia_agent_control::{
    AgentControl, PontiaEvent, PontiaEventSource, PontiaEventType, ReportedFact,
};
use pontia_core::domain::EventType;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use serde_json::{Value, json};

async fn fixture() -> (AgentControl, tempfile::TempDir) {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite(&format!(
        "sqlite://{}",
        root.path().join("lifecycle.db").display()
    ))
    .await
    .unwrap();
    run_migrations(&pool).await.unwrap();
    let app = AgentControl::builder(pool, root.path().into())
        .clients(support::clients())
        .build();
    app.event_ingest_service()
        .ingest_pontia_event(PontiaEvent::new(
            "session",
            None,
            PontiaEventSource::ExternalApi,
            "pi",
            PontiaEventType::SessionCreated,
            json!({"workspace":root.path()}),
        ))
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET workspace_ref=? WHERE session_id='session'")
        .bind(root.path().display().to_string())
        .execute(&app.db())
        .await
        .unwrap();
    app.event_ingest_service()
        .ingest_pontia_event(PontiaEvent::new(
            "session",
            None,
            PontiaEventSource::ExternalApi,
            "pi",
            PontiaEventType::SessionStarting,
            json!({"runtime_id":"runtime"}),
        ))
        .await
        .unwrap();
    (app, root)
}

async fn states(app: &AgentControl) -> (String, String) {
    sqlx::query_as("SELECT s.state,r.state FROM sessions s JOIN session_runtimes r USING(session_id) WHERE runtime_id='runtime'").fetch_one(&app.db()).await.unwrap()
}

async fn ready(
    app: &AgentControl,
) -> Result<pontia_agent_control::EventIngestResult, pontia_agent_control::EventReportError> {
    app.event_ingest_service()
        .report_fact(ReportedFact {
            session_id: "session".into(),
            turn_id: None,
            report_key: None,
            fact_type: EventType::SessionReady,
            data: json!({"runtime_id":"runtime","client_session_key":"native"}),
        })
        .await
}

#[tokio::test]
async fn lifecycle_reuses_runtime_and_execution_facts_keep_it_running() {
    let (app, _root) = fixture().await;
    let created: String = sqlx::query_scalar("SELECT created_at FROM session_runtimes")
        .fetch_one(&app.db())
        .await
        .unwrap();
    assert_eq!(states(&app).await, ("starting".into(), "starting".into()));
    ready(&app).await.unwrap();
    assert_eq!(states(&app).await, ("idle".into(), "running".into()));
    let started = app
        .event_ingest_service()
        .report_fact(ReportedFact {
            session_id: "session".into(),
            turn_id: None,
            report_key: None,
            fact_type: EventType::TurnStarted,
            data: json!({"runtime_id":"runtime","input_summary":"work"}),
        })
        .await
        .unwrap();
    assert_eq!(states(&app).await, ("busy".into(), "running".into()));
    ready(&app).await.unwrap();
    assert_eq!(states(&app).await, ("busy".into(), "running".into()));
    app.event_ingest_service()
        .report_fact(ReportedFact {
            session_id: "session".into(),
            turn_id: started.turn_id,
            report_key: None,
            fact_type: EventType::TurnInterrupted,
            data: json!({"runtime_id":"runtime"}),
        })
        .await
        .unwrap();
    assert_eq!(states(&app).await, ("interrupted".into(), "running".into()));
    for _ in 0..2 {
        app.event_ingest_service()
            .report_fact(ReportedFact {
                session_id: "session".into(),
                turn_id: None,
                report_key: None,
                fact_type: EventType::SessionExited,
                data: json!({"runtime_id":"runtime","reason":"quit"}),
            })
            .await
            .unwrap();
    }
    assert_eq!(states(&app).await, ("exited".into(), "exited".into()));
    assert_eq!(
        sqlx::query_as::<_, (String, i64)>(
            "SELECT event_type, COUNT(*) FROM events WHERE event_type IN ('session.exited', 'runtime.exited') GROUP BY event_type ORDER BY event_type"
        )
        .fetch_all(&app.db())
        .await
        .unwrap(),
        vec![
            ("runtime.exited".to_string(), 1),
            ("session.exited".to_string(), 1),
        ]
    );
    app.event_ingest_service()
        .ingest_pontia_event(PontiaEvent::new(
            "session",
            None,
            PontiaEventSource::ExternalApi,
            "pi",
            PontiaEventType::SessionResuming,
            json!({"runtime_id":"runtime"}),
        ))
        .await
        .unwrap();
    assert_eq!(states(&app).await, ("starting".into(), "starting".into()));
    ready(&app).await.unwrap();
    assert_eq!(states(&app).await, ("idle".into(), "running".into()));
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT created_at FROM session_runtimes")
            .fetch_one(&app.db())
            .await
            .unwrap(),
        created
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT client_session_key FROM agent_bindings")
            .fetch_one(&app.db())
            .await
            .unwrap(),
        "native"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM session_runtimes")
            .fetch_one(&app.db())
            .await
            .unwrap(),
        1
    );
    let lifecycle_types: Vec<String> = sqlx::query_scalar(
        "SELECT event_type FROM events WHERE event_type IN ('session.starting', 'session.resuming', 'session.ready', 'session.exited', 'runtime.starting', 'runtime.ready', 'runtime.exited') ORDER BY rowid",
    )
    .fetch_all(&app.db())
    .await
    .unwrap();
    assert_eq!(
        lifecycle_types,
        vec![
            "session.starting",
            "runtime.starting",
            "session.ready",
            "runtime.ready",
            "session.ready",
            "runtime.ready",
            "session.exited",
            "runtime.exited",
            "session.resuming",
            "runtime.starting",
            "session.ready",
            "runtime.ready",
        ]
    );
}

#[tokio::test]
async fn ready_rolls_back_both_projections_and_event_when_either_write_fails() {
    for table in ["sessions", "session_runtimes"] {
        let (app, _root) = fixture().await;
        sqlx::raw_sql(&format!("CREATE TRIGGER reject_state BEFORE UPDATE OF state ON {table} BEGIN SELECT RAISE(ABORT, 'injected projection failure'); END")).execute(&app.db()).await.unwrap();
        assert!(ready(&app).await.is_err());
        assert_eq!(states(&app).await, ("starting".into(), "starting".into()));
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM events WHERE event_type IN ('session.ready', 'runtime.ready')"
            )
            .fetch_one(&app.db())
            .await
            .unwrap(),
            0
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM agent_bindings")
                .fetch_one(&app.db())
                .await
                .unwrap(),
            0
        );
        sqlx::raw_sql("DROP TRIGGER reject_state")
            .execute(&app.db())
            .await
            .unwrap();
        ready(&app).await.unwrap();
        assert_eq!(states(&app).await, ("idle".into(), "running".into()));
    }
}

#[tokio::test]
async fn startup_failure_ends_runtime_and_preserves_reason() {
    let (app, _root) = fixture().await;
    app.event_ingest_service().ingest_pontia_event(PontiaEvent::new("session",None,PontiaEventSource::RuntimeManager,"pi",PontiaEventType::SessionError,json!({"runtime_id":"runtime","reason":"startup_failed","failure":{"message":"launcher failed"}}))).await.unwrap();
    assert_eq!(states(&app).await, ("error".into(), "exited".into()));
    let events: Vec<(String, String)> = sqlx::query_as(
        "SELECT event_type, payload FROM events WHERE event_type IN ('session.error', 'runtime.exited') ORDER BY rowid",
    )
    .fetch_all(&app.db())
    .await
    .unwrap();
    assert_eq!(
        events
            .iter()
            .map(|(event_type, _)| event_type.as_str())
            .collect::<Vec<_>>(),
        vec!["session.error", "runtime.exited"]
    );
    for (_, payload) in events {
        assert_eq!(
            serde_json::from_str::<Value>(&payload).unwrap()["reason"],
            "startup_failed"
        );
    }
}

#[tokio::test]
async fn session_query_returns_all_runtimes() {
    let (app, root) = fixture().await;
    let (workspace, _) = pontia_agent_control::workspaces::upsert_canonical_workspace(
        &app.db(),
        root.path().to_str().unwrap(),
        None,
    )
    .await
    .unwrap();
    sqlx::query("UPDATE sessions SET workspace_id=? WHERE session_id='session'")
        .bind(workspace.workspace_id)
        .execute(&app.db())
        .await
        .unwrap();
    sqlx::query("INSERT INTO session_runtimes(runtime_id,session_id,role,state,created_at) VALUES ('another','session','pi_tui','running','2000-01-01T00:00:00Z')").execute(&app.db()).await.unwrap();
    let session = app.queries().get_session("session").await.unwrap().unwrap();
    assert_eq!(session.runtimes.len(), 2);
    assert!(!session.capabilities.manual_compaction);
    assert!(session.capabilities.compaction_events && session.capabilities.compaction_history);
}

#[tokio::test]
async fn startup_timeout_uses_current_start_event_instead_of_runtime_creation() {
    let (app, _root) = fixture().await;
    sqlx::query("UPDATE session_runtimes SET created_at='2000-01-01T00:00:00Z'")
        .execute(&app.db())
        .await
        .unwrap();
    app.runtime_observer()
        .sweep_startup_timeouts()
        .await
        .unwrap();
    assert_eq!(states(&app).await, ("starting".into(), "starting".into()));
    sqlx::query(
        "UPDATE events SET created_at='2000-01-01T00:00:00Z' WHERE event_type='session.starting'",
    )
    .execute(&app.db())
    .await
    .unwrap();
    app.runtime_observer()
        .sweep_startup_timeouts()
        .await
        .unwrap();
    assert_eq!(states(&app).await, ("error".into(), "exited".into()));
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM events WHERE event_type = 'runtime.exited' AND json_extract(payload, '$.reason') = 'startup_timeout'"
        )
        .fetch_one(&app.db())
        .await
        .unwrap(),
        1
    );
}

#[tokio::test]
async fn old_process_observation_cannot_exit_restarted_runtime() {
    let (app, _root) = fixture().await;
    ready(&app).await.unwrap();
    app.event_ingest_service()
        .report_fact(ReportedFact {
            session_id: "session".into(),
            turn_id: None,
            report_key: None,
            fact_type: EventType::SessionExited,
            data: json!({"runtime_id":"runtime","reason":"quit"}),
        })
        .await
        .unwrap();
    app.event_ingest_service()
        .ingest_pontia_event(PontiaEvent::new(
            "session",
            None,
            PontiaEventSource::ExternalApi,
            "pi",
            PontiaEventType::SessionResuming,
            json!({"runtime_id":"runtime"}),
        ))
        .await
        .unwrap();
    assert!(app.event_ingest_service().ingest_runtime_observation_event(PontiaEvent::new("session",None,PontiaEventSource::RuntimeManager,"pi",PontiaEventType::SessionError,json!({"runtime_id":"runtime","process_fingerprint":"old-process","reason":"agent_process_exited"}))).await.is_err());
    assert_eq!(states(&app).await, ("starting".into(), "starting".into()));
}

#[tokio::test]
async fn restart_rejects_active_turn_and_terminal_session_without_changing_runtime() {
    let (app, root) = fixture().await;
    ready(&app).await.unwrap();
    let started = app
        .event_ingest_service()
        .report_fact(ReportedFact {
            session_id: "session".into(),
            turn_id: None,
            report_key: None,
            fact_type: EventType::TurnStarted,
            data: json!({"runtime_id":"runtime"}),
        })
        .await
        .unwrap();
    assert!(matches!(
        app.session_commands()
            .restart_session("session", root.path())
            .await,
        Err(pontia_core::Error::StateConflict(_))
    ));
    assert_eq!(states(&app).await, ("busy".into(), "running".into()));
    assert_eq!(
        app.event_ingest_service()
            .get_turn(&started.turn_id.unwrap())
            .await
            .unwrap()
            .unwrap()
            .state
            .to_string(),
        "running"
    );
    app.event_ingest_service()
        .report_fact(ReportedFact {
            session_id: "session".into(),
            turn_id: None,
            report_key: None,
            fact_type: EventType::SessionExited,
            data: json!({"runtime_id":"runtime","reason":"quit"}),
        })
        .await
        .unwrap();
    assert!(matches!(
        app.session_commands()
            .restart_session("session", root.path())
            .await,
        Err(pontia_core::Error::StateConflict(_))
    ));
    assert_eq!(states(&app).await, ("exited".into(), "exited".into()));
    let (app, root) = fixture().await;
    app.event_ingest_service().ingest_pontia_event(PontiaEvent::new("session",None,PontiaEventSource::RuntimeManager,"pi",PontiaEventType::SessionError,json!({"runtime_id":"runtime","reason":"startup_failed","failure":{"message":"launch failed"}}))).await.unwrap();
    assert!(matches!(
        tokio::time::timeout(
            std::time::Duration::from_secs(1),
            app.session_commands()
                .restart_session("session", root.path())
        )
        .await
        .unwrap(),
        Err(pontia_core::Error::StateConflict(_))
    ));
    assert_eq!(states(&app).await, ("error".into(), "exited".into()));
}

#[tokio::test]
async fn timeout_and_error_exit_terminate_the_recorded_headless_process() {
    use std::time::Duration;
    for timeout in [true, false] {
        let (app, _root) = fixture().await;
        let mut process = tokio::process::Command::new("sleep")
            .arg("30")
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let fingerprint =
            pontia_runtime::ProcessFingerprint::capture(process.id().unwrap()).unwrap();
        sqlx::query("UPDATE session_runtimes SET process_fingerprint=? WHERE runtime_id='runtime'")
            .bind(serde_json::to_string(&fingerprint).unwrap())
            .execute(&app.db())
            .await
            .unwrap();
        if timeout {
            sqlx::query("UPDATE events SET created_at='2000-01-01T00:00:00Z' WHERE event_type='session.starting'")
                .execute(&app.db()).await.unwrap();
            app.runtime_observer()
                .sweep_startup_timeouts()
                .await
                .unwrap();
            assert_eq!(states(&app).await, ("error".into(), "exited".into()));
        } else {
            app.event_ingest_service().ingest_pontia_event(PontiaEvent::new("session",None,PontiaEventSource::RuntimeManager,"pi",PontiaEventType::SessionError,json!({"runtime_id":"runtime","reason":"startup_failed","failure":{"message":"test failure"}}))).await.unwrap();
            app.session_commands()
                .request_exit("session", Some("runtime"))
                .await
                .unwrap();
            assert_eq!(states(&app).await, ("exited".into(), "exited".into()));
        }
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), process.wait())
                .await
                .unwrap()
                .unwrap()
                .signal(),
            Some(15)
        );
    }
}

#[tokio::test]
async fn startup_crash_reports_exit_status_and_stderr_after_grace_period() {
    let (app, root) = fixture().await;
    let mut command = std::process::Command::new("sh");
    command.args(["-c", "echo 'provider unavailable' >&2; exit 23"]);
    let child = pontia_runtime::DiagnosedChild::spawn(
        command,
        std::fs::File::create(root.path().join("stderr.log")).unwrap(),
    )
    .unwrap();
    let process = child.fingerprint.clone().unwrap();
    child.reap();
    sqlx::query("UPDATE session_runtimes SET process_fingerprint=?")
        .bind(serde_json::to_string(&process).unwrap())
        .execute(&app.db())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE events SET created_at='2099-01-01T00:00:00Z' WHERE event_type='session.starting'",
    )
    .execute(&app.db())
    .await
    .unwrap();
    app.runtime_observer()
        .observe_session("session")
        .await
        .unwrap();
    assert_eq!(states(&app).await, ("starting".into(), "starting".into()));
    sqlx::query(
        "UPDATE events SET created_at='2000-01-01T00:00:00Z' WHERE event_type='session.starting'",
    )
    .execute(&app.db())
    .await
    .unwrap();
    app.runtime_observer()
        .sweep_active_processes()
        .await
        .unwrap();
    assert_eq!(states(&app).await, ("error".into(), "exited".into()));
    let payload: String =
        sqlx::query_scalar("SELECT payload FROM events WHERE event_type='session.error'")
            .fetch_one(&app.db())
            .await
            .unwrap();
    let failure = &serde_json::from_str::<Value>(&payload).unwrap()["failure"];
    assert_eq!(failure["category"], "client_process");
    assert_eq!(failure["code"], "exit_code:23");
    assert_eq!(failure["detail"], "provider unavailable\n");
}
