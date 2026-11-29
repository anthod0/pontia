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
    let run = "INSERT INTO schedule_runs VALUES (?, ?, 'session', '2026-11-30T00:00:00.000Z','2026-11-30T00:00:00.000Z')";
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
