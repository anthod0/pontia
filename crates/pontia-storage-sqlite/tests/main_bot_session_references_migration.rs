use pontia_storage_sqlite::connect_sqlite;

#[tokio::test]
async fn only_unprefixed_bot_references_gain_the_main_prefix() {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    let migrations = sqlx::migrate!("./migrations");
    for migration in migrations.iter().filter(|m| m.version < 104) {
        sqlx::raw_sql(&migration.sql).execute(&pool).await.unwrap();
    }
    let cases = [
        ("bot", Some("b:one"), Some("main:b:one")),
        ("bot", Some("main:b:two"), Some("main:b:two")),
        ("bot", Some("helper:b:one"), Some("helper:b:one")),
        ("bot", Some("retrieval:b:one"), Some("retrieval:b:one")),
        ("bot", Some("dreaming:b:one"), Some("dreaming:b:one")),
        ("bot", Some("helperish:one"), Some("main:helperish:one")),
        ("bot", Some("Main:one"), Some("main:Main:one")),
        ("bot", None, None),
        ("workflow", Some("b:one"), Some("b:one")),
    ];
    for (index, (app, before, _)) in cases.iter().enumerate() {
        sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES (?,'generic','idle',?,?)")
            .bind(index.to_string()).bind(app).bind(before).execute(&pool).await.unwrap();
    }

    let migration = include_str!("../migrations/0104_main_bot_session_references.sql");
    sqlx::raw_sql(migration).execute(&pool).await.unwrap();
    let actual: Vec<Option<String>> =
        sqlx::query_scalar("SELECT application_ref FROM sessions ORDER BY session_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        actual.iter().map(Option::as_deref).collect::<Vec<_>>(),
        cases.map(|(_, _, after)| after)
    );
    assert_eq!(
        sqlx::query(migration)
            .execute(&pool)
            .await
            .unwrap()
            .rows_affected(),
        0
    );
}
