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
        let mut requests = self.requests.lock().expect("requests lock");
        requests.push(request);
        Ok(format!("session_workflow_{}", requests.len()))
    }
}

#[tokio::test]
async fn start_launches_every_root_node() {
    let temp = tempfile::tempdir().expect("tempdir");
    let pool = test_pool(&temp.path().join("parallel.db")).await;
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
                workflow_id: "wf_parallel".into(),
                title: "Parallel".into(),
                cwd: "/workspace/project".into(),
                state: "pending".into(),
            },
            ["research_api", "research_ui"]
                .into_iter()
                .enumerate()
                .map(|(index, key)| CreateWorkflowNodeRecord {
                    node_id: format!("node_{key}"),
                    workflow_id: "wf_parallel".into(),
                    node_key: key.into(),
                    depends_on: vec![],
                    step_index: index as i64,
                    phase: "Research".into(),
                    title: key.into(),
                    instructions: "Research".into(),
                    execution_profile_id: Some("writer".into()),
                })
                .collect(),
        )
        .await
        .unwrap();
    let sessions = RecordingSessionCreator::default();
    let commands = pontia_agent_control::AgentControl::builder(pool, temp.path().into())
        .build()
        .session_commands();

    let outcome = WorkflowScheduler::with_services(repository, sessions.clone(), commands)
        .start("wf_parallel")
        .await
        .unwrap();

    assert_eq!(
        outcome
            .started_nodes
            .iter()
            .map(|node| node.id.as_str())
            .collect::<Vec<_>>(),
        vec!["research_api", "research_ui"]
    );
    assert_eq!(sessions.requests.lock().unwrap().len(), 2);
}

async fn test_pool(path: &Path) -> sqlx::SqlitePool {
    let database_url = format!("sqlite://{}", path.display());
    let pool = connect_sqlite(&database_url).await.expect("connect");
    run_migrations(&pool).await.expect("migrate");
    pool
}

#[tokio::test]
async fn start_launches_first_node_with_its_profile_and_workflow_context() {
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
            initiator_session_id: Some("origin".into()),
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
            node_key: "writer".to_string(),
            depends_on: vec![],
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

    assert_eq!(outcome.started_nodes.len(), 1);
    assert_eq!(outcome.started_nodes[0].id, "writer");
    assert_eq!(outcome.started_nodes[0].node_id, "node_writer");
    assert_eq!(outcome.started_nodes[0].session_id, "session_workflow_1");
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
    let workflow = repository
        .get_workflow("wf_start")
        .await
        .expect("load workflow")
        .expect("workflow exists");
    assert_eq!(workflow.state, "running");
    assert!(workflow.started_at.is_some());
    let node = repository
        .get_node("node_writer")
        .await
        .expect("load node")
        .expect("node exists");
    assert_eq!(node.session_id.as_deref(), Some("session_workflow_1"));
}
