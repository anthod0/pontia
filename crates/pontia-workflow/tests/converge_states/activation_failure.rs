use pontia_core::domain::EventType;
use pontia_workflow::WorkflowScheduler;
use pontia_workflow::repository::WorkflowState;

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
    let failure_message = assert_transition(&repository, workflow_id, "failed", "workflow.failed")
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

    let failure_message = assert_transition(
        &repository,
        "wf_downstream_failure",
        "failed",
        "workflow.failed",
    )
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
