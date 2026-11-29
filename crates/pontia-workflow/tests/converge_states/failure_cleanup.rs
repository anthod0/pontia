use pontia_core::domain::EventType;
use pontia_workflow::WorkflowScheduler;
use pontia_workflow::repository::WorkflowState;

use crate::{
    fixture::{assert_transition, seed_linear_workflow, test_pool, wait_for_state},
    test_doubles::{SequencedSessionCreator, TestAgentEvents, spawn_coordinator},
};

#[tokio::test]
async fn terminal_failure_facts_fail_once_and_never_start_a_child() {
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
        seed_linear_workflow(&repository, "wf_failure", true).await;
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
