use crate::models::{WorkflowNodeRow, WorkflowRow};

use super::{WorkflowAgentStatus, WorkflowQueryService, elapsed_ms};

fn derive_status(
    workflow: &WorkflowRow,
    node: &WorkflowNodeRow,
    state: Option<&str>,
) -> WorkflowAgentStatus {
    super::derive_status(workflow, node, state, None)
}

fn workflow(state: &str) -> WorkflowRow {
    WorkflowRow {
        workflow_id: "wf_test".to_string(),
        title: "Test".to_string(),
        cwd: "/tmp".to_string(),
        state: state.to_string(),
        initiator_session_id: Some("origin".into()),
        origin_application_id: None,
        origin_ref: None,
        session_mode: None,
        failure_message: None,
        failure: None,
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
        pause_turn_id: None,
        session_id: session_id.map(str::to_string),
        final_reply: None,
        blocked_reason: None,
        activating: false,
        failure_message: None,
        failure: None,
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
            &workflow("blocked"),
            &node(Some("s"), false),
            Some("interrupted")
        ),
        WorkflowAgentStatus::Paused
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

#[tokio::test]
async fn workflow_list_includes_node_statuses() {
    let home = tempfile::tempdir().expect("Pontia home");
    let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
        .await
        .expect("connect database");
    pontia_storage_sqlite::run_migrations(&pool)
        .await
        .expect("run migrations");
    let control =
        pontia_agent_control::AgentControl::builder(pool.clone(), home.path().to_path_buf())
            .build();
    let workflows = crate::WorkflowState::new(pool.clone(), &control)
        .await
        .expect("create workflow state");
    sqlx::raw_sql(
        "INSERT INTO workflows(workflow_id,title,cwd,state,initiator_session_id)
         VALUES ('wf_test','Test','/work','blocked','origin');
         INSERT INTO workflow_nodes
         (node_id,workflow_id,node_key,depends_on,step_index,phase,title,instructions,blocked_reason)
         VALUES ('node_blocked','wf_test','blocked','[]',0,'Build','Build','Work','placeholder');",
    )
    .execute(&pool)
    .await
    .expect("create blocked workflow");
    let workflows = WorkflowQueryService::new(workflows)
        .list_workflows(10, None, None)
        .await
        .expect("list workflows");
    let workflow = workflows.first().expect("workflow summary");
    assert_eq!(workflow.agent_active_count, 1);
    assert_eq!(workflow.node_statuses.len(), 1);
    assert_eq!(workflow.node_statuses[0].id, "blocked");
    assert_eq!(
        workflow.node_statuses[0].status,
        WorkflowAgentStatus::Blocked
    );
}

#[tokio::test]
async fn unfinished_workflow_list_filters_by_target_and_terminal_state() {
    let home = tempfile::tempdir().expect("Pontia home");
    let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
        .await
        .expect("connect database");
    pontia_storage_sqlite::run_migrations(&pool)
        .await
        .expect("run migrations");
    let control =
        pontia_agent_control::AgentControl::builder(pool.clone(), home.path().to_path_buf())
            .build();
    let state = crate::WorkflowState::new(pool.clone(), &control)
        .await
        .expect("create workflow state");
    sqlx::raw_sql(
        "INSERT INTO workflows
             (workflow_id,title,cwd,state,initiator_session_id,target_kind,target_application_id,target_id,created_at)
         VALUES
             ('running','Running','/work','running','old','application','bot','a','2026-11-29T10:00:00Z'),
             ('paused','Paused','/work','paused','older','application','bot','a','2026-11-29T11:00:00Z'),
             ('blocked','Blocked','/work','blocked','retired','application','bot','a','2026-11-29T12:00:00Z'),
             ('completed','Completed','/work','completed','old','application','bot','a','2026-11-29T13:00:00Z'),
             ('failed','Failed','/work','failed','old','application','bot','a','2026-11-29T14:00:00Z'),
             ('cancelled','Cancelled','/work','cancelled','old','application','bot','a','2026-11-29T15:00:00Z'),
             ('legacy','Legacy','/work','running','bot-old','session',NULL,'bot-old','2026-11-29T15:30:00Z'),
             ('foreign','Foreign','/work','running','other','application','bot','b','2026-11-29T16:00:00Z');
         INSERT INTO workflow_nodes(node_id,workflow_id,node_key,depends_on,step_index,phase,title,instructions,blocked_reason)
         VALUES
             ('running-node','running','running','[]',0,'Run','Run','Work',NULL),
             ('paused-node','paused','paused','[]',0,'Pause','Pause','Work',NULL),
             ('blocked-node','blocked','blocked','[]',0,'Block','Block','Work','needs input'),
             ('completed-node','completed','completed','[]',0,'Complete','Complete','Work',NULL),
             ('failed-node','failed','failed','[]',0,'Fail','Fail','Work',NULL),
             ('cancelled-node','cancelled','cancelled','[]',0,'Cancel','Cancel','Work',NULL),
             ('legacy-node','legacy','legacy','[]',0,'Legacy','Legacy','Work',NULL),
             ('foreign-node','foreign','foreign','[]',0,'Other','Other','Work',NULL);",
    )
    .execute(&pool)
    .await
    .expect("seed workflows");

    let target = pontia_core::delivery::DeliveryTarget::Application {
        application_id: "bot".into(),
        target_id: "a".into(),
    };
    let workflows = WorkflowQueryService::new(state)
        .list_unfinished_workflows(20, &target, &["bot-old".into()])
        .await
        .expect("list unfinished workflows");
    assert_eq!(
        workflows
            .iter()
            .map(|workflow| workflow.workflow_id.as_str())
            .collect::<Vec<_>>(),
        ["legacy", "blocked", "paused", "running"]
    );
}

#[tokio::test]
async fn active_workflow_nodes_include_only_running_work_for_the_target() {
    let home = tempfile::tempdir().expect("Pontia home");
    let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
        .await
        .expect("connect database");
    pontia_storage_sqlite::run_migrations(&pool)
        .await
        .expect("run migrations");
    let control =
        pontia_agent_control::AgentControl::builder(pool.clone(), home.path().to_path_buf())
            .build();
    let state = crate::WorkflowState::new(pool.clone(), &control)
        .await
        .expect("create workflow state");
    sqlx::raw_sql(
        "INSERT INTO sessions(session_id,client_type,state,created_at) VALUES
             ('running-session','generic','idle','2026-11-29T12:00:00Z');
         INSERT INTO workflows
             (workflow_id,title,cwd,state,initiator_session_id,target_kind,target_application_id,target_id,updated_at)
         VALUES
             ('running','Running workflow','/work','running','origin','application','bot','a','2026-11-29T10:00:00Z'),
             ('gap','Advancing workflow','/work','running','origin','application','bot','a','2026-11-29T11:00:00Z'),
             ('paused','Paused','/work','paused','origin','application','bot','a','2026-11-29T13:00:00Z'),
             ('blocked','Blocked','/work','blocked','origin','application','bot','a','2026-11-29T14:00:00Z'),
             ('completed','Completed','/work','completed','origin','application','bot','a','2026-11-29T15:00:00Z'),
             ('failed','Failed','/work','failed','origin','application','bot','a','2026-11-29T16:00:00Z'),
             ('cancelled','Cancelled','/work','cancelled','origin','application','bot','a','2026-11-29T17:00:00Z'),
             ('foreign','Foreign','/work','running','origin','application','bot','b','2026-11-29T18:00:00Z');
         INSERT INTO workflow_nodes
             (node_id,workflow_id,node_key,depends_on,step_index,phase,title,instructions,session_id,activating)
         VALUES
             ('running-node','running','running','[]',0,'Run','Active node','Work','running-session',0),
             ('starting-node','running','starting','[]',1,'Start','Starting node','Work',NULL,1),
             ('pending-node','running','pending','[]',2,'Wait','Pending node','Work',NULL,0),
             ('gap-node','gap','gap','[]',0,'Wait','Gap node','Work',NULL,0),
             ('paused-node','paused','paused','[]',0,'Pause','Paused node','Work','running-session',0),
             ('blocked-node','blocked','blocked','[]',0,'Block','Blocked node','Work','running-session',0),
             ('completed-node','completed','completed','[]',0,'Complete','Completed node','Work','running-session',0),
             ('failed-node','failed','failed','[]',0,'Fail','Failed node','Work','running-session',0),
             ('cancelled-node','cancelled','cancelled','[]',0,'Cancel','Cancelled node','Work','running-session',0),
             ('foreign-node','foreign','foreign','[]',0,'Other','Foreign node','Work','running-session',0);",
    )
    .execute(&pool)
    .await
    .expect("seed workflows");

    let target = pontia_core::delivery::DeliveryTarget::Application {
        application_id: "bot".into(),
        target_id: "a".into(),
    };
    let summaries = WorkflowQueryService::new(state)
        .active_workflows(&target)
        .await
        .expect("query active Workflow nodes");

    assert_eq!(
        summaries
            .iter()
            .map(|summary| (summary.node_id.as_deref(), summary.activity_at.as_str()))
            .collect::<Vec<_>>(),
        [
            (None, "2026-11-29T11:00:00Z"),
            (Some("running-node"), "2026-11-29T12:00:00Z"),
            (Some("starting-node"), "2026-11-29T10:00:00Z"),
        ]
    );
}

#[tokio::test]
async fn workflow_details_resolve_builtin_profile_defaults() {
    let home = tempfile::tempdir().expect("Pontia home");
    let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
        .await
        .expect("connect database");
    pontia_storage_sqlite::run_migrations(&pool)
        .await
        .expect("run migrations");
    pontia_storage_sqlite::repositories::agent_clients::SqliteAgentClientRepository::new(
        pool.clone(),
    )
    .save("pi", "default", true)
    .await
    .expect("enable Pi");
    let mut clients = pontia_agent_control::clients::ClientRegistry::default();
    clients.register(pontia_client_pi::registration());
    let control =
        pontia_agent_control::AgentControl::builder(pool.clone(), home.path().to_path_buf())
            .clients(clients)
            .build();
    let state = crate::WorkflowState::new(pool.clone(), &control)
        .await
        .expect("create workflow state");
    sqlx::raw_sql(
        "INSERT INTO workflows(workflow_id,title,cwd,state,initiator_session_id)
         VALUES ('wf_builtin','Built-in profile','/work','pending','origin');
         INSERT INTO workflow_nodes
         (node_id,workflow_id,node_key,depends_on,step_index,phase,title,instructions,execution_profile_id)
         VALUES ('node_builtin','wf_builtin','builtin','[]',0,'Build','Build','Work','pi');",
    )
    .execute(&pool)
    .await
    .expect("seed workflow");

    let workflow = WorkflowQueryService::new(state)
        .get_workflow("wf_builtin")
        .await
        .expect("get workflow")
        .expect("workflow");
    let node = workflow.nodes.first().expect("workflow node");

    assert_eq!(node.execution_profile_name.as_deref(), Some("Pi"));
    assert_eq!(node.client_type.as_deref(), Some("pi"));
    assert_eq!(node.client_key.as_deref(), Some("default"));
    assert_eq!(node.model, None);
}
