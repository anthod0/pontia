use pontia_storage_sqlite::{connect_sqlite, run_migrations};

#[tokio::test]
async fn peer_threads_are_separate_from_user_chat_and_follow_bot_deletion() {
    let db = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&db).await.unwrap();
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES
        ('a','Atlas','pi','default','test'),('b','Other','pi','default','test');
        INSERT INTO bot_peer_messages(id,thread_id,reply_to_id,from_bot_id,to_bot_id,content,hop,last_user_message_id) VALUES
        ('p','p',NULL,'a','b','question',1,''),('r','p','p','b','a','answer',2,'');")
        .execute(&db).await.unwrap();
    let messages: i64 = sqlx::query_scalar("SELECT count(*) FROM bot_messages")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(messages, 0);
    assert!(
        sqlx::query("UPDATE bot_peer_messages SET hop=0")
            .execute(&db)
            .await
            .is_err()
    );
    sqlx::query("DELETE FROM bots WHERE bot_id='b'")
        .execute(&db)
        .await
        .unwrap();
    let peers: i64 = sqlx::query_scalar("SELECT count(*) FROM bot_peer_messages")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(peers, 0);
}

#[tokio::test]
async fn upgrade_preserves_peer_replies_and_constrains_topic_endpoints_to_the_owner() {
    let db = connect_sqlite("sqlite::memory:").await.unwrap();
    for migration in sqlx::migrate!("./migrations")
        .iter()
        .filter(|m| m.version < 108)
    {
        sqlx::raw_sql(&migration.sql).execute(&db).await.unwrap();
    }
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES
        ('a','Atlas','pi','default','test'),('b','Other','pi','default','test');
        INSERT INTO bot_peer_messages(id,thread_id,reply_to_id,from_bot_id,to_bot_id,content,hop,last_user_message_id) VALUES
        ('p','p',NULL,'a','b','question',1,''),('r','p','p','b','a','answer',2,'');
        INSERT INTO bot_messages(id,bot_id,kind,content) VALUES ('root','a','user_input','root');
        INSERT INTO bot_topics(id,bot_id,title,root_message_id) VALUES ('t','a','topic','root');")
        .execute(&db).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0108_topic_peer_messages.sql"))
        .execute(&db)
        .await
        .unwrap();
    let reply: (String,String,String,i64) = sqlx::query_as("SELECT thread_id,reply_to_id,content,hop FROM bot_peer_messages WHERE id='r' AND from_topic_id IS NULL AND to_topic_id IS NULL").fetch_one(&db).await.unwrap();
    assert_eq!(reply, ("p".into(), "p".into(), "answer".into(), 2));
    for (from, to, src, dst, allowed) in [
        ("a", "a", None, None, false),
        ("a", "b", Some("t"), None, false),
        ("a", "a", Some("t"), Some("t"), false),
        ("b", "b", None, Some("t"), false),
        ("a", "a", None, Some("t"), true),
        ("a", "a", Some("t"), None, true),
    ] {
        let result = sqlx::query("INSERT INTO bot_peer_messages(id,thread_id,from_bot_id,to_bot_id,from_topic_id,to_topic_id,content,hop,last_user_message_id) VALUES (hex(randomblob(16)),'thread',?,?,?,?,'message',1,'')")
            .bind(from).bind(to).bind(src).bind(dst).execute(&db).await;
        assert_eq!(result.is_ok(), allowed, "{from} {src:?} -> {to} {dst:?}");
    }
    // A valid spoke cannot continue a cross-Bot thread, even under its thread ID.
    assert!(sqlx::query("INSERT INTO bot_peer_messages(id,thread_id,reply_to_id,from_bot_id,to_bot_id,to_topic_id,content,hop,last_user_message_id)
        VALUES ('wrong','p','p','a','a','t','crossed endpoints',2,'')").execute(&db).await.is_err());
}

#[tokio::test]
async fn endpoint_upgrade_preserves_existing_threads_and_rejects_swapped_topic_owners() {
    let db = connect_sqlite("sqlite::memory:").await.unwrap();
    for migration in sqlx::migrate!("./migrations")
        .iter()
        .filter(|m| m.version < 121)
    {
        sqlx::raw_sql(&migration.sql).execute(&db).await.unwrap();
    }
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES
        ('a','A','pi','default','test'),('b','B','pi','default','test');
        INSERT INTO bot_topics(id,bot_id,title) VALUES ('x','a','X'),('y','b','Y'),('z','a','Z');
        INSERT INTO bot_peer_messages(id,thread_id,reply_to_id,from_bot_id,to_bot_id,from_topic_id,to_topic_id,content,hop,last_user_message_id,delivery_status,failure) VALUES
        ('p','p',NULL,'a','a',NULL,'x','ask',1,'u','accepted',NULL),
        ('r','p','p','a','a','x',NULL,'reply',2,'u','failed','failure detail');")
        .execute(&db).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/0121_peer_endpoints.sql"))
        .execute(&db)
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../migrations/0124_peer_hop_limit.sql"))
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE bot_peer_messages SET hop=10 WHERE id='r'")
        .execute(&db)
        .await
        .unwrap();
    assert!(
        sqlx::query("UPDATE bot_peer_messages SET hop=11 WHERE id='r'")
            .execute(&db)
            .await
            .is_err()
    );
    let reply: (String, String, String, String) = sqlx::query_as(
        "SELECT thread_id,reply_to_id,from_topic_id,failure FROM bot_peer_messages WHERE id='r'",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(
        reply,
        ("p".into(), "p".into(), "x".into(), "failure detail".into())
    );
    sqlx::raw_sql("INSERT INTO bot_peer_messages(id,thread_id,reply_to_id,from_bot_id,to_bot_id,from_topic_id,to_topic_id,content,hop,last_user_message_id) VALUES
        ('q','q',NULL,'a','b','x','y','ask',1,'u'),
        ('s','q','q','b','a','y','x','reply',2,'u');").execute(&db).await.unwrap();
    for (from, to, src, dst) in [
        ("b", "a", "x", "y"),
        ("b", "a", "y", "z"),
        ("a", "a", "x", "x"),
    ] {
        assert!(sqlx::query("INSERT INTO bot_peer_messages(id,thread_id,reply_to_id,from_bot_id,to_bot_id,from_topic_id,to_topic_id,content,hop,last_user_message_id)
            VALUES ('bad','q','q',?,?,?,?,'bad',2,'u')").bind(from).bind(to).bind(src).bind(dst).execute(&db).await.is_err());
    }
    assert!(
        sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(&db)
            .await
            .unwrap()
            .is_empty()
    );
}
