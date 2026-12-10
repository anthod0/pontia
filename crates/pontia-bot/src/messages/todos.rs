use super::{BotMessage, MESSAGE_COLUMNS, MessageService, Todo};
use pontia_core::{Error, Result};
use serde::Serialize;

#[derive(Serialize)]
pub struct TodoList {
    pub open: Vec<BotMessage>,
    pub recently_resolved: Vec<BotMessage>,
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoAction {
    Resolve,
    Mark,
}

const MAIN_CHAT_MEMBERSHIP_FILTER: &str =
    "NOT EXISTS (SELECT 1 FROM bot_topic_messages tm WHERE tm.message_id = m.id)";

pub enum TodoScope<'a> {
    All,
    Main,
    Topic(&'a str),
}

impl MessageService {
    pub(crate) async fn open_todo_counts(&self, bot_id: &str) -> Result<(i64, i64)> {
        Ok(sqlx::query_as(&format!(
            "SELECT count(*), count(*) FILTER (WHERE {MAIN_CHAT_MEMBERSHIP_FILTER})
             FROM bot_todos t JOIN bot_messages m ON m.id = t.message_id
            WHERE m.bot_id = ? AND t.state = 'open'"
        ))
        .bind(bot_id)
        .fetch_one(&self.pool)
        .await?)
    }

    pub(crate) async fn todos(&self, bot_id: &str, scope: TodoScope<'_>) -> Result<TodoList> {
        let mut tx = self.pool.begin().await?;
        let topic = match scope {
            TodoScope::Topic(id) => Some(id),
            _ => None,
        };
        if let Some(id) = topic
            && !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM bot_topics WHERE bot_id=? AND id=?)",
            )
            .bind(bot_id)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?
        {
            return Err(Error::NotFound(format!("Topic {id} not found")));
        }
        let query = format!(
            "SELECT {MESSAGE_COLUMNS} FROM bot_messages m JOIN bot_todos t ON t.message_id = m.id
             WHERE m.bot_id = ?1 AND (NOT ?2 OR {MAIN_CHAT_MEMBERSHIP_FILTER})
             AND (?3 IS NULL OR EXISTS (
                SELECT 1 FROM bot_topic_messages tm WHERE tm.message_id=m.id AND tm.topic_id=?3
             ))"
        );
        let mut open: Vec<BotMessage> = sqlx::query_as(&format!(
            "{query} AND t.state = 'open' ORDER BY t.opened_at DESC, m.id DESC"
        ))
        .bind(bot_id)
        .bind(matches!(scope, TodoScope::Main))
        .bind(topic)
        .fetch_all(&mut *tx)
        .await?;
        let mut recently_resolved: Vec<BotMessage> = sqlx::query_as(&format!(
            "{query} AND t.state = 'done' ORDER BY t.resolved_at DESC, m.id DESC LIMIT 20"
        ))
        .bind(bot_id)
        .bind(matches!(scope, TodoScope::Main))
        .bind(topic)
        .fetch_all(&mut *tx)
        .await?;
        super::hydrate_messages_topics(
            &mut tx,
            open.iter_mut().chain(&mut recently_resolved).collect(),
        )
        .await?;
        tx.commit().await?;
        Ok(TodoList {
            open,
            recently_resolved,
        })
    }

    pub(crate) async fn resolve_quoted_todo(
        &self,
        reply: &BotMessage,
    ) -> Result<Option<BotMessage>> {
        let Some(crate::quote::Target(target)) = crate::quote::user_input(&reply.content).1 else {
            return Ok(None);
        };
        let mut tx = self.pool.begin().await?;
        let updated = sqlx::query(
            "UPDATE bot_todos SET state='done', resolved_by='user', resolved_message_id=?,
                resolved_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
             WHERE state='open' AND message_id IN (SELECT id FROM bot_messages WHERE id=? AND bot_id=?)",
        )
        .bind(&reply.id)
        .bind(&target)
        .bind(&reply.bot_id)
        .execute(&mut *tx)
        .await?;
        let mut message = if updated.rows_affected() == 1 {
            Some(
                sqlx::query_as(&format!(
                    "SELECT {MESSAGE_COLUMNS} FROM bot_messages m WHERE m.id=?"
                ))
                .bind(target)
                .fetch_one(&mut *tx)
                .await?,
            )
        } else {
            None
        };
        if let Some(m) = &mut message {
            super::hydrate_messages_topics(&mut tx, vec![m]).await?;
        }
        tx.commit().await?;
        Ok(message)
    }

    pub(crate) async fn change_todo(
        &self,
        bot_id: &str,
        id: &str,
        action: TodoAction,
        actor: &str,
        topic: Option<&str>,
    ) -> Result<(BotMessage, bool, Option<Todo>)> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let query =
            format!("SELECT {MESSAGE_COLUMNS} FROM bot_messages m WHERE m.bot_id = ? AND m.id = ?");
        let mut message: BotMessage = sqlx::query_as(&query)
            .bind(bot_id)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Bot message {id} not found")))?;
        if let Some(topic) = topic
            && !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM bot_topic_messages WHERE message_id=? AND topic_id=?)",
            )
            .bind(id)
            .bind(topic)
            .fetch_one(&mut *tx)
            .await?
        {
            return Err(Error::NotFound(format!("Bot message {id} not found")));
        }
        if message.status != super::MessageStatus::Normal {
            return Err(Error::StateConflict(
                "Retry the failed message first".into(),
            ));
        }
        let previous = message.todo.clone();
        let open = matches!(previous, Some(Todo::Open { .. }));
        let changed = open != matches!(action, TodoAction::Mark);
        if changed {
            let update = match action {
                TodoAction::Mark => "INSERT INTO bot_todos(opened_by,message_id,state) VALUES (?,?,'open')
                    ON CONFLICT(message_id) DO UPDATE SET state='open', opened_by=excluded.opened_by,
                    opened_at=excluded.opened_at, resolved_by=NULL, resolved_at=NULL, resolved_message_id=NULL",
                TodoAction::Resolve => "UPDATE bot_todos SET state='done', resolved_by=?,
                    resolved_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE message_id=?",
            };
            sqlx::query(update)
                .bind(actor)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            message = sqlx::query_as(&query)
                .bind(bot_id)
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        }
        super::hydrate_messages_topics(&mut tx, vec![&mut message]).await?;
        tx.commit().await?;
        Ok((message, changed, previous))
    }
}
