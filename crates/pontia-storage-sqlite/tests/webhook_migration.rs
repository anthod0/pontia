use pontia_storage_sqlite::{connect_sqlite, run_migrations};

#[tokio::test]
async fn rebuilding_triggers_preserves_history_and_restores_cascades() {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite(&format!("sqlite://{}", root.path().join("db").display()))
        .await
        .unwrap();
    let mut old = sqlx::migrate!("./migrations");
    old.migrations.to_mut().retain(|m| m.version < 129);
    old.run(&pool).await.unwrap();
    sqlx::raw_sql(
    "INSERT INTO triggers(trigger_id,name,source_kind,source_config,target_kind,target_id,poll_interval_sec)
    VALUES('t','load','system_load','{}','session','s',15);
    INSERT INTO trigger_events(event_id,trigger_id,event_kind,summary,action_kind,target_kind,target_id,delivery_status,occurred_at)
    VALUES('e','t','fired','history','notify','session','s','delivered','2026-12-16T00:00:00Z')",
    ).execute(&pool).await.unwrap();
    run_migrations(&pool).await.unwrap();
    run_migrations(&pool).await.unwrap();
    let mut db = pool.acquire().await.unwrap();
    let history = sqlx::query_as::<_, (String, i64)>(
        "SELECT summary,poll_interval_sec FROM trigger_events
         JOIN triggers USING(trigger_id) WHERE event_id='e'",
    )
    .fetch_one(&mut *db)
    .await
    .unwrap();
    assert_eq!(history, ("history".into(), 15));
    sqlx::query("DELETE FROM triggers WHERE trigger_id='t'")
        .execute(&mut *db)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM trigger_events")
            .fetch_one(&mut *db)
            .await
            .unwrap(),
        0
    );
}
