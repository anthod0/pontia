use pontia_storage_sqlite::{connect_sqlite, run_migrations};

#[tokio::test]
async fn schedule_definitions_require_configuration_and_a_bound_target() {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    sqlx::query("INSERT INTO schedules(schedule_id,cron_expr,profile_id,workspace_id,prompt,delivery_target_kind,delivery_target_id,created_at,updated_at) VALUES ('s','* * * * *','p','w','report','session','target','2026-11-30T00:00:00.000Z','2026-11-30T00:00:00.000Z')")
        .execute(&pool).await.unwrap();
    for assignment in [
        "cron_expr = ''",
        "profile_id = ' '",
        "workspace_id = ''",
        "prompt = ' '",
        "delivery_target_kind = 'unknown'",
        "delivery_target_kind = NULL",
        "delivery_target_id = ''",
        "delivery_target_id = NULL",
        "enabled = 2",
    ] {
        let err = sqlx::query(&format!("UPDATE schedules SET {assignment}"))
            .execute(&pool)
            .await
            .unwrap_err();
        assert!(
            err.as_database_error().is_some_and(
                |err| err.is_check_violation() || err.code().as_deref() == Some("1299")
            ),
            "{assignment}: {err}"
        );
    }
    let run = "INSERT INTO schedule_runs(run_id,schedule_id,session_id,scheduled_for,created_at) VALUES (?, ?, 'session', '2026-11-30T00:00:00.000Z','2026-11-30T00:00:00.000Z')";
    sqlx::query(run)
        .bind("r1")
        .bind("s")
        .execute(&pool)
        .await
        .unwrap();
    let duplicate = sqlx::query(run)
        .bind("r2")
        .bind("s")
        .execute(&pool)
        .await
        .unwrap_err();
    assert!(duplicate.as_database_error().unwrap().is_unique_violation());
    let orphan = sqlx::query(run)
        .bind("r3")
        .bind("missing")
        .execute(&pool)
        .await
        .unwrap_err();
    assert!(
        orphan
            .as_database_error()
            .unwrap()
            .is_foreign_key_violation()
    );
    sqlx::query("DELETE FROM schedules WHERE schedule_id='s'")
        .execute(&pool)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM schedule_runs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn upgrade_preserves_session_runs_and_requires_one_run_outcome() {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    let migrations = sqlx::migrate!("./migrations");
    for migration in migrations.iter().filter(|m| m.version < 99) {
        sqlx::raw_sql(&migration.sql).execute(&pool).await.unwrap();
    }
    sqlx::raw_sql("
        INSERT INTO schedules VALUES ('s','cron','p','w','prompt','session','target',1,'a','a');
        INSERT INTO schedule_runs VALUES ('run','s','session','slot','a');
        INSERT INTO workflows(workflow_id,title,cwd,state,initiator_session_id) VALUES ('wf','Title','/','running','initiator');
        INSERT INTO workflow_nodes(node_id,workflow_id,step_index,title,instructions) VALUES ('node','wf',0,'Root','Work');
    ").execute(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0099_scheduled_workflows.sql"))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let schedule: (String, String, String) = sqlx::query_as("SELECT kind, overlap_policy, session_id FROM schedules JOIN schedule_runs USING(schedule_id)").fetch_one(&pool).await.unwrap();
    assert_eq!(
        schedule,
        ("session".into(), "allow".into(), "session".into())
    );
    let initiator: String = sqlx::query_scalar("SELECT initiator_session_id FROM workflows JOIN workflow_nodes USING(workflow_id) WHERE node_id='node'").fetch_one(&pool).await.unwrap();
    assert_eq!(initiator, "initiator");
    for assignment in [
        "session_id=NULL",
        "workflow_id='wf'",
        "skip_reason='overlap'",
    ] {
        let error = sqlx::query(&format!("UPDATE schedule_runs SET {assignment}"))
            .execute(&pool)
            .await
            .unwrap_err();
        assert!(error.as_database_error().unwrap().is_check_violation());
    }
    sqlx::raw_sql(
        r#"
        UPDATE schedules SET kind='workflow', profile_id=NULL, prompt=NULL,
          workflow_spec='{"title":"Work","nodes":[]}', overlap_policy='skip';
        UPDATE schedule_runs SET session_id=NULL, workflow_id='wf';
        UPDATE schedule_runs SET workflow_id=NULL, skip_reason='overlap';
    "#,
    )
    .execute(&pool)
    .await
    .unwrap();
}
