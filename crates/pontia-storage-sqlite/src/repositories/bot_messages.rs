use pontia_core::Result;
use sqlx::SqliteConnection;

/// Visibility of a bot_messages row aliased as m when topic replies are hidden.
pub const VISIBLE_WITHOUT_TOPIC_REPLIES: &str =
    "(NOT EXISTS (SELECT 1 FROM bot_topic_messages WHERE message_id=m.id AND membership='reply')
      OR EXISTS (SELECT 1 FROM bot_topic_messages WHERE message_id=m.id AND membership!='reply'))";

pub async fn hidden_topic_reply_count(conn: &mut SqliteConnection, bot_id: &str) -> Result<u64> {
    Ok(sqlx::query_scalar(&format!(
        "SELECT count(*) FROM bot_messages m WHERE m.bot_id = ? AND NOT {VISIBLE_WITHOUT_TOPIC_REPLIES}"
    ))
    .bind(bot_id)
    .fetch_one(conn)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn counts_each_reply_only_message_once_for_its_bot() {
        let pool = crate::connect_sqlite("sqlite::memory:").await.unwrap();
        crate::run_migrations(&pool).await.unwrap();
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
        assert_eq!(hidden_topic_reply_count(&mut conn, "a").await.unwrap(), 1);
    }
}
