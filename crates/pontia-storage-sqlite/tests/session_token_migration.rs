use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use serde_json::{Value, json};
use std::borrow::Cow;

#[tokio::test]
async fn upgrading_existing_bot_sessions_replaces_shared_credentials() {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    sqlx::migrate::Migrator {
        migrations: Cow::Owned(
            sqlx::migrate!("./migrations")
                .iter()
                .filter(|migration| migration.version < 81)
                .cloned()
                .collect(),
        ),
        ..sqlx::migrate::Migrator::DEFAULT
    }
    .run(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(r#"INSERT INTO bots(bot_id,name,client_type,client_key,model)
        VALUES ('bot_a','First','pi','default','model'), ('bot_b','Second','pi','default','model');
        INSERT INTO sessions(session_id,client_type,state,application_id,application_ref,runtime_environment,credential_env)
        VALUES ('main','pi','idle','bot','bot_b:launch','{"KEEP":"value"}','PONTIA_BOT_TOOL_TOKEN'),
               ('reader','pi','idle','bot','helper:bot_b:launch','{"KEEP":"value"}',NULL),
               ('dream','pi','idle','bot','dreaming:round','{"KEEP":"value"}','PONTIA_BOT_TOOL_TOKEN'),
               ('foreign','pi','idle','other','bot_a:launch','{"KEEP":"value"}','OTHER_TOKEN');
        UPDATE sessions SET metadata='{"model":"test","PONTIA_BOT_TOOL_TOKEN":"stale"}' WHERE session_id='main';
        UPDATE sessions SET metadata='{"OTHER_TOKEN":"stale","model":"other"}' WHERE session_id='foreign';"#)
        .execute(&pool).await.unwrap();
    run_migrations(&pool).await.unwrap();
    let obsolete_columns: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pragma_table_info('sessions') WHERE name IN ('credential_env', 'credential_sha256')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(obsolete_columns, 0);
    let tokens: Vec<String> = sqlx::query_scalar("SELECT DISTINCT session_token FROM sessions")
        .fetch_all(&pool)
        .await
        .unwrap();
    let metadata: String =
        sqlx::query_scalar("SELECT metadata FROM sessions WHERE session_id='main'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&metadata).unwrap(),
        json!({"model":"test"})
    );
    assert_eq!(tokens.len(), 4);
    for token in &tokens {
        let encoded = token.strip_prefix("pst_v1_").unwrap();
        assert_eq!(encoded.len(), 43);
        assert!(
            encoded
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        );
        assert!("AEIMQUYcgkosw048".contains(encoded.chars().last().unwrap()));
    }
    for (session, expected_ref) in [
        ("main", "main:bot_b:launch"),
        ("reader", "helper:bot_b:launch"),
        ("dream", "dreaming:bot_a:round"),
        ("foreign", "bot_a:launch"),
    ] {
        let (reference, environment): (String, String) = sqlx::query_as(
            "SELECT application_ref, runtime_environment FROM sessions WHERE session_id=?",
        )
        .bind(session)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(reference, expected_ref);
        let mut expected = json!({"KEEP":"value"});
        if session == "main" {
            expected["PONTIA_BOT_ID"] = json!("bot_b");
        }
        assert_eq!(
            serde_json::from_str::<Value>(&environment).unwrap(),
            expected
        );
    }
    let foreign_metadata: sqlx::types::Json<Value> =
        sqlx::query_scalar("SELECT metadata FROM sessions WHERE session_id='foreign'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(foreign_metadata.0, json!({"model":"other"}));
}
