use pontia_workflow::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord, WorkflowState};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use pontia_agent_control::CreateSessionRequest;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use pontia_workflow::{SessionCreator, WorkflowScheduler};
use serde_json::json;

#[derive(Clone, Default)]
struct RecordingSessionCreator {
    requests: Arc<Mutex<Vec<CreateSessionRequest>>>,
}

impl SessionCreator for RecordingSessionCreator {
    async fn resolve_profile(
        &self,
        id: &str,
    ) -> pontia_workflow::Result<pontia_workflow::ProfileSessionConfig> {
        assert_eq!(id, "writer");
        Ok(pontia_workflow::ProfileSessionConfig {
            mode: pontia_core::SessionMode::Yolo,
            client_type: "generic".into(),
            model: Some("writer-model".into()),
            reasoning_effort: Some("high".into()),
            metadata: json!({"client_key":"writer"}),
            system_instructions: Some("Write carefully".into()),
        })
    }

    async fn create_session(
        &self,
        request: CreateSessionRequest,
    ) -> pontia_workflow::Result<String> {
        self.requests.lock().expect("requests lock").push(request);
        Ok("session_workflow_1".to_string())
    }
}

async fn test_pool(path: &Path) -> sqlx::SqlitePool {
    let database_url = format!("sqlite://{}", path.display());
    let pool = connect_sqlite(&database_url).await.expect("connect");
    run_migrations(&pool).await.expect("migrate");
    pool
}

#[tokio::test]
async fn start_launches_first_node_with_required_task_completion_instructions() {
    let temp = tempfile::tempdir().expect("tempdir");
    let pool = test_pool(&temp.path().join("workflow.db")).await;
    let repository = WorkflowState::new(
        pool.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), temp.path().into()).build(),
    )
    .await
    .unwrap();
    repository
        .create_workflow(CreateWorkflowRecord {
            initiator_session_id: "origin".into(),
            workflow_id: "wf_start".to_string(),
            title: "Release workflow".to_string(),
            cwd: "/workspace/project".to_string(),
            state: "pending".to_string(),
        })
        .await
        .expect("create workflow");
    repository
        .create_node(CreateWorkflowNodeRecord {
            node_id: "node_writer".to_string(),
            workflow_id: "wf_start".to_string(),
            step_index: 0,
            phase: "Test Phase".to_string(),
            title: "Release writer".to_string(),
            instructions: "Turn the brief into concise release notes.".to_string(),
            execution_profile_id: Some("writer".to_string()),
        })
        .await
        .expect("create node");

    let pontia_home = temp.path().join("pontia-home");
    let sessions = RecordingSessionCreator::default();
    let exits = pontia_agent_control::AgentControl::builder(pool.clone(), pontia_home.clone())
        .build()
        .session_commands();
    let scheduler = WorkflowScheduler::with_services(repository.clone(), sessions.clone(), exits);

    let outcome = scheduler.start("wf_start").await.expect("start workflow");

    assert_eq!(outcome.node_id, "node_writer");
    assert_eq!(outcome.session_id, "session_workflow_1");
    let request = {
        let requests = sessions.requests.lock().expect("requests lock");
        assert_eq!(requests.len(), 1);
        requests[0].clone()
    };
    assert_eq!(request.mode, pontia_core::SessionMode::Yolo);
    assert_eq!(request.client_type, "generic");
    assert_eq!(request.title.as_deref(), Some("Release writer"));
    assert_eq!(request.workspace.as_deref(), Some("/workspace/project"));
    assert_eq!(request.workspace_id, None);
    assert_eq!(
        request.system_instructions.as_deref(),
        Some("Write carefully")
    );
    assert_eq!(request.model.as_deref(), Some("writer-model"));
    assert_eq!(request.reasoning_effort.as_deref(), Some("high"));
    assert_eq!(request.metadata, json!({"client_key":"writer"}));
    assert!(!request.include_standalone_session_instructions);
    assert_eq!(
        request
            .runtime_environment
            .get("PONTIA_WORKFLOW_ID")
            .map(String::as_str),
        Some("wf_start")
    );
    let task = request.initial_task.unwrap().input;
    assert!(task.contains("Turn the brief into concise release notes."));
    assert!(task.contains("pontia workflow block"));
    let workflow = repository
        .get_workflow("wf_start")
        .await
        .expect("load workflow")
        .expect("workflow exists");
    assert_eq!(workflow.state, "running");
    assert!(workflow.started_at.is_some());
    let events = repository
        .list_events("wf_start")
        .await
        .expect("list workflow events");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].event_type, "workflow.started");
    assert_eq!(events[1].event_type, "workflow.node_activation_requested");
    let node = repository
        .get_node("node_writer")
        .await
        .expect("load node")
        .expect("node exists");
    assert_eq!(node.session_id.as_deref(), Some("session_workflow_1"));
}
