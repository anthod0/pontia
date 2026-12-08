/// Visibility of a bot_messages row aliased as m on the main timeline.
pub(crate) const VISIBLE_WITHOUT_TOPIC_REPLIES: &str =
    "(NOT EXISTS (SELECT 1 FROM bot_topic_messages WHERE message_id=m.id AND membership='reply')
      OR EXISTS (SELECT 1 FROM bot_topic_messages WHERE message_id=m.id AND membership!='reply'))";

#[cfg(test)]
mod tests {
    use super::*;
    use pontia_storage_sqlite::{connect_sqlite, run_migrations};

    #[tokio::test]
    async fn main_timeline_includes_unassigned_messages_and_any_root_or_context() {
        let pool = connect_sqlite("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        let mut conn = pool.acquire().await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES
                ('a','A','generic','a','test'), ('b','B','generic','b','test');
             INSERT INTO bot_messages(id,bot_id,kind,content) VALUES
                ('first','a','user_input','first'), ('second','a','user_input','second'),
                ('context','a','bot_reply','context'), ('hidden','a','bot_reply','hidden'),
                ('outside','a','bot_reply','outside'), ('foreign','b','user_input','foreign'),
                ('foreign-reply','b','bot_reply','foreign reply');
             INSERT INTO bot_topics(id,bot_id,root_message_id,title) VALUES
                ('one','a','first','One'), ('two','a','second','Two'), ('three','b','foreign','Three');
             INSERT INTO bot_topic_messages(topic_id,message_id,membership,message_timeline_ms) VALUES
                ('one','first','root',0), ('two','first','reply',0), ('two','second','root',0),
                ('one','context','context',0), ('two','context','reply',0),
                ('one','hidden','reply',0), ('two','hidden','reply',0),
                ('three','foreign','root',0), ('three','foreign-reply','reply',0);",
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        let visible: Vec<String> = sqlx::query_scalar(&format!(
            "SELECT id FROM bot_messages m WHERE bot_id='a' AND {VISIBLE_WITHOUT_TOPIC_REPLIES} ORDER BY id"
        ))
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(visible, ["context", "first", "outside", "second"]);
    }
}
