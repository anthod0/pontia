use pontia_storage_sqlite::{connect_sqlite, run_migrations};

#[tokio::test]
async fn migration_indexes_history_in_batches_once_and_delete_cleans_up() {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite(&format!(
        "sqlite://{}",
        root.path().join("messages.db").display()
    ))
    .await
    .unwrap();
    let mut old = sqlx::migrate!("./migrations");
    old.migrations.to_mut().retain(|m| m.version < 138);
    let mut conn = pool.acquire().await.unwrap();
    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&mut *conn)
        .await
        .unwrap();
    old.run(&mut *conn).await.unwrap();
    sqlx::query("PRAGMA foreign_keys = ON")
        .execute(&mut *conn)
        .await
        .unwrap();
    drop(conn);
    sqlx::raw_sql(
        "INSERT INTO bots(bot_id,name,client_type,client_key,model)
        VALUES ('a','A','missing','test','model');
        WITH RECURSIVE legacy(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM legacy WHERE n<201)
        INSERT INTO bot_messages(id,bot_id,kind,content)
        SELECT 'msg_'||n,'a','user_input','Rust 自动部署' FROM legacy;",
    )
    .execute(&pool)
    .await
    .unwrap();
    for _ in 0..2 {
        run_migrations(&pool).await.unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM bot_message_fts JOIN bot_messages m ON m.rowid=bot_message_fts.rowid
             WHERE bot_message_fts MATCH '部署 AND rust'"
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(count, 201);
    }
    sqlx::raw_sql(
        "UPDATE bot_messages SET content='changed' WHERE id='msg_1';
        DELETE FROM bot_messages;",
    )
    .execute(&pool)
    .await
    .unwrap();
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM bot_message_fts),
        (SELECT count(*) FROM bot_message_fts_pending)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0));
}
