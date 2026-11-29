use pontia_storage_sqlite::connect_sqlite;

#[tokio::test]
async fn existing_helper_starts_without_a_last_reply() {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    for migration in sqlx::migrate!("./migrations")
        .iter()
        .filter(|migration| migration.version <= 89)
    {
        sqlx::raw_sql(&migration.sql).execute(&pool).await.unwrap();
    }
    sqlx::query("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('bot','Bot','generic','default','model')")
        .execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO bot_helpers(reference,bot_id,session_id) VALUES ('ref','bot','helper')",
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::raw_sql(include_str!("../migrations/0090_bot_helper_last_reply.sql"))
        .execute(&pool)
        .await
        .unwrap();
    let reply: (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT last_reply_summary, last_reply_at FROM bot_helpers WHERE bot_id = 'bot' AND session_id = 'helper'",
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(reply, (None, None));
}
