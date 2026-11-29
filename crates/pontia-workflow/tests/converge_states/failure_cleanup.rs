use pontia_core::domain::EventType;
use pontia_workflow::repository::WorkflowState;
use pontia_workflow::{SubmitWorkflowNodeRequest, WorkflowScheduler};

use crate::{
    fixture::{assert_transition, seed_linear_workflow, test_pool, wait_for_state},
    test_doubles::{SequencedSessionCreator, TestAgentEvents, spawn_coordinator},
};

#[tokio::test]
async fn unsubmitted_failure_facts_fail_once_and_never_start_a_child() {
    for (event_type, expected_message) in [
        (EventType::TurnFailed, "turn.failed"),
        (EventType::TurnInterrupted, "turn.interrupted"),
        (EventType::SessionExited, "session.exited"),
    ] {
        let temp = tempfile::tempdir().expect("tempdir");
        let pool = test_pool(&temp.path().join("failure.db")).await;
        let repository = WorkflowState::new(
            pool.clone(),
            &pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().into()).build(),
        )
        .await
        .unwrap();
        seed_linear_workflow(&repository, "wf_failure", "[]", true).await;
        let sessions = SequencedSessionCreator::new([Some("session_root"), Some("session_child")]);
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
            pontia_home,
        );
        scheduler.start("wf_failure").await.expect("start workflow");

        events.publish("session_root", EventType::TurnStarted).await;
        events.publish("session_root", event_type).await;
        events.publish("session_root", event_type).await;
        wait_for_state(&repository, "wf_failure", "failed").await;

        let report = crate::fixture::wait_for_report(&pool, "wf_failure", "workflow.failed").await;
        assert!(report.contains(expected_message) && report.contains("wf_failure_root"));
        let failure_message =
            assert_transition(&repository, "wf_failure", "failed", "workflow.failed")
                .await
                .expect("failure message");
        assert!(
            failure_message.contains(expected_message),
            "{failure_message}"
        );
        assert_eq!(
            sessions
                .requests
                .lock()
                .expect("session requests lock")
                .len(),
            1
        );
    }
}

#[tokio::test]
async fn submission_binding_failure_fails_without_starting_a_child() {
    let temp = tempfile::tempdir().expect("tempdir");
    let pool = test_pool(&temp.path().join("missing-binding.db")).await;
    let repository = WorkflowState::new(
        pool.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().into()).build(),
    )
    .await
    .unwrap();
    seed_linear_workflow(&repository, "wf_missing_binding", "[]", true).await;
    let sessions = SequencedSessionCreator::new([Some("session_root"), Some("session_child")]);
    let scheduler = WorkflowScheduler::with_services(
        repository.clone(),
        sessions.clone(),
        crate::control::commands(&pool, temp.path()),
        temp.path().join("pontia-home"),
    );
    scheduler
        .start("wf_missing_binding")
        .await
        .expect("start workflow");

    let error = scheduler
        .submit(SubmitWorkflowNodeRequest {
            session_id: "session_root".to_string(),
            runtime_id: Some("runtime_session_root".to_string()),
        })
        .await
        .expect_err("submission without a runtime binding must fail");

    let failure_message = assert_transition(
        &repository,
        "wf_missing_binding",
        "failed",
        "workflow.failed",
    )
    .await
    .expect("failure message");
    assert!(failure_message.contains("runtime binding"), "{error}");
    assert_eq!(sessions.requests.lock().expect("requests lock").len(), 1);
}
