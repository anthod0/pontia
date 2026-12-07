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
    let upgraded: (String, bool, bool, bool, bool, i64) = sqlx::query_as(
        "SELECT status, pinned, pinned_at IS NULL, archived_at IS NULL, updated_at=last_activity_at,
         (SELECT count(*) FROM bot_topic_messages WHERE topic_id=t.id) FROM bot_topics t WHERE id='t'"
    ).fetch_one(&pool).await.unwrap();
    assert_eq!(upgraded, ("open".into(), false, true, true, true, 2));
    assert!(
        sqlx::query("UPDATE bot_topics SET status='closed'")
            .execute(&pool)
            .await
            .is_err()
    );
    sqlx::query("DELETE FROM bot_messages WHERE id='root'")
        .execute(&pool)
        .await
        .unwrap();
    let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM bot_topics),(SELECT count(*) FROM bot_topic_messages),(SELECT count(*) FROM bot_messages)").fetch_one(&pool).await.unwrap();
    assert_eq!(counts, (0, 0, 1));
}

#[tokio::test]
async fn upgrade_recovers_only_unambiguous_topic_no_reply_sources() {
    let db = connect_sqlite("sqlite::memory:").await.unwrap();
    for migration in sqlx::migrate!("./migrations")
        .iter()
        .filter(|m| m.version < 109)
    {
        sqlx::raw_sql(&migration.sql).execute(&db).await.unwrap();
    }
    sqlx::raw_sql(r#"INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES('b','Bot','generic','a','test');
        INSERT INTO bot_messages(id,bot_id,kind,content) VALUES ('root','b','user_input','topic'),('a','b','user_input','first'),('b','b','user_input','second');
        INSERT INTO bot_topics(id,bot_id,title,root_message_id) VALUES('topic','b','Topic','root');
        INSERT INTO bot_topic_messages(topic_id,message_id,membership,message_timeline_ms)
            SELECT 'topic',id,'reply',timeline_ms FROM bot_messages WHERE id!='root';
        INSERT INTO events(event_id,session_id,turn_id,source,client_type,occurred_at,event_type,payload) VALUES
          ('start','s','one','agent_adapter','generic','now','turn.started','{"native_turn_id":"native"}'),
          ('end','s','one','agent_adapter','generic','now','turn.completed','{}'),
          ('ack','s',NULL,'runtime_manager','generic','now','inbox.message_dispatched','{"correlation_id":"a","after_position":0,"native_turn_id":"native"}'),
          ('created','s','two','runtime_manager','generic','now','turn.created','{"metadata":{"correlation_id":"a"}}'),
          ('steered','s','two','runtime_manager','generic','now','inbox.message_dispatched','{"correlation_id":"b"}'),
          ('ambiguous','s','two','agent_adapter','generic','now','turn.completed','{}');
        INSERT INTO bot_no_reply_notices(id,bot_id,topic_id,turn_id,created_at,timeline_ms)
            VALUES ('end','b','topic','one','now',0),('ambiguous','b','topic','two','now',0);"#)
        .execute(&db).await.unwrap();
    sqlx::raw_sql(include_str!(
        "../migrations/0109_topic_no_reply_message.sql"
    ))
    .execute(&db)
    .await
    .unwrap();
    let ids: Vec<Option<String>> =
        sqlx::query_scalar("SELECT message_id FROM bot_no_reply_notices ORDER BY id")
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(ids, [None, Some("a".into())]);
}
