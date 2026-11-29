use crate::models::{WorkflowNodeRow, WorkflowRow};

use super::{WorkflowAgentStatus, derive_status, elapsed_ms};

fn workflow(state: &str) -> WorkflowRow {
    WorkflowRow {
        workflow_id: "wf_test".to_string(),
        title: "Test".to_string(),
        cwd: "/tmp".to_string(),
        state: state.to_string(),
        initiator_session_id: "origin".into(),
        failure_message: None,
        created_at: "2026-08-14T00:00:00Z".to_string(),
        updated_at: "2026-08-14T00:01:00Z".to_string(),
        started_at: Some("2026-08-14T00:00:00Z".to_string()),
        completed_at: None,
        cancelled_at: None,
        definition_revision: 1,
    }
}

fn node(session_id: Option<&str>, completed: bool) -> WorkflowNodeRow {
    WorkflowNodeRow {
        node_id: "node_test".to_string(),
        workflow_id: "wf_test".to_string(),
        node_key: "test".to_string(),
        depends_on: vec![],
        step_index: 0,
        phase: "Test".to_string(),
        title: "Test".to_string(),
        instructions: String::new(),
        execution_profile_id: None,
        session_id: session_id.map(str::to_string),
        final_reply: None,
        blocked_reason: None,
        activating: false,
        failure_message: None,
        completed_at: completed.then(|| "2026-08-14T00:00:30Z".to_string()),
        created_at: "2026-08-14T00:00:00Z".to_string(),
    }
}

#[test]
fn derives_agent_status_from_workflow_facts_and_session_state() {
    assert_eq!(
        derive_status(&workflow("running"), &node(None, false), None),
        WorkflowAgentStatus::Pending
    );
    assert_eq!(
        derive_status(
            &workflow("running"),
            &node(Some("s"), false),
            Some("starting")
        ),
        WorkflowAgentStatus::Starting
    );
    assert_eq!(
        derive_status(&workflow("running"), &node(Some("s"), false), Some("busy")),
        WorkflowAgentStatus::Running
    );
    assert_eq!(
        derive_status(
            &workflow("paused"),
            &node(Some("s"), false),
            Some("interrupted")
        ),
        WorkflowAgentStatus::Paused
    );
    assert_eq!(
        derive_status(
            &workflow("paused"),
            &node(Some("s"), true),
            Some("interrupted")
        ),
        WorkflowAgentStatus::Completed
    );
    assert_eq!(
        derive_status(&workflow("running"), &node(Some("s"), false), Some("idle")),
        WorkflowAgentStatus::Running
    );
    assert_eq!(
        derive_status(&workflow("running"), &node(Some("s"), true), Some("idle")),
        WorkflowAgentStatus::Completed
    );
    assert_eq!(
        derive_status(&workflow("running"), &node(Some("s"), true), Some("exited")),
        WorkflowAgentStatus::Completed
    );
    assert_eq!(
        derive_status(&workflow("failed"), &node(None, false), None),
        WorkflowAgentStatus::Pending
    );
    assert_eq!(
        derive_status(&workflow("cancelled"), &node(None, false), None),
        WorkflowAgentStatus::Cancelled
    );
    assert_eq!(
        derive_status(
            &workflow("cancelled"),
            &node(Some("s"), false),
            Some("idle")
        ),
        WorkflowAgentStatus::Cancelled
    );
    assert_eq!(
        derive_status(&workflow("cancelled"), &node(Some("missing"), false), None),
        WorkflowAgentStatus::Cancelled
    );
    assert_eq!(
        derive_status(&workflow("running"), &node(Some("missing"), false), None),
        WorkflowAgentStatus::Unknown
    );
}

#[test]
fn cancelled_workflow_elapsed_time_stops_at_cancellation() {
    let mut cancelled = workflow("cancelled");
    cancelled.cancelled_at = Some("2026-08-14T00:00:30Z".into());
    cancelled.updated_at = "2026-08-14T00:01:00Z".into();
    assert_eq!(elapsed_ms(&cancelled), 30_000);
}

#[test]
fn missing_bound_session_remains_unknown_even_at_failure_location() {
    assert_eq!(
        derive_status(&workflow("failed"), &node(Some("missing"), false), None),
        WorkflowAgentStatus::Unknown,
    );
}
