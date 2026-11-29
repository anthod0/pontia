use crate::models::{WorkflowNodeRow, WorkflowRow};

use super::{WorkflowAgentStatus, derive_status};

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
        derive_status(&workflow("running"), &node(None, false), None, true),
        WorkflowAgentStatus::Pending
    );
    assert_eq!(
        derive_status(
            &workflow("running"),
            &node(Some("s"), false),
            Some("starting"),
            true
        ),
        WorkflowAgentStatus::Starting
    );
    assert_eq!(
        derive_status(
            &workflow("running"),
            &node(Some("s"), false),
            Some("busy"),
            true
        ),
        WorkflowAgentStatus::Running
    );
    assert_eq!(
        derive_status(
            &workflow("paused"),
            &node(Some("s"), false),
            Some("interrupted"),
            true
        ),
        WorkflowAgentStatus::Paused
    );
    assert_eq!(
        derive_status(
            &workflow("paused"),
            &node(Some("s"), true),
            Some("interrupted"),
            true
        ),
        WorkflowAgentStatus::Paused
    );
    assert_eq!(
        derive_status(
            &workflow("running"),
            &node(Some("s"), false),
            Some("idle"),
            true
        ),
        WorkflowAgentStatus::Running
    );
    assert_eq!(
        derive_status(
            &workflow("running"),
            &node(Some("s"), true),
            Some("idle"),
            true
        ),
        WorkflowAgentStatus::Completed
    );
    assert_eq!(
        derive_status(
            &workflow("running"),
            &node(Some("s"), true),
            Some("exited"),
            true
        ),
        WorkflowAgentStatus::Completed
    );
    assert_eq!(
        derive_status(&workflow("failed"), &node(None, false), None, true),
        WorkflowAgentStatus::Failed
    );
    assert_eq!(
        derive_status(
            &workflow("running"),
            &node(Some("missing"), false),
            None,
            true
        ),
        WorkflowAgentStatus::Unknown
    );
}

#[test]
fn missing_bound_session_remains_unknown_even_at_failure_location() {
    assert_eq!(
        derive_status(
            &workflow("failed"),
            &node(Some("missing"), false),
            None,
            true
        ),
        WorkflowAgentStatus::Unknown,
    );
}
