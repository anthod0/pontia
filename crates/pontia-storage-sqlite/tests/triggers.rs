#[tokio::test]
async fn trigger_constraints_dedup_and_snapshot() {
    let db = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
    pontia_storage_sqlite::run_migrations(&db).await.unwrap();
    sqlx::query("INSERT INTO triggers(trigger_id,name,source_kind,source_config,target_kind,target_id) VALUES('t','cpu','system_load','{}','session','s')").execute(&db).await.unwrap();
    for invalid in [
        "enabled=0",
        "target_kind='application'",
        "source_config='[]'",
        "poll_interval_sec=4",
        "target_version=0",
    ] {
        assert!(
            sqlx::query(&format!("UPDATE triggers SET {invalid}"))
                .execute(&db)
                .await
                .is_err()
        );
    }
    let insert = "INSERT INTO trigger_events(event_id,trigger_id,trigger_name,source_kind,event_kind,dedup_key,summary,action_kind,target_kind,target_id,delivery_status,occurred_at) VALUES(?,'t','cpu','system_load','fired','key','cpu','notify','session','s','pending','2026-12-16T00:00:00Z')";
    sqlx::query(insert).bind("1").execute(&db).await.unwrap();
    assert!(
        sqlx::query(insert)
            .bind("2")
            .execute(&db)
            .await
            .unwrap_err()
            .as_database_error()
            .unwrap()
            .is_unique_violation()
    );
    sqlx::query("DELETE FROM triggers")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM trigger_events WHERE trigger_id IS NULL AND source_kind='system_load' AND timeline_ms IS NOT NULL")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn bot_archive_upgrade_preserves_trigger_history_and_existing_bots() {
    let db = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
    for migration in sqlx::migrate!("./migrations")
        .iter()
        .filter(|m| m.version < 135)
    {
        sqlx::raw_sql(&migration.sql).execute(&db).await.unwrap();
    }
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES('b','Bot','pi','pi','test');
        INSERT INTO triggers(trigger_id,name,source_kind,source_config,target_kind,target_application_id,target_id) VALUES('t','cpu','system_load','{}','application','bot','b');
        INSERT INTO trigger_events(event_id,trigger_id,trigger_name,source_kind,event_kind,summary,action_kind,target_kind,target_application_id,target_id,delivery_status,occurred_at)
        VALUES('e','t','cpu','system_load','fired','cpu','notify','application','bot','b','pending','2026-12-16T00:00:00Z')").execute(&db).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0135_bot_archive.sql"))
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE triggers SET enabled=0, disabled_reason='bot_archived'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(sqlx::query_scalar::<_,String>("SELECT b.name FROM trigger_events e JOIN triggers t USING(trigger_id) JOIN bots b ON b.bot_id=t.target_id WHERE e.event_id='e' AND b.archived_at IS NULL").fetch_one(&db).await.unwrap(),"Bot");
}
