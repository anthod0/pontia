use pontia_storage_sqlite::connect_sqlite;

#[tokio::test]
async fn expanding_memory_kinds_preserves_edges_and_search_rowids() {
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
          (91, 'a', 'fact', 'older', '[\"alpha\"]', 1, 'bot'),
          (116, 'b', 'lesson', 'newer', '[\"beta\"]', 0, 'dreaming');
         INSERT INTO bot_memory_keywords (rowid, keywords) VALUES (91, 'alpha'), (116, 'beta');
         INSERT INTO bot_memory_edges (memory_a_id, memory_b_id) VALUES ('a', 'b');"
    ).execute(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0120_memory_preferences.sql"))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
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
