use pontia_agent_control::AgentControl;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use pontia_workflow::repository::WorkflowState;

#[tokio::test]
async fn timeline_reads_session_history_from_a_separate_control_database() {
    let root = tempfile::tempdir().unwrap();
    let control = connect_sqlite(&format!(
        "sqlite://{}",
        root.path().join("control.db").display()
    ))
    .await
    .unwrap();
    let application = connect_sqlite(&format!(
        "sqlite://{}",
        root.path().join("application.db").display()
    ))
    .await
    .unwrap();
    run_migrations(&control).await.unwrap();
    run_migrations(&application).await.unwrap();
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES ('s','generic','idle','workflow','node:n');
        INSERT INTO events(event_id,session_id,turn_id,source,client_type,event_type,occurred_at,payload) VALUES ('start','s','t','agent_client','generic','turn.started','2026-01-01','{\"runtime_id\":\"r\"}'),('end','s','t','agent_client','generic','turn.completed','2026-01-01','{}');")
        .execute(&control).await.unwrap();
    let repository = WorkflowState::new(
        application.clone(),
        &AgentControl::builder(control.clone(), root.path().into()).build(),
    )
    .await
    .unwrap();
    sqlx::raw_sql("INSERT INTO workflows(workflow_id,title,cwd,state,initiator_session_id) VALUES ('w','Title','/workspace','running','origin');
        INSERT INTO workflow_nodes(node_id,workflow_id,step_index,title,instructions,output,session_id) VALUES ('n','w',0,'Node','Work','result.md','s')")
        .execute(&application).await.unwrap();
    let timeline = pontia_workflow::WorkflowQueryService::new(repository)
        .get_workflow_timeline("w")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(timeline.entries.len(), 2);
    let end = timeline
        .entries
        .iter()
        .find(|event| event.event_id == "end")
        .unwrap();
    assert_eq!(end.node_id.as_deref(), Some("n"));
    assert_eq!(end.agent_event_order, Some(2));
}

#[tokio::test]
async fn upgrade_preserves_owned_sessions_history_and_runtime_environment() {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite(&format!(
        "sqlite://{}",
        root.path().join("upgrade.db").display()
    ))
    .await
    .unwrap();
    for migration in sqlx::migrate!("../pontia-storage-sqlite/migrations")
        .iter()
        .filter(|m| m.version < 39)
    {
        sqlx::raw_sql(&migration.sql).execute(&pool).await.unwrap();
    }
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state) VALUES ('s','generic','busy');
        INSERT INTO turns(turn_id,session_id,state) VALUES ('t','s','running');
        INSERT INTO workflows(workflow_id,title,cwd,state) VALUES ('w','Title','/workspace','running');
        INSERT INTO workflow_nodes(node_id,workflow_id,title,instructions,output,session_id) VALUES ('n','w','Node','Work','result.md','s');
        INSERT INTO events(event_id,session_id,turn_id,source,client_type,event_type,occurred_at,payload) VALUES ('event','s','t','agent_client','generic','turn.started','2026-01-01','{\"runtime_id\":\"r\"}');
        INSERT INTO workflow_patches(patch_id,workflow_id,requesting_node_id,requesting_session_id,requesting_turn_id,requesting_runtime_id,replanner_creation_token,base_revision,state,request_document_ref,request_size_bytes) VALUES ('p','w','n','s','t','r','token',1,'requested','problem.md',1);")
        .execute(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql(include_str!(
        "../../pontia-storage-sqlite/migrations/0039_control_plane_applications.sql"
    ))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let owned: (String,String,String) = sqlx::query_as("SELECT application_id,application_ref,runtime_environment FROM sessions WHERE session_id='s'").fetch_one(&pool).await.unwrap();
    assert_eq!(owned.0, "workflow");
    assert_eq!(owned.1, "node:n");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&owned.2).unwrap()["PONTIA_WORKFLOW_ID"],
        "w"
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT requesting_turn_id FROM workflow_patches WHERE patch_id='p'"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        "t"
    );
    for migration in sqlx::migrate!("../pontia-storage-sqlite/migrations")
        .iter()
        .filter(|m| m.version > 39)
    {
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql(&migration.sql)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM workflows")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT session_id FROM sessions")
            .fetch_one(&pool)
            .await
            .unwrap(),
        "s"
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT event_id FROM events WHERE event_id='event'")
            .fetch_one(&pool)
            .await
            .unwrap(),
        "event"
    );
    assert!(
        sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(&pool)
            .await
            .unwrap()
            .is_empty()
    );
}
