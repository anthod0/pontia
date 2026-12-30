use pontia_storage_sqlite::run_migrations;
use sqlx::{SqlitePool, sqlite::SqlitePoolOptions};

async fn before_threads() -> SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let mut old = sqlx::migrate!("./migrations");
    old.migrations.to_mut().retain(|m| m.version < 142);
    let mut conn = pool.acquire().await.unwrap();
    sqlx::query("PRAGMA foreign_keys=OFF")
        .execute(&mut *conn)
        .await
        .unwrap();
    old.run(&mut *conn).await.unwrap();
    sqlx::query("PRAGMA foreign_keys=ON")
        .execute(&mut *conn)
        .await
        .unwrap();
    pool
}

#[tokio::test]
async fn backfills_a_long_chain_without_scanning_all_message_pairs() {
    let pool = before_threads().await;
    let mut conn = pool.acquire().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO bots(bot_id,name,client_type,client_key,model)
         VALUES ('b','Bot','generic','a','test');
         WITH RECURSIVE chain(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM chain WHERE n<1024)
         INSERT INTO bot_messages(rowid,id,bot_id,kind,content)
         SELECT n,'m'||n,'b','user_input','message' FROM chain;
         INSERT INTO bot_message_links(message_id,target_id)
         SELECT id,'m'||(rowid-1) FROM bot_messages WHERE rowid>1;",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    // Limit SQLite VM instructions per statement so the test is independent of CPU speed.
    conn.lock_handle()
        .await
        .unwrap()
        .set_progress_handler(2_000_000, || false);
    drop(conn);
    run_migrations(&pool).await.unwrap();
    let counts: (i64, i64) =
        sqlx::query_as("SELECT count(thread_id), count(DISTINCT thread_id) FROM bot_messages")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(counts, (1024, 1));
}

#[tokio::test]
async fn merges_only_in_scope_components_and_preserves_search() {
    let pool = before_threads().await;
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES
            ('b','Bot','generic','a','test'),('c','Other','generic','a','test');
        INSERT INTO bot_messages(rowid,id,bot_id,kind,content) VALUES
            (7,'a','b','user_input','needle'),(9,'b','b','bot_reply','second'),
            (12,'c','b','user_input','third'),(13,'d','b','user_input','fourth'),
            (14,'e','b','user_input','topic'),(15,'f','b','bot_reply','topic'),
            (16,'g','b','user_input','other topic'),(17,'h','c','user_input','other bot'),
            (21,'i','b','user_input','alone');
        INSERT INTO bot_topics(id,bot_id,root_message_id,title) VALUES ('t','b','a','One'),('u','b','b','Two');
        INSERT INTO bot_topic_messages(topic_id,message_id,membership,message_timeline_ms) VALUES
            ('t','a','root',0),('t','e','reply',0),('t','f','reply',0),('u','g','reply',0);
        INSERT INTO bot_message_links VALUES ('b','a'),('c','a'),('d','b'),('d','c'),
            ('e','a'),('f','e'),('g','f'),('h','a');
        INSERT INTO bot_message_fts(rowid,content) VALUES (7,'needle');
        DELETE FROM bot_message_fts_pending WHERE message_rowid=7;").execute(&pool).await.unwrap();
    run_migrations(&pool).await.unwrap();
    let query = "SELECT thread_id FROM bot_messages ORDER BY id";
    let keys: Vec<Option<String>> = sqlx::query_scalar(query).fetch_all(&pool).await.unwrap();
    for key in [&keys[0], &keys[4]] {
        let uuid =
            uuid::Uuid::parse_str(key.as_ref().unwrap().strip_prefix("bthr_").unwrap()).unwrap();
        assert_eq!(uuid.get_version_num(), 7);
    }
    assert_eq!(keys[..4], vec![keys[0].clone(); 4]);
    assert_ne!(keys[0], keys[4]);
    assert_eq!(keys[4], keys[5]);
    assert_eq!(keys[6..], [None, None, None]);
    run_migrations(&pool).await.unwrap();
    assert_eq!(
        keys,
        sqlx::query_scalar::<_, Option<String>>(query)
            .fetch_all(&pool)
            .await
            .unwrap()
    );
    let intact:bool=sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM sqlite_master WHERE name='bot_message_links')
        AND NOT EXISTS(SELECT 1 FROM pragma_table_info('bot_messages') WHERE name='link_source')
        AND EXISTS(SELECT 1 FROM bot_message_fts JOIN bot_messages m ON m.rowid=bot_message_fts.rowid
            WHERE bot_message_fts MATCH 'needle' AND m.id='a' AND m.rowid=7)
        AND EXISTS(SELECT 1 FROM bot_message_fts_pending WHERE message_rowid=21)").fetch_one(&pool).await.unwrap();
    assert!(intact);
    sqlx::raw_sql("UPDATE bot_messages SET content='updated' WHERE id='a';
        DELETE FROM bot_messages WHERE id='i';
        INSERT INTO bot_messages(rowid,id,bot_id,kind,content) VALUES(30,'new','b','user_input','new');").execute(&pool).await.unwrap();
    let pending: Vec<i64> =
        sqlx::query_scalar("SELECT message_rowid FROM bot_message_fts_pending ORDER BY 1")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(pending, [7, 9, 12, 13, 14, 15, 16, 17, 30]);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM bot_message_fts")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
}
