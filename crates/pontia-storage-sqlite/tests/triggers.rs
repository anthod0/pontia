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
