use super::{BotMessage, MESSAGE_COLUMNS, MessageService, MessageStatus, hydrate_messages_topics};
use pontia_core::{Error, Result};

impl MessageService {
    pub(crate) async fn bookmarks(&self, bot_id: &str) -> Result<Vec<BotMessage>> {
        let mut tx = self.pool.begin().await?;
        let mut messages: Vec<BotMessage> = sqlx::query_as(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM bot_messages m WHERE bot_id=? AND bookmarked_at IS NOT NULL
             ORDER BY bookmarked_at DESC, id DESC"
        )).bind(bot_id).fetch_all(&mut *tx).await?;
        hydrate_messages_topics(&mut tx, messages.iter_mut().collect()).await?;
        tx.commit().await?;
        Ok(messages)
    }

    pub(crate) async fn change_bookmark(
        &self,
        bot_id: &str,
        id: &str,
        marked: bool,
    ) -> Result<(BotMessage, bool)> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let mut message: BotMessage = sqlx::query_as(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM bot_messages m WHERE bot_id=? AND id=?"
        ))
        .bind(bot_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Error::NotFound(format!("Bot message {id} not found")))?;
        if message.status != MessageStatus::Normal {
            return Err(Error::StateConflict(
                "Retry the failed message first".into(),
            ));
        }
        let changed = marked != message.bookmarked_at.is_some();
        if changed {
            message.bookmarked_at = sqlx::query_scalar(
                "UPDATE bot_messages SET bookmarked_at=CASE WHEN ? THEN strftime('%Y-%m-%dT%H:%M:%fZ','now') END
                 WHERE id=? RETURNING bookmarked_at"
            ).bind(marked).bind(id).fetch_one(&mut *tx).await?;
        }
        hydrate_messages_topics(&mut tx, vec![&mut message]).await?;
        tx.commit().await?;
        Ok((message, changed))
    }
}
