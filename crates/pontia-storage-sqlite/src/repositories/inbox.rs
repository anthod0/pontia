use pontia_core::Result;
use sqlx::SqlitePool;

use crate::models::inbox::InboxMessageRow;

pub enum InboxPriority {
    Normal = 0,
    Interrupt = 1,
}

pub struct NewInboxMessage<'a> {
    pub message_id: &'a str,
    pub session_id: &'a str,
    pub input: &'a str,
    pub priority: InboxPriority,
    pub metadata: &'a str,
}

#[derive(Debug, Clone)]
pub struct SqliteInboxRepository {
    pool: SqlitePool,
}

impl SqliteInboxRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn enqueue(&self, message: NewInboxMessage<'_>) -> Result<bool> {
        Ok(sqlx::query(
            "INSERT INTO inbox_messages (message_id,session_id,input_summary,metadata,priority) VALUES (?,?,?,?,?) ON CONFLICT(message_id) DO NOTHING",
        )
        .bind(message.message_id)
        .bind(message.session_id)
        .bind(message.input)
        .bind(message.metadata)
        .bind(message.priority as i64)
        .execute(&self.pool)
        .await?
        .rows_affected()
            == 1)
    }

    pub async fn list_messages(&self, session_id: &str) -> Result<Vec<InboxMessageRow>> {
        Ok(sqlx::query_as::<_, InboxMessageRow>(
            "SELECT message_id,session_id,input_summary,metadata,created_at FROM inbox_messages WHERE session_id=? ORDER BY priority DESC,created_at,rowid",
        )
        .bind(session_id)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn get_message(
        &self,
        session_id: &str,
        message_id: &str,
    ) -> Result<Option<InboxMessageRow>> {
        Ok(sqlx::query_as::<_, InboxMessageRow>(
            "SELECT message_id,session_id,input_summary,metadata,created_at FROM inbox_messages WHERE session_id=? AND message_id=?",
        )
        .bind(session_id)
        .bind(message_id)
        .fetch_optional(&self.pool)
        .await?)
    }

    pub async fn next_messages(
        &self,
        session_id: &str,
        limit: i64,
    ) -> Result<Vec<InboxMessageRow>> {
        Ok(sqlx::query_as::<_, InboxMessageRow>(
            "SELECT message_id,session_id,input_summary,metadata,created_at FROM inbox_messages
             WHERE session_id=?1 AND priority=(SELECT MAX(priority) FROM inbox_messages WHERE session_id=?1)
             ORDER BY created_at,rowid LIMIT ?2",
        )
        .bind(session_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn has_pending_input(&self, session_id: &str) -> Result<bool> {
        Ok(
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM inbox_messages WHERE session_id=?)")
                .bind(session_id)
                .fetch_one(&self.pool)
                .await?,
        )
    }

    pub async fn remove_batch(&self, session_id: &str, ids: &[String]) -> Result<()> {
        sqlx::query("DELETE FROM inbox_messages WHERE session_id=? AND message_id IN (SELECT value FROM json_each(?))")
            .bind(session_id)
            .bind(sqlx::types::Json(ids))
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn remove(&self, session_id: &str, message_id: &str) -> Result<u64> {
        Ok(
            sqlx::query("DELETE FROM inbox_messages WHERE session_id=? AND message_id=?")
                .bind(session_id)
                .bind(message_id)
                .execute(&self.pool)
                .await?
                .rows_affected(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{connect_sqlite, run_migrations};

    async fn pool() -> (sqlx::SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("inbox.db");
        let database_url = format!("sqlite://{}", db_path.display());
        let db = connect_sqlite(&database_url).await.expect("connect");
        run_migrations(&db).await.expect("migrate");
        (db, dir)
    }

    #[tokio::test]
    async fn priority_then_timestamp_then_rowid_determine_list_and_dispatch_order() {
        let (pool, _root) = pool().await;
        sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state) VALUES ('s','pi','busy');
            INSERT INTO inbox_messages(message_id,session_id,input_summary,created_at,priority) VALUES
              ('normal','s','task','1',0),
              ('later','s','task','3',1),
              ('z','s','task','2',1),
              ('a','s','task','2',1);")
            .execute(&pool).await.unwrap();
        let repository = SqliteInboxRepository::new(pool);
        let rows = repository.list_messages("s").await.unwrap();
        let expected = ["z", "a", "later", "normal"];
        assert_eq!(
            rows.iter()
                .map(|r| r.message_id.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        let batch = repository.next_messages("s", 16).await.unwrap();
        assert_eq!(
            batch
                .iter()
                .map(|r| r.message_id.as_str())
                .collect::<Vec<_>>(),
            expected[..3]
        );
        for id in expected {
            assert_eq!(
                repository.next_messages("s", 1).await.unwrap()[0].message_id,
                id
            );
            repository.remove("s", id).await.unwrap();
        }
    }

    #[tokio::test]
    async fn removes_sent_messages_from_the_queue() {
        let (pool, _test_root) = pool().await;
        sqlx::query(
            "INSERT INTO sessions (session_id,client_type,state) VALUES ('session','pi','idle')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let repository = SqliteInboxRepository::new(pool);
        repository
            .enqueue(NewInboxMessage {
                message_id: "message",
                session_id: "session",
                input: "input",
                metadata: "{}",
                priority: InboxPriority::Normal,
            })
            .await
            .unwrap();

        assert_eq!(repository.remove("session", "message").await.unwrap(), 1);
        assert!(!repository.has_pending_input("session").await.unwrap());
    }
}
