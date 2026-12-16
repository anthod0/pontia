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

#[tokio::test]
async fn github_schema_accepts_new_sources_and_enforces_app_constraints() {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite(&format!("sqlite://{}", root.path().join("db").display()))
        .await
        .unwrap();
    run_migrations(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO triggers(trigger_id, name, source_kind, source_config, target_kind,
             target_id) VALUES('t', 'future', 'future', '{}', 'session', 's')",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(
        sqlx::query("UPDATE triggers SET source_kind='   '")
            .execute(&pool)
            .await
            .is_err()
    );
    sqlx::query(
        "INSERT INTO github_apps(app_record_id, github_app_id, slug, name, owner_login,
             owner_type, html_url, secret_name, hook_id, edge_id, edge_origin, routing_token,
             token_issued_at, token_expires_at)
                 VALUES('a', 1, 'app', 'App', 'user', 'User', 'https://github.com/apps/app', 'a',
             hex(randomblob(18)), hex(randomblob(18)), 'https://edge', 'token', 'now', 'later')",
    )
    .execute(&pool)
    .await
    .unwrap();
    for assignment in [
        "secret_name='../key'",
        r"secret_name='a\b'",
        "installed_repos='{}'",
        "installation_count=-1",
        "owner_type='Bot'",
    ] {
        assert!(
            sqlx::query(&format!("UPDATE github_apps SET {assignment}"))
                .execute(&pool)
                .await
                .unwrap_err()
                .as_database_error()
                .unwrap()
                .is_check_violation()
        );
    }
}

#[tokio::test]
async fn github_rebuild_preserves_existing_webhook_routes() {
    use sqlx::migrate::Migrate;
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite(&format!("sqlite://{}", root.path().join("db").display()))
        .await
        .unwrap();
    let mut old = sqlx::migrate!("./migrations");
    old.migrations.to_mut().retain(|m| m.version < 129);
    old.run(&pool).await.unwrap();
    let mut db = pool.acquire().await.unwrap();
    let migrations = sqlx::migrate!("./migrations");
    sqlx::query("PRAGMA foreign_keys=OFF")
        .execute(&mut *db)
        .await
        .unwrap();
    db.apply(migrations.iter().find(|m| m.version == 129).unwrap())
        .await
        .unwrap();
    sqlx::raw_sql("PRAGMA foreign_keys=ON;
        INSERT INTO triggers(trigger_id,name,source_kind,source_config,target_kind,target_id)
        VALUES('hook','name','webhook','{}','session','s');
        INSERT INTO webhook_hooks(trigger_id,hook_id,edge_id,edge_origin,routing_token,token_issued_at,token_expires_at)
        VALUES('hook',hex(randomblob(18)),hex(randomblob(18)),'https://edge','signed','now','later');")
        .execute(&mut *db).await.unwrap();
    drop(db);
    run_migrations(&pool).await.unwrap();
    assert_eq!(sqlx::query_scalar::<_,String>("SELECT routing_token FROM webhook_hooks JOIN triggers USING(trigger_id) WHERE source_kind='webhook'").fetch_one(&pool).await.unwrap(),"signed");
    sqlx::query("DELETE FROM triggers WHERE trigger_id='hook'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM webhook_hooks")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
}
