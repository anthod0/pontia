use pontia_storage_sqlite::connect_sqlite;

#[tokio::test]
async fn upgrading_keeps_history_and_cascades_only_topic_memberships() {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    for migration in sqlx::migrate!("./migrations")
        .iter()
        .filter(|m| m.version < 105)
    {
        sqlx::raw_sql(&migration.sql).execute(&pool).await.unwrap();
    }
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES('b','Bot','generic','a','test');
        INSERT INTO bot_messages(id,bot_id,kind,content) VALUES('root','b','user_input','start'),('reply','b','bot_reply','done');
        INSERT INTO bot_message_links(message_id,target_id) VALUES('reply','root');").execute(&pool).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0105_bot_topics.sql"))
        .execute(&pool)
        .await
        .unwrap();
    let insert =
        "INSERT INTO bot_topics(id,bot_id,root_message_id,title,color) VALUES(?,'b','root',?,?)";
    for (title, color) in [(" ", "blue"), ("ok", "black")] {
        assert!(
            sqlx::query(insert)
                .bind("invalid")
                .bind(title)
                .bind(color)
                .execute(&pool)
                .await
                .is_err()
        );
    }
    sqlx::query(insert)
        .bind("t")
        .bind("Topic")
        .bind("blue")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        sqlx::query(insert)
            .bind("duplicate")
            .bind("other")
            .bind("green")
            .execute(&pool)
            .await
            .is_err()
    );
    sqlx::query("INSERT INTO bot_topic_messages(topic_id,message_id,membership,message_timeline_ms)
        SELECT 't',id,CASE id WHEN 'root' THEN 'root' ELSE 'reply' END,timeline_ms FROM bot_messages").execute(&pool).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0106_bot_topic_management.sql"))
        .execute(&pool)
        .await
        .unwrap();
    let upgraded: (String, bool, bool, bool, i64) = sqlx::query_as(
        "SELECT status, pinned, pinned_at IS NULL, archived_at IS NULL,
         (SELECT count(*) FROM bot_topic_messages WHERE topic_id=t.id) FROM bot_topics t WHERE id='t'"
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(upgraded, ("open".into(), false, true, true, 2));
    assert!(
        sqlx::query("UPDATE bot_topics SET status='closed'")
            .execute(&pool)
            .await
            .is_err()
    );
    for migration in sqlx::migrate!("./migrations")
        .iter()
        .filter(|m| m.version > 106 && m.version < 142)
    {
        sqlx::raw_sql(&migration.sql).execute(&pool).await.unwrap();
    }
    sqlx::query("INSERT INTO bot_topics(id,bot_id,title) VALUES('direct','b','Direct'),('empty','b','Empty')")
        .execute(&pool).await.unwrap();
    let summary: (Option<String>, Option<String>) =
        sqlx::query_as("SELECT summary,summary_updated_at FROM bot_topics WHERE id='t'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(summary, (None, None));
    for (value, valid) in [
        (String::new(), false),
        ("界".repeat(500), true),
        ("界".repeat(501), false),
    ] {
        assert_eq!(
            sqlx::query("UPDATE bot_topics SET summary=? WHERE id='t'")
                .bind(value)
                .execute(&pool)
                .await
                .is_ok(),
            valid
        );
    }
    let retained: i64 =
        sqlx::query_scalar("SELECT count(*) FROM bot_topic_messages WHERE topic_id='t'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(retained, 2);
    sqlx::query("DELETE FROM bot_messages WHERE id='root'")
        .execute(&pool)
        .await
        .unwrap();
    let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM bot_topics),(SELECT count(*) FROM bot_topic_messages),(SELECT count(*) FROM bot_messages)").fetch_one(&pool).await.unwrap();
    assert_eq!(counts, (2, 0, 1));
}

#[tokio::test]
async fn stable_targets_survive_replacing_the_original_topic_session() {
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    for migration in sqlx::migrate!("./migrations")
        .iter()
        .filter(|m| m.version < 114)
    {
        sqlx::raw_sql(&migration.sql).execute(&pool).await.unwrap();
    }
    sqlx::raw_sql("
        INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES('b','Bot','generic','a','model');
        INSERT INTO bot_topics(id,bot_id,title,session_ref) VALUES('t','b','Test','topic:b:t:new');
        INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES
            ('old','generic','exited','bot','topic:b:t:old'),('main','generic','idle','bot','main:b:main');
        INSERT INTO bot_helpers(reference,bot_id,initiator_topic_session_id) VALUES ('helper:b:one','b','old'),('helper:b:two','b',NULL);
        INSERT INTO workflows(workflow_id,title,cwd,state,target_id) VALUES ('w','Work','/work','running','old'),('m','Main','/work','running','main');
    ").execute(&pool).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0114_topic_generations.sql"))
        .execute(&pool)
        .await
        .unwrap();
    let owners: Vec<Option<String>> =
        sqlx::query_scalar("SELECT initiator_topic_id FROM bot_helpers ORDER BY reference")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(owners, [Some("t".into()), None]);
    let workflows: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT target_kind,target_application_id,target_id FROM workflows ORDER BY workflow_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        workflows,
        [
            ("session".into(), None, "main".into()),
            ("application".into(), Some("bot_topic".into()), "b:t".into())
        ]
    );
}
