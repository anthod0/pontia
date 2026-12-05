use pontia_workflow::WorkflowRuntime;
use pontia_workflow::repository::WorkflowState;

use crate::{
    fixture::{seed_linear_workflow, test_pool, wait_for_state},
    test_doubles::SequencedSessionCreator,
};

#[tokio::test]
async fn startup_recovers_a_running_workflow_from_persisted_session_exit() {
    let temp = tempfile::tempdir().expect("tempdir");
    let pool = test_pool(&temp.path().join("restart-recovery.db")).await;
    let repository = WorkflowState::new(
        pool.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().into()).build(),
    )
    .await
    .unwrap();
    seed_linear_workflow(&repository, "wf_restart", false).await;
    repository
        .start_workflow("wf_restart")
        .await
        .expect("start workflow");
    repository
        .bind_node_session("wf_restart_root", "session_root")
        .await
        .expect("bind existing Session");
    sqlx::query("UPDATE workflow_nodes SET final_reply='root reply', completed_at=CURRENT_TIMESTAMP WHERE node_id=?")
        .bind("wf_restart_root").execute(&pool).await.unwrap();
    sqlx::query(
        r#"INSERT INTO events
           (event_id, session_id, source, client_type, event_type, occurred_at, payload)
           VALUES ('evt_session_exited', 'session_root', 'agent_client', 'pi',
                   'session.exited', '2026-07-31T00:00:00Z',
                   '{"runtime_id":"runtime_session_root"}')"#,
    )
    .execute(&pool)
    .await
    .expect("persist confirmed Session exit");

    let (shutdown, shutdown_rx) = tokio::sync::watch::channel(false);
    let coordinator = WorkflowRuntime::with_services(
        repository.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().join("pontia-home"))
            .clients(crate::test_doubles::clients())
            .build(),
        SequencedSessionCreator::new([]),
    );
    let task = tokio::spawn(coordinator.run(shutdown_rx));

    wait_for_state(&repository, "wf_restart", "completed").await;
    shutdown.send(true).expect("signal shutdown");
    task.await.expect("coordinator task").unwrap();
}

#[tokio::test]
async fn repeated_reconciliation_activates_a_downstream_node_once() {
    let temp = tempfile::tempdir().expect("tempdir");
    let pool = test_pool(&temp.path().join("idempotent-reconciliation.db")).await;
    let repository = WorkflowState::new(
        pool.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().into()).build(),
    )
    .await
    .unwrap();
    seed_linear_workflow(&repository, "wf_repeat", true).await;
    repository
        .start_workflow("wf_repeat")
        .await
        .expect("start workflow");
    repository
        .bind_node_session("wf_repeat_root", "session_root")
        .await
        .expect("bind existing Session");
    sqlx::query("UPDATE workflow_nodes SET final_reply='root reply', completed_at=CURRENT_TIMESTAMP WHERE node_id=?")
        .bind("wf_repeat_root").execute(&pool).await.unwrap();
    sqlx::query(
        r#"INSERT INTO events
           (event_id, session_id, source, client_type, event_type, occurred_at, payload)
           VALUES ('evt_session_exited', 'session_root', 'agent_client', 'pi',
                   'session.exited', '2026-07-31T00:00:00Z', '{}')"#,
    )
    .execute(&pool)
    .await
    .expect("persist confirmed Session exit");
    let sessions = SequencedSessionCreator::new([Some("session_child")]);
    let coordinator = WorkflowRuntime::with_services(
        repository.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().join("pontia-home"))
            .clients(crate::test_doubles::clients())
            .build(),
        sessions.clone(),
    );

    coordinator
        .reconcile("wf_repeat")
        .await
        .expect("first reconciliation");
    coordinator
        .reconcile("wf_repeat")
        .await
        .expect("repeated reconciliation");

    assert_eq!(
        sessions
            .requests
            .lock()
            .expect("Session requests lock")
            .len(),
        1
    );
    assert_eq!(
        repository
            .get_node("wf_repeat_child")
            .await
            .expect("load child")
            .expect("child exists")
            .session_id
            .as_deref(),
        Some("session_child")
    );
}

#[tokio::test]
async fn resume_before_interrupt_confirmation_recovers_after_restart() {
    check_pause_interruption(false).await;
}

#[tokio::test]
async fn resume_after_interrupt_confirmation_continues_once() {
    check_pause_interruption(true).await;
}

async fn check_pause_interruption(confirm_first: bool) {
    use pontia_workflow::{WorkflowAgentStatus, WorkflowControlService, WorkflowQueryService};
    let temp = tempfile::tempdir().unwrap();
    let pool = test_pool(&temp.path().join("pause.db")).await;
    let app = pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().into())
        .clients(crate::test_doubles::clients())
        .build();
    app.inbox_commands().stop_scheduling().await;
    let repository = WorkflowState::new(pool.clone(), &app).await.unwrap();
    seed_linear_workflow(&repository, "wf", true).await;
    repository.start_workflow("wf").await.unwrap();
    repository
        .bind_node_session("wf_root", "root")
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state,current_turn_id) VALUES ('root','pi','busy','t1');
        INSERT INTO turns(turn_id,session_id,state) VALUES ('t1','root','running')")
        .execute(&pool).await.unwrap();
    repository.pause_workflow("wf").await.unwrap();
    let confirm = || async {
        sqlx::raw_sql("UPDATE turns SET state='interrupted' WHERE turn_id='t1';
            UPDATE sessions SET state='interrupted' WHERE session_id='root';
            INSERT INTO events(event_id,session_id,turn_id,source,client_type,event_type,occurred_at)
            VALUES ('ack','root','t1','agent_client','pi','turn.interrupted','2026-01-01')")
            .execute(&pool).await.unwrap();
    };
    if confirm_first {
        confirm().await;
    }
    let outcome = WorkflowControlService::new(repository.clone(), &app)
        .resume("wf")
        .await
        .unwrap();
    assert_eq!(outcome.continue_sent, confirm_first);
    if !confirm_first {
        confirm().await;
    }

    drop(repository);
    drop(app);
    let app = pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().into())
        .clients(crate::test_doubles::clients())
        .build();
    app.inbox_commands().stop_scheduling().await;
    let restarted = WorkflowState::new(pool.clone(), &app).await.unwrap();
    let query = WorkflowQueryService::new(restarted.clone());
    let overview = || async { query.get_workflow("wf").await.unwrap().unwrap() };
    assert_eq!(
        overview().await.nodes[0].status,
        WorkflowAgentStatus::Running
    );
    let coordinator =
        WorkflowRuntime::with_services(restarted, &app, SequencedSessionCreator::new([]));
    let (a, b) = tokio::join!(coordinator.reconcile("wf"), coordinator.reconcile("wf"));
    a.unwrap();
    b.unwrap();
    let queued: Vec<String> =
        sqlx::query_scalar("SELECT input_summary FROM inbox_messages WHERE session_id='root'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(queued, ["continue"]);
    sqlx::query("DELETE FROM inbox_messages WHERE session_id='root'")
        .execute(&pool)
        .await
        .unwrap();
    coordinator.reconcile("wf").await.unwrap();
    assert!(
        app.inbox_commands()
            .list_messages("root")
            .await
            .unwrap()
            .is_empty()
    );

    // A different Turn on the same Session is outside the pause request.
    sqlx::raw_sql(
        "INSERT INTO turns(turn_id,session_id,state) VALUES ('t2','root','interrupted');
        INSERT INTO events(event_id,session_id,turn_id,source,client_type,event_type,occurred_at)
        VALUES ('unexpected','root','t2','agent_client','pi','turn.interrupted','2026-01-01')",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        overview().await.nodes[0].status,
        WorkflowAgentStatus::Failed
    );
    coordinator.reconcile("wf").await.unwrap();
    assert_eq!(overview().await.state, "failed");
}

#[tokio::test]
async fn committed_session_exit_wakes_the_idle_workflow_runtime() {
    let temp = tempfile::tempdir().expect("tempdir");
    let pool = test_pool(&temp.path().join("missed-notification.db")).await;
    let app = pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().into())
        .clients(crate::test_doubles::clients())
        .build();
    let repository = WorkflowState::new(pool.clone(), &app).await.unwrap();
    seed_linear_workflow(&repository, "wf_missed", false).await;
    repository
        .start_workflow("wf_missed")
        .await
        .expect("start workflow");
    repository
        .bind_node_session("wf_missed_root", "session_root")
        .await
        .expect("bind existing Session");
    sqlx::query("UPDATE workflow_nodes SET final_reply='root reply', completed_at=CURRENT_TIMESTAMP WHERE node_id=?")
        .bind("wf_missed_root").execute(&pool).await.unwrap();

    let (shutdown, shutdown_rx) = tokio::sync::watch::channel(false);
    let coordinator =
        WorkflowRuntime::with_services(repository.clone(), &app, SequencedSessionCreator::new([]));
    sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES ('session_root','pi','busy','workflow','node:wf_missed_root')")
        .execute(&pool).await.unwrap();
    coordinator.reconcile("wf_missed").await.unwrap();
    let task = tokio::spawn(coordinator.run(shutdown_rx));
    use pontia_core::domain::{EventSource, EventType, ReportedEvent};
    let ingest = app.event_ingest_service();
    ingest
        .ingest_reported_event(ReportedEvent::new(
            "exited".into(),
            "session_root".into(),
            None,
            EventSource::AgentClient,
            "pi".into(),
            EventType::SessionExited,
            serde_json::json!({"runtime_id":"runtime_session_root"}),
        ))
        .await
        .unwrap();
    wait_for_state(&repository, "wf_missed", "completed").await;
    shutdown.send(true).expect("signal shutdown");
    task.await.expect("coordinator task").unwrap();
}
