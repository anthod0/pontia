use pontia_core::delivery::DeliveryTarget;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use pontia_workflow::WorkflowQueryService;
use pontia_workflow::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord, WorkflowState};

async fn test_pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("sqlite_workflow_repository.db");
    let database_url = format!("sqlite://{}", db_path.display());
    let pool = connect_sqlite(&database_url).await.expect("connect");
    run_migrations(&pool).await.expect("migrate");
    (pool, dir)
}

#[tokio::test]
async fn repository_persists_workflow_nodes_bindings() {
    let (pool, pontia_home) = test_pool().await;
    let repository = WorkflowState::new(
        pool.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), pontia_home.path().into())
            .build(),
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO sessions (session_id, client_type, state) VALUES ('session_1', 'pi', 'starting')",
    )
    .execute(&pool)
    .await
    .expect("create associated session");
    repository
        .create_workflow(CreateWorkflowRecord {
            initiator_session_id: Some("origin".into()),
            workflow_id: "wf_1".to_string(),
            title: "Draft release notes".to_string(),
            cwd: "/work/project".to_string(),
            state: "pending".to_string(),
        })
        .await
        .expect("create workflow");
    repository
        .create_node(CreateWorkflowNodeRecord {
            node_id: "node_1".to_string(),
            workflow_id: "wf_1".to_string(),
            node_key: "first".to_string(),
            depends_on: vec![],
            step_index: 0,
            phase: "Drafting".to_string(),
            title: "Writer".to_string(),
            instructions: "Write the release notes.".to_string(),
            execution_profile_id: Some("writer".to_string()),
        })
        .await
        .expect("create root node");
    repository
        .create_node(CreateWorkflowNodeRecord {
            node_id: "node_2".to_string(),
            workflow_id: "wf_1".to_string(),
            node_key: "second".to_string(),
            depends_on: vec!["first".to_string()],
            step_index: 1,
            phase: "Review".to_string(),
            title: "Reviewer".to_string(),
            instructions: "Review the release notes.".to_string(),
            execution_profile_id: None,
        })
        .await
        .expect("create child node");
    repository
        .start_workflow("wf_1")
        .await
        .expect("start workflow");

    repository
        .bind_node_session("node_1", "session_1")
        .await
        .expect("bind session");

    let workflow = repository
        .get_workflow("wf_1")
        .await
        .expect("load workflow")
        .expect("workflow exists");
    assert_eq!(workflow.title, "Draft release notes");
    assert_eq!(workflow.cwd, "/work/project");
    assert_eq!(workflow.state, "running");
    assert_eq!(workflow.initiator_session_id.as_deref(), Some("origin"));

    let nodes = repository.list_nodes("wf_1").await.expect("list nodes");
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0].node_id, "node_1");
    assert_eq!(nodes[0].phase, "Drafting");
    assert_eq!(nodes[0].session_id.as_deref(), Some("session_1"));
    assert_eq!(nodes[1].step_index, 1);
    assert_eq!(nodes[1].phase, "Review");
    assert_eq!(
        repository
            .get_node("node_1")
            .await
            .expect("get node")
            .expect("node exists")
            .phase,
        "Drafting"
    );
    assert_eq!(
        repository
            .get_node_by_session("session_1")
            .await
            .expect("get node by session")
            .expect("bound node exists")
            .phase,
        "Drafting"
    );
}

#[tokio::test]
async fn starting_a_pending_workflow_sets_the_start_time() {
    let (pool, pontia_home) = test_pool().await;
    let repository = WorkflowState::new(
        pool.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), pontia_home.path().into())
            .build(),
    )
    .await
    .unwrap();
    repository
        .create_workflow(CreateWorkflowRecord {
            initiator_session_id: Some("origin".into()),
            workflow_id: "wf_start".to_string(),
            title: "Start me".to_string(),
            cwd: "/work/project".to_string(),
            state: "pending".to_string(),
        })
        .await
        .expect("create workflow");

    repository
        .start_workflow("wf_start")
        .await
        .expect("start workflow");

    let workflow = repository
        .get_workflow("wf_start")
        .await
        .expect("load workflow")
        .expect("workflow exists");
    assert_eq!(workflow.state, "running");
    assert!(workflow.started_at.is_some());
    let error = repository
        .start_workflow("wf_start")
        .await
        .expect_err("running workflow cannot start twice");
    assert!(error.to_string().contains("pending"));
}

#[tokio::test]
async fn completing_a_running_workflow_sets_the_completion_time() {
    let (pool, pontia_home) = test_pool().await;
    let repository = WorkflowState::new(
        pool.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), pontia_home.path().into())
            .build(),
    )
    .await
    .unwrap();
    repository
        .create_workflow(CreateWorkflowRecord {
            initiator_session_id: Some("origin".into()),
            workflow_id: "wf_complete".to_string(),
            title: "Complete me".to_string(),
            cwd: "/work/project".to_string(),
            state: "pending".to_string(),
        })
        .await
        .expect("create workflow");
    repository
        .start_workflow("wf_complete")
        .await
        .expect("start workflow");

    repository
        .complete_workflow("wf_complete")
        .await
        .expect("complete workflow");

    let workflow = repository
        .get_workflow("wf_complete")
        .await
        .expect("load workflow")
        .expect("workflow exists");
    assert_eq!(workflow.state, "completed");
    assert!(workflow.completed_at.is_some());
}

#[tokio::test]
async fn node_activation_claim_blocks_pause_until_the_session_is_bound() {
    let (pool, pontia_home) = test_pool().await;
    let repository = WorkflowState::new(
        pool.clone(),
        &pontia_agent_control::AgentControl::builder(pool.clone(), pontia_home.path().into())
            .build(),
    )
    .await
    .unwrap();
    repository
        .create_workflow(CreateWorkflowRecord {
            initiator_session_id: Some("origin".into()),
            workflow_id: "wf_activation_gate".to_string(),
            title: "Activation gate".to_string(),
            cwd: "/work/project".to_string(),
            state: "running".to_string(),
        })
        .await
        .expect("create workflow");
    repository
        .create_node(CreateWorkflowNodeRecord {
            node_id: "node_activation_gate".to_string(),
            workflow_id: "wf_activation_gate".to_string(),
            node_key: "activation_gate".to_string(),
            depends_on: vec![],
            step_index: 0,
            phase: "Build".to_string(),
            title: "Builder".to_string(),
            instructions: "Build it".to_string(),
            execution_profile_id: None,
        })
        .await
        .expect("create node");

    repository
        .claim_node_activation("wf_activation_gate", "node_activation_gate")
        .await
        .expect("claim activation");
    assert!(
        repository
            .pause_workflow("wf_activation_gate")
            .await
            .is_err()
    );

    repository
        .finish_node_activation("node_activation_gate", "session_activation_gate")
        .await
        .expect("finish activation");
    repository
        .pause_workflow("wf_activation_gate")
        .await
        .expect("pause after activation");
    assert_eq!(
        repository
            .get_workflow("wf_activation_gate")
            .await
            .expect("load workflow")
            .expect("workflow exists")
            .state,
        "paused"
    );
}

#[tokio::test]
async fn phase_migration_backfills_existing_workflow_nodes_with_an_empty_label() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("workflow-phase-migration.db");
    let pool = connect_sqlite(&format!("sqlite://{}", db_path.display()))
        .await
        .expect("connect");

    sqlx::raw_sql(include_str!(
        "../../pontia-storage-sqlite/migrations/0010_add_workflow_orchestration.sql"
    ))
    .execute(&pool)
    .await
    .expect("create pre-phase workflow schema");
    sqlx::raw_sql(include_str!(
        "../../pontia-storage-sqlite/migrations/0011_add_workflow_node_type.sql"
    ))
    .execute(&pool)
    .await
    .expect("add node type");
    sqlx::query(
        r#"INSERT INTO workflows (workflow_id, title, cwd, state)
           VALUES ('wf_existing', 'Existing', '/work', 'pending')"#,
    )
    .execute(&pool)
    .await
    .expect("insert existing workflow");
    sqlx::query(
        r#"INSERT INTO workflow_nodes
           (node_id, workflow_id, node_type, title, instructions, inputs, output)
           VALUES ('node_existing', 'wf_existing', 'agent', 'Existing node', 'Work', '[]', 'result.md')"#,
    )
    .execute(&pool)
    .await
    .expect("insert pre-phase node");

    sqlx::raw_sql(include_str!(
        "../../pontia-storage-sqlite/migrations/0012_add_workflow_node_phase.sql"
    ))
    .execute(&pool)
    .await
    .expect("add phase");

    let phase: String =
        sqlx::query_scalar("SELECT phase FROM workflow_nodes WHERE node_id = 'node_existing'")
            .fetch_one(&pool)
            .await
            .expect("load migrated phase");
    assert_eq!(phase, "");
}

async fn workflow_query_fixture() -> (WorkflowState, tempfile::TempDir) {
    let (pool, pontia_home) = test_pool().await;
    let control =
        pontia_agent_control::AgentControl::builder(pool.clone(), pontia_home.path().into())
            .build();
    let repository = WorkflowState::new(pool.clone(), &control).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO workflows
         (workflow_id,title,cwd,state,initiator_session_id,target_kind,target_application_id,target_id)
         VALUES
         ('wf_a1','A one','/work','running','session_a','application','bot','bot_a'),
         ('wf_a2','A two','/work','running','session_b','application','bot','bot_a'),
         ('wf_b1','B one','/work','running','session_a','application','bot','bot_b');
         INSERT INTO workflow_nodes
         (node_id,workflow_id,node_key,depends_on,step_index,phase,title,instructions)
         VALUES
         ('node_a1','wf_a1','a1','[]',0,'Build','A one','Work'),
         ('node_a2','wf_a2','a2','[]',0,'Review','A two','Work'),
         ('node_b1','wf_b1','b1','[]',0,'Plan','B one','Work');",
    )
    .execute(&pool)
    .await
    .unwrap();
    (repository, pontia_home)
}

fn bot_a_target() -> DeliveryTarget {
    DeliveryTarget::Application {
        application_id: "bot".into(),
        target_id: "bot_a".into(),
    }
}

#[tokio::test]
async fn workflow_queries_filter_by_delivery_target() {
    let (repository, _pontia_home) = workflow_query_fixture().await;
    let target = bot_a_target();
    let workflows = WorkflowQueryService::new(repository)
        .list_workflows(10, Some(&target), None)
        .await
        .unwrap();

    assert_eq!(
        workflows
            .iter()
            .map(|workflow| workflow.workflow_id.as_str())
            .collect::<Vec<_>>(),
        ["wf_a2", "wf_a1"]
    );
}

#[tokio::test]
async fn workflow_queries_filter_by_initiating_session() {
    let (repository, _pontia_home) = workflow_query_fixture().await;
    let workflows = WorkflowQueryService::new(repository)
        .list_workflows(10, None, Some("session_a"))
        .await
        .unwrap();

    assert_eq!(
        workflows
            .iter()
            .map(|workflow| workflow.workflow_id.as_str())
            .collect::<Vec<_>>(),
        ["wf_b1", "wf_a1"]
    );
}

#[tokio::test]
async fn workflow_queries_combine_delivery_target_and_session_filters() {
    let (repository, _pontia_home) = workflow_query_fixture().await;
    let target = bot_a_target();
    let workflows = WorkflowQueryService::new(repository)
        .list_workflows(10, Some(&target), Some("session_a"))
        .await
        .unwrap();

    assert_eq!(workflows.len(), 1);
    assert_eq!(workflows[0].workflow_id, "wf_a1");
}

#[tokio::test]
async fn workflow_delivery_target_is_decoded_from_persistence() {
    let (repository, _pontia_home) = workflow_query_fixture().await;
    let target = DeliveryTarget::Application {
        application_id: "bot".into(),
        target_id: "bot_a".into(),
    };

    assert_eq!(
        repository.delivery_target("wf_a1").await.unwrap(),
        Some(target)
    );
}
