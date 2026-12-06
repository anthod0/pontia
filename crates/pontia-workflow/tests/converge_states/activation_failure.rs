use pontia_core::domain::EventType;
use pontia_workflow::WorkflowScheduler;
use pontia_workflow::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord, WorkflowState};

use crate::{
    fixture::{assert_transition, seed_linear_workflow, test_pool, wait_for_state},
    test_doubles::{SequencedSessionCreator, TestAgentEvents, spawn_coordinator},
};

#[tokio::test]
async fn root_session_creation_failure_stops_the_workflow() {
    let workflow_id = "wf_session_creation";
    let temp = tempfile::tempdir().expect("tempdir");
    let pool = test_pool(&temp.path().join(format!("{workflow_id}.db"))).await;
    let repository = WorkflowState::new(
        pool.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().into()).build(),
    )
    .await
    .unwrap();
    seed_linear_workflow(&repository, workflow_id, false).await;
    let scheduler = WorkflowScheduler::with_services(
        repository.clone(),
        SequencedSessionCreator::new([None]),
        crate::control::commands(&pool, temp.path()),
    );

    let error = scheduler
        .start(workflow_id)
        .await
        .expect_err("activation must fail");
    let failure_message = assert_transition(&repository, workflow_id, "failed")
        .await
        .expect("failure message");
    assert!(
        failure_message.contains("Session creation"),
        "{failure_message}; {error}"
    );
}

#[tokio::test]
async fn downstream_session_creation_failure_stops_the_workflow() {
    let temp = tempfile::tempdir().expect("tempdir");
    let pool = test_pool(&temp.path().join("downstream-failure.db")).await;
    let repository = WorkflowState::new(
        pool.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().into()).build(),
    )
    .await
    .unwrap();
    seed_linear_workflow(&repository, "wf_downstream_failure", true).await;
    let sessions = SequencedSessionCreator::new([Some("session_root"), None]);
    let events = TestAgentEvents::new(pool.clone(), repository.clone());
    let pontia_home = temp.path().join("pontia-home");
    let _coordinator = spawn_coordinator(
        pool.clone(),
        sessions.clone(),
        events.clone(),
        pontia_home.clone(),
    );
    let scheduler = WorkflowScheduler::with_services(
        repository.clone(),
        sessions.clone(),
        crate::control::commands(&pool, temp.path()),
    );
    scheduler
        .start("wf_downstream_failure")
        .await
        .expect("start workflow");
    sqlx::query("UPDATE workflow_nodes SET final_reply='root output', completed_at=CURRENT_TIMESTAMP WHERE node_id='wf_downstream_failure_root'").execute(&pool).await.unwrap();
    events
        .publish("session_root", EventType::SessionExited)
        .await;
    wait_for_state(&repository, "wf_downstream_failure", "failed").await;

    let failure_message = assert_transition(&repository, "wf_downstream_failure", "failed")
        .await
        .expect("failure message");
    assert!(
        failure_message.contains("Session creation"),
        "{failure_message}"
    );
    assert_eq!(
        sessions
            .requests
            .lock()
            .expect("session requests lock")
            .len(),
        2
    );
    assert!(
        repository
            .get_node("wf_downstream_failure_child")
            .await
            .expect("load child")
            .expect("child exists")
            .session_id
            .is_none()
    );
}

#[tokio::test]
async fn partial_root_start_failure_releases_unfinished_activation_claims() {
    let temp = tempfile::tempdir().expect("tempdir");
    let pool = test_pool(&temp.path().join("partial-start.db")).await;
    let repository = WorkflowState::new(
        pool.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().into()).build(),
    )
    .await
    .unwrap();
    repository
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("origin".into()),
                workflow_id: "wf_partial_start".into(),
                title: "Partial start".into(),
                cwd: "/workspace".into(),
                state: "pending".into(),
            },
            ["first", "failing", "unattempted"]
                .into_iter()
                .enumerate()
                .map(|(index, key)| CreateWorkflowNodeRecord {
                    node_id: format!("node_{key}"),
                    workflow_id: "wf_partial_start".into(),
                    node_key: key.into(),
                    depends_on: vec![],
                    step_index: index as i64,
                    phase: "Build".into(),
                    title: key.into(),
                    instructions: "Work".into(),
                    execution_profile_id: Some("writer".into()),
                })
                .collect(),
        )
        .await
        .unwrap();
    let scheduler = WorkflowScheduler::with_services(
        repository.clone(),
        SequencedSessionCreator::new([Some("first_session"), None]),
        crate::control::commands(&pool, temp.path()),
    );

    scheduler.start("wf_partial_start").await.unwrap_err();

    let nodes = repository.list_nodes("wf_partial_start").await.unwrap();
    assert!(nodes.iter().all(|node| !node.activating));
    assert!(nodes[2].session_id.is_none());
}
