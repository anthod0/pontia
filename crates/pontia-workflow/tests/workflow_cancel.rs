use pontia_agent_control::{
    AgentControl, client_contract::test_registration, clients::ClientRegistry,
};
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use pontia_workflow::{
    Error, WorkflowControlService,
    repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord, WorkflowState},
};

async fn fixture() -> (
    sqlx::SqlitePool,
    tempfile::TempDir,
    AgentControl,
    WorkflowState,
) {
    let home = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    let mut clients = ClientRegistry::default();
    clients.register(test_registration());
    let control = AgentControl::builder(pool.clone(), home.path().into())
        .clients(clients)
        .build();
    let repository = WorkflowState::new(pool.clone(), &control).await.unwrap();
    (pool, home, control, repository)
}

async fn seed(repository: &WorkflowState, id: &str, state: &str) {
    repository
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: "origin".into(),
                workflow_id: id.into(),
                title: id.into(),
                cwd: "/work".into(),
                state: state.into(),
            },
            vec![CreateWorkflowNodeRecord {
                node_id: format!("node_{id}"),
                workflow_id: id.into(),
                node_key: "work".into(),
                depends_on: vec![],
                step_index: 0,
                phase: "Build".into(),
                title: "Work".into(),
                instructions: "Work".into(),
                execution_profile_id: Some("coder".into()),
            }],
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn cancel_accepts_every_non_final_source_state_and_is_idempotent() {
    let (pool, _home, control, repository) = fixture().await;
    let service = WorkflowControlService::new(repository.clone(), &control);
    for state in ["pending", "running", "paused", "blocked"] {
        let id = format!("wf_{state}");
        seed(&repository, &id, state).await;
        let first = service.cancel(&id).await.unwrap();
        assert_eq!(first.state, "cancelled");
        let persisted = repository.get_workflow(&id).await.unwrap().unwrap();
        assert_eq!(persisted.state, "cancelled");
        assert_eq!(
            persisted.cancelled_at.as_deref(),
            Some(first.cancelled_at.as_str())
        );
        let revisions: (i64, i64) = sqlx::query_as(
            "SELECT report_revision, delivered_report_revision FROM workflows WHERE workflow_id=?",
        )
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(revisions, (1, 0));

        let repeated = service.cancel(&id).await.unwrap();
        assert_eq!(repeated.cancelled_at, first.cancelled_at);
        let report_revision: i64 =
            sqlx::query_scalar("SELECT report_revision FROM workflows WHERE workflow_id=?")
                .bind(&id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(report_revision, 1);
    }
}

#[tokio::test]
async fn cancel_waits_for_claimed_activation_then_exits_every_bound_session_best_effort() {
    let (pool, _home, control, repository) = fixture().await;
    seed(&repository, "wf_activation", "running").await;
    repository
        .claim_node_activation("wf_activation", "node_wf_activation")
        .await
        .unwrap();
    sqlx::query("INSERT INTO sessions(session_id,client_type,state) VALUES ('session_ok','generic','exited')")
        .execute(&pool)
        .await
        .unwrap();
    let service = WorkflowControlService::new(repository.clone(), &control);
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let cancelling = tokio::spawn(async move {
        started_tx.send(()).unwrap();
        service.cancel("wf_activation").await
    });
    started_rx.await.unwrap();
    tokio::task::yield_now().await;
    assert!(!cancelling.is_finished());
    assert_eq!(
        repository
            .get_workflow("wf_activation")
            .await
            .unwrap()
            .unwrap()
            .state,
        "running"
    );
    repository
        .finish_node_activation("node_wf_activation", "session_ok")
        .await
        .unwrap();
    let outcome = cancelling.await.unwrap().unwrap();
    assert_eq!(outcome.exit_requested_session_ids, ["session_ok"]);
    assert!(outcome.exit_request_failed_session_ids.is_empty());

    seed(&repository, "wf_exit_failure", "paused").await;
    repository
        .create_node(CreateWorkflowNodeRecord {
            node_id: "node_wf_exit_failure_second".into(),
            workflow_id: "wf_exit_failure".into(),
            node_key: "second".into(),
            depends_on: vec![],
            step_index: 1,
            phase: "Build".into(),
            title: "Second".into(),
            instructions: "Work".into(),
            execution_profile_id: Some("coder".into()),
        })
        .await
        .unwrap();
    sqlx::query("INSERT INTO sessions(session_id,client_type,state) VALUES ('session_bad','missing-client','idle'), ('session_good','generic','exited')")
        .execute(&pool)
        .await
        .unwrap();
    repository
        .bind_node_session("node_wf_exit_failure", "session_bad")
        .await
        .unwrap();
    repository
        .bind_node_session("node_wf_exit_failure_second", "session_good")
        .await
        .unwrap();
    let outcome = WorkflowControlService::new(repository.clone(), &control)
        .cancel("wf_exit_failure")
        .await
        .unwrap();
    assert_eq!(outcome.exit_requested_session_ids, ["session_good"]);
    assert_eq!(outcome.exit_request_failed_session_ids, ["session_bad"]);
    assert_eq!(
        repository
            .get_workflow("wf_exit_failure")
            .await
            .unwrap()
            .unwrap()
            .state,
        "cancelled"
    );
}

#[tokio::test]
async fn cancel_stops_waiting_when_an_activation_remains_claimed() {
    let (_pool, _home, control, repository) = fixture().await;
    seed(&repository, "wf_stuck_activation", "running").await;
    repository
        .claim_node_activation("wf_stuck_activation", "node_wf_stuck_activation")
        .await
        .unwrap();
    tokio::time::pause();

    let error = WorkflowControlService::new(repository.clone(), &control)
        .cancel("wf_stuck_activation")
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        Error::Pontia(pontia_core::Error::StateConflict(_))
    ));
    assert_eq!(
        repository
            .get_workflow("wf_stuck_activation")
            .await
            .unwrap()
            .unwrap()
            .state,
        "running"
    );
}

#[tokio::test]
async fn cancel_rejects_completed_and_failed_workflows() {
    let (_pool, _home, control, repository) = fixture().await;
    let service = WorkflowControlService::new(repository.clone(), &control);
    for state in ["completed", "failed"] {
        let id = format!("wf_{state}");
        seed(&repository, &id, state).await;
        let error = service.cancel(&id).await.unwrap_err();
        assert!(matches!(
            error,
            Error::Pontia(pontia_core::Error::StateConflict(_))
        ));
        assert_eq!(
            repository.get_workflow(&id).await.unwrap().unwrap().state,
            state
        );
    }
}

#[tokio::test]
async fn cancel_linearizes_with_terminal_pause_and_resume_transitions() {
    let (_pool, _home, control, repository) = fixture().await;

    seed(&repository, "wf_race_complete", "running").await;
    let service = WorkflowControlService::new(repository.clone(), &control);
    let (cancelled, completed) = tokio::join!(
        service.cancel("wf_race_complete"),
        repository.complete_workflow("wf_race_complete")
    );
    assert_ne!(cancelled.is_ok(), completed.is_ok());
    assert_eq!(
        repository
            .get_workflow("wf_race_complete")
            .await
            .unwrap()
            .unwrap()
            .state,
        if cancelled.is_ok() {
            "cancelled"
        } else {
            "completed"
        }
    );

    seed(&repository, "wf_race_fail", "running").await;
    let service = WorkflowControlService::new(repository.clone(), &control);
    let (cancelled, failed) = tokio::join!(
        service.cancel("wf_race_fail"),
        repository.fail_unfinished_workflow_node("wf_race_fail", "node_wf_race_fail", "failed")
    );
    assert_ne!(cancelled.is_ok(), failed.is_ok());
    assert_eq!(
        repository
            .get_workflow("wf_race_fail")
            .await
            .unwrap()
            .unwrap()
            .state,
        if cancelled.is_ok() {
            "cancelled"
        } else {
            "failed"
        }
    );

    seed(&repository, "wf_race_pause", "running").await;
    let service = WorkflowControlService::new(repository.clone(), &control);
    let (cancelled, _paused) = tokio::join!(
        service.cancel("wf_race_pause"),
        repository.pause_workflow("wf_race_pause")
    );
    assert!(cancelled.is_ok());
    assert_eq!(
        repository
            .get_workflow("wf_race_pause")
            .await
            .unwrap()
            .unwrap()
            .state,
        "cancelled"
    );

    seed(&repository, "wf_race_resume", "paused").await;
    let service = WorkflowControlService::new(repository.clone(), &control);
    let (cancelled, _resumed) = tokio::join!(
        service.cancel("wf_race_resume"),
        repository.resume_workflow("wf_race_resume")
    );
    assert!(cancelled.is_ok());
    assert_eq!(
        repository
            .get_workflow("wf_race_resume")
            .await
            .unwrap()
            .unwrap()
            .state,
        "cancelled"
    );
}
