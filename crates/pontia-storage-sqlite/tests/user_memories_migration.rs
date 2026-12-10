use pontia_storage_sqlite::connect_sqlite;

#[tokio::test]
async fn simplifying_memory_kinds_preserves_edges_and_search_rowids() {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite(&format!(
        "sqlite://{}",
        root.path().join("memory.db").display()
    ))
    .await
    .unwrap();
    for schema in [
        include_str!("../migrations/0040_bot_memories.sql"),
        include_str!("../migrations/0046_bot_memory_organized.sql"),
    ] {
        sqlx::raw_sql(schema).execute(&pool).await.unwrap();
    }
    sqlx::raw_sql(
        "INSERT INTO bot_memories (rowid, id, kind, content, keywords, organized, created_by) VALUES
          (91, 'a', 'decision', 'older', '[\"alpha\"]', 1, 'bot'),
          (93, 'c', 'observation', 'observed', json_array('gamma'), 0, 'bot'),
          (94, 'd', 'event', 'happened', json_array('delta'), 0, 'bot'),
          (95, 'e', 'fact', 'existing', json_array('epsilon'), 0, 'bot'),
          (116, 'b', 'lesson', 'newer', '[\"beta\"]', 0, 'dreaming');
         INSERT INTO bot_memory_keywords (rowid, keywords) VALUES (91, 'alpha'), (116, 'beta');
         INSERT INTO bot_memory_edges (memory_a_id, memory_b_id) VALUES ('a', 'b');"
    ).execute(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0120_user_memories.sql"))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let kinds: Vec<(i64, String)> =
        sqlx::query_as("SELECT rowid, kind FROM bot_memories ORDER BY rowid")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        kinds,
        [
            (91, "fact".into()),
            (93, "fact".into()),
            (94, "fact".into()),
            (95, "fact".into()),
            (116, "lesson".into())
        ]
    );
    for kind in ["decision", "event", "observation"] {
        let error = sqlx::query("UPDATE bot_memories SET kind = ? WHERE id = 'a'")
            .bind(kind)
            .execute(&pool)
            .await
            .unwrap_err();
        assert!(error.as_database_error().unwrap().is_check_violation());
    }
    let record: (String, i64, String) = sqlx::query_as(
        "SELECT a.content, a.organized, b.content FROM bot_memory_keywords
         JOIN bot_memories a ON a.rowid = bot_memory_keywords.rowid
         JOIN bot_memory_edges e ON e.memory_a_id = a.id
         JOIN bot_memories b ON b.id = e.memory_b_id
         WHERE bot_memory_keywords MATCH 'alpha'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(record, ("older".into(), 1, "newer".into()));
    assert!(
        sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(&pool)
            .await
            .unwrap()
            .is_empty()
    );
}
