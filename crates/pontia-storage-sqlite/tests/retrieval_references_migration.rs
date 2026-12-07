use pontia_storage_sqlite::connect_sqlite;

#[tokio::test]
async fn upgrade_preserves_linked_and_pending_helper_ownership() {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    let migrations = sqlx::migrate!("./migrations");
    for migration in migrations.iter().filter(|m| m.version < 103) {
        sqlx::raw_sql(&migration.sql).execute(&pool).await.unwrap();
    }
    sqlx::raw_sql(
        "INSERT INTO bots(bot_id,name,client_type,client_key,model)
         VALUES ('b','Bot','generic','default','test');
         INSERT INTO sessions(session_id,client_type,state,application_id,application_ref,role)
         VALUES ('linked','generic','idle','bot','helper:b:1','retrieval'),
                ('pending','generic','idle','bot','helper:b:2','retrieval'),
                ('ordinary','generic','idle','bot','helper:b:3',NULL),
                ('main','generic','idle','bot','b:4',NULL);
         INSERT INTO bot_helpers(reference,bot_id,session_id)
         VALUES ('helper:b:1','b','linked'),('helper:b:2','b',NULL),('helper:b:3','b','ordinary');",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!("../migrations/0103_retrieval_references.sql"))
        .execute(&pool)
        .await
        .unwrap();
    let refs: Vec<String> =
        sqlx::query_scalar("SELECT application_ref FROM sessions ORDER BY session_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        refs,
        ["retrieval:b:1", "b:4", "helper:b:3", "retrieval:b:2"]
    );
    let helpers: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT reference,session_id FROM bot_helpers ORDER BY reference")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        helpers,
        [
            ("helper:b:3".into(), Some("ordinary".into())),
            ("retrieval:b:1".into(), Some("linked".into())),
            ("retrieval:b:2".into(), None),
        ]
    );
    let role_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pragma_table_info('sessions') WHERE name = 'role'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(role_columns, 0);
}
