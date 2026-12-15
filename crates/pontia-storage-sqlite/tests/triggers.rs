#[tokio::test]
async fn trigger_constraints_dedup_and_cascade() {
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
    let insert = "INSERT INTO trigger_events(event_id,trigger_id,event_kind,dedup_key,summary,action_kind,target_kind,target_id,delivery_status,occurred_at) VALUES(?,'t','fired','key','cpu','notify','session','s','pending','now')";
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
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM trigger_events")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
}
