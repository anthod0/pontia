use super::{Activity, ConversationService, ConversationUpdate, Notice};
use pontia_agent_control::{EventScope, queries::TimePage};
use pontia_core::Result;
use sqlx::FromRow;

#[derive(FromRow)]
pub(super) struct TimedNotice {
    pub(super) timeline_ms: i64,
    #[sqlx(flatten)]
    pub(super) notice: Notice,
}

#[derive(FromRow)]
struct ReplyCheck {
    message_id: String,
    session_id: String,
    turn_id: Option<String>,
    event_position: i64,
    dispatch_after: Option<i64>,
    native_turn_id: Option<String>,
}

impl ConversationService {
    pub(super) async fn track_user_delivery(
        &self,
        bot: &str,
        topic: Option<&str>,
        session: &str,
        message: &str,
        position: i64,
    ) -> Result<()> {
        // Capture before calling the client: a fast reply may commit before delivery returns.
        sqlx::query("INSERT INTO bot_reply_checks(message_id,bot_id,topic_id,session_id,event_position,reply_watermark)
            SELECT ?, ?, ?, ?, ?, coalesce(max(rowid),0) FROM bot_messages WHERE bot_id=? AND kind='bot_reply'")
            .bind(message).bind(bot).bind(topic).bind(session).bind(position).bind(bot).execute(&self.control.db()).await?;
        Ok(())
    }

    pub(super) async fn drop_reply_check(&self, message: &str) -> Result<()> {
        sqlx::query("DELETE FROM bot_reply_checks WHERE message_id=?")
            .bind(message)
            .execute(&self.control.db())
            .await?;
        Ok(())
    }

    // Replay committed events under the delivery gate, including events missed during restart.
    pub(super) async fn settle_reply_checks(&self, bot: &str, activity: &Activity) -> Result<()> {
        let checks: Vec<ReplyCheck> =
            sqlx::query_as("SELECT * FROM bot_reply_checks WHERE bot_id=? AND topic_id IS ?")
                .bind(bot)
                .bind(activity.topic_id.as_deref())
                .fetch_all(&self.control.db())
                .await?;
        if checks.is_empty() {
            return Ok(());
        }
        for check in checks {
            self.settle_reply_check(bot, activity, check).await?;
        }
        if let Some(topic) = &activity.topic_id {
            sqlx::query(
                "UPDATE bot_topics SET awaiting_reply=0 WHERE id=? AND NOT EXISTS
                (SELECT 1 FROM bot_reply_checks WHERE bot_id=? AND topic_id=?)",
            )
            .bind(topic)
            .bind(bot)
            .bind(topic)
            .execute(&self.control.db())
            .await?;
        }
        Ok(())
    }

    async fn settle_reply_check(
        &self,
        bot: &str,
        activity: &Activity,
        mut check: ReplyCheck,
    ) -> Result<()> {
        let scope = EventScope::Session(check.session_id.clone());
        let mut events = self
            .control
            .events()
            .tail(scope.clone(), check.event_position, true);
        let previous = check.event_position;
        while let Some(event) = events.next().await? {
            check.event_position = event.position;
            match event.event_type.as_str() {
                "turn.created" if check.dispatch_after.is_none() && check.turn_id.is_none() => {
                    let payload: serde_json::Value = serde_json::from_str(&event.payload)?;
                    if payload["metadata"]["correlation_id"].as_str() == Some(&check.message_id) {
                        check.turn_id = event.turn_id;
                    }
                }
                "inbox.message_dispatched" if check.dispatch_after.is_none() => {
                    let payload: serde_json::Value = serde_json::from_str(&event.payload)?;
                    if payload["correlation_id"].as_str() != Some(&check.message_id) {
                        continue;
                    }
                    let after = payload["after_position"].as_i64().ok_or_else(|| {
                        pontia_core::Error::Domain("Missing dispatch position".into())
                    })?;
                    check.dispatch_after = Some(after);
                    check.turn_id = event.turn_id;
                    check.native_turn_id = payload["native_turn_id"].as_str().map(str::to_owned);
                    // The client may have reported both the start and the end before acknowledging input.
                    events = self.control.events().tail(scope.clone(), after, true);
                    check.event_position = after;
                }
                "turn.started" if check.dispatch_after.is_some() && check.turn_id.is_none() => {
                    // A native-owned start returns either a native ID or an acknowledgement before
                    // its first Turn. The dispatch boundary is taken under the inbox actor lock.
                    let payload: serde_json::Value = serde_json::from_str(&event.payload)?;
                    if check
                        .native_turn_id
                        .as_deref()
                        .is_none_or(|id| payload["native_turn_id"] == id)
                    {
                        check.turn_id = event.turn_id;
                    }
                }
                "turn.completed" if check.turn_id.is_some() && check.turn_id == event.turn_id => {
                    let inserted = sqlx::query("INSERT INTO bot_no_reply_notices(id,bot_id,topic_id,message_id,turn_id,created_at,timeline_ms)
                        SELECT ?, ?, ?, ?, ?, ?, CAST(round(unixepoch(?, 'subsec') * 1000) AS INTEGER)
                        WHERE NOT EXISTS (SELECT 1 FROM bot_reply_check_replies r
                          JOIN bot_messages m ON m.id=r.reply_id JOIN bot_reply_checks c ON c.message_id=r.check_id
                          WHERE r.check_id=? AND m.rowid > c.reply_watermark
                            AND r.event_position >= ? AND (r.event_position < ? OR c.topic_id IS NOT NULL))
                        ON CONFLICT(turn_id) DO NOTHING")
                        .bind(&event.event_id).bind(bot).bind(activity.topic_id.as_deref()).bind(activity.topic_id.as_ref().map(|_| &check.message_id)).bind(&check.turn_id).bind(&event.created_at).bind(&event.created_at)
                        .bind(&check.message_id).bind(check.dispatch_after).bind(event.position)
                        .execute(&self.control.db()).await?;
                    if inserted.rows_affected() != 0 {
                        activity.notify(match &activity.topic_id {
                            Some(topic_id) => ConversationUpdate::TopicNoReply {
                                topic_id: topic_id.clone(),
                                message_id: check.message_id.clone(),
                            },
                            None => ConversationUpdate::Changed,
                        });
                    }
                    return self.drop_reply_check(&check.message_id).await;
                }
                "turn.failed" | "turn.interrupted" | "turn.dispatch_failed"
                    if check.turn_id.is_some() && check.turn_id == event.turn_id =>
                {
                    return self.drop_reply_check(&check.message_id).await;
                }
                "session.error" | "session.exited" => {
                    return self.drop_reply_check(&check.message_id).await;
                }
                _ => (),
            }
        }
        if check.event_position != previous {
            sqlx::query("UPDATE bot_reply_checks SET event_position=?,dispatch_after=?,turn_id=?,native_turn_id=? WHERE message_id=?")
                .bind(check.event_position).bind(check.dispatch_after).bind(check.turn_id).bind(check.native_turn_id)
                .bind(check.message_id).execute(&self.control.db()).await?;
        }
        Ok(())
    }

    pub(super) async fn no_reply_notices(
        &self,
        bot: &str,
        page: TimePage<'_>,
        limit: i64,
        id: Option<&str>,
    ) -> Result<Vec<TimedNotice>> {
        let mut q = sqlx::QueryBuilder::new(
            "SELECT timeline_ms, id, 'bot.no_reply' AS kind, created_at, reloaded FROM bot_no_reply_notices WHERE topic_id IS NULL AND bot_id=",
        );
        q.push_bind(bot);
        if let Some(id) = id {
            q.push(" AND id=").push_bind(id);
        }
        if let TimePage::Before(ms, id) | TimePage::After(ms, id) = page {
            q.push(if matches!(page, TimePage::After(..)) {
                " AND (timeline_ms,id) > ("
            } else {
                " AND (timeline_ms,id) < ("
            });
            q.push_bind(ms).push(",").push_bind(id).push(")");
        }
        q.push(if matches!(page, TimePage::After(..)) {
            " ORDER BY timeline_ms,id LIMIT "
        } else {
            " ORDER BY timeline_ms DESC,id DESC LIMIT "
        })
        .push_bind(limit);
        Ok(q.build_query_as().fetch_all(&self.control.db()).await?)
    }
}
