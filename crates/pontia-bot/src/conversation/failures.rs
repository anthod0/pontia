use super::{ConversationService, ConversationUpdate, NOTICE_EVENTS, Notice};
use crate::{identity::BotRole, session_reference::BotSessionRef};
use pontia_agent_control::{
    DurableSubscription, EventScope, PositionedEvent, SubscriptionConfig, queries::TimePage,
};
use pontia_core::{Result, domain::FailureInfo};
use sqlx::{QueryBuilder, SqliteExecutor};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

impl ConversationService {
    pub async fn register_failures(&self) -> Result<DurableSubscription> {
        let mut config = SubscriptionConfig::new("bot.conversation_failures");
        config.scope = EventScope::Application("bot".into());
        config.event_types = NOTICE_EVENTS.iter().map(ToString::to_string).collect();
        let service = self.clone();
        self.control
            .events()
            .register_durable(config, move |event| {
                let service = service.clone();
                async move { service.record_event_failure(event).await }
            })
            .await
    }

    async fn record_event_failure(&self, event: PositionedEvent) -> Result<()> {
        let Some(owner) = event
            .application_ref
            .as_deref()
            .and_then(BotSessionRef::parse)
        else {
            return Ok(());
        };
        if !matches!(owner.role, BotRole::Bot | BotRole::Topic) {
            return Ok(());
        }
        let kind = event.event_type.parse()?;
        let payload: serde_json::Value = serde_json::from_str(&event.payload)?;
        // The replacement attempt reports its own outcome, even on delayed catch-up.
        if kind == pontia_core::domain::EventType::TurnDispatchFailed
            && payload["retry_on_unavailable"] == true
        {
            return Ok(());
        }
        let Some(failure) = FailureInfo::from_event(kind, &payload)? else {
            return Ok(());
        };
        let time = OffsetDateTime::parse(&event.occurred_at, &Rfc3339)
            .map_err(|e| pontia_core::Error::Domain(e.to_string()))?;
        self.persist_notice(
            owner.bot_id,
            owner.topic_id,
            Notice {
                id: event.event_id,
                session_id: Some(event.session_id),
                turn_id: event.turn_id,
                created_at: event.occurred_at,
                kind: event.event_type,
                failure,
                timeline_ms: (time.unix_timestamp_nanos() / 1_000_000) as i64,
            },
        )
        .await
    }

    pub(super) async fn persist_notice(
        &self,
        bot: &str,
        topic: Option<&str>,
        notice: Notice,
    ) -> Result<()> {
        let pool = self.control.db();
        let mut tx = pool.begin().await?;
        let inserted = sqlx::query(
            "INSERT INTO bot_notices(id,bot_id,topic_id,session_id,turn_id,kind,failure,created_at,timeline_ms)
            SELECT ?,bot_id,?,?,?,?,?,?,? FROM bots WHERE bot_id=? AND (? IS NULL OR EXISTS(SELECT 1 FROM bot_topics WHERE bot_id=? AND id=?))
            ON CONFLICT(id) DO NOTHING",
        )
        .bind(&notice.id)
        .bind(topic)
        .bind(notice.session_id)
        .bind(notice.turn_id)
        .bind(notice.kind)
        .bind(sqlx::types::Json(notice.failure))
        .bind(notice.created_at)
        .bind(notice.timeline_ms)
        .bind(bot)
        .bind(topic)
        .bind(bot)
        .bind(topic)
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() == 0 {
            return Ok(());
        }
        crate::messages::clear_failed_inputs(&mut tx, bot, topic, notice.timeline_ms).await?;
        tx.commit().await?;
        self.activity(bot).notify(match topic {
            Some(id) => ConversationUpdate::TopicChanged {
                topic_id: id.into(),
            },
            None => ConversationUpdate::Reset,
        });
        Ok(())
    }
}

pub(crate) async fn page<'a>(
    db: impl SqliteExecutor<'a>,
    bot: &str,
    topic: Option<&str>,
    bound: TimePage<'_>,
    limit: u32,
    anchor: Option<&str>,
) -> Result<Vec<Notice>> {
    let mut query = QueryBuilder::new("SELECT * FROM bot_notices WHERE bot_id=");
    query
        .push_bind(bot)
        .push(" AND topic_id IS ")
        .push_bind(topic);
    if let Some(id) = anchor {
        query.push(" AND id=").push_bind(id);
    }
    let after = matches!(bound, TimePage::After(..));
    if let TimePage::Before(ms, id) | TimePage::After(ms, id) = bound {
        query
            .push(" AND (timeline_ms,id)")
            .push(if after { ">(" } else { "<(" })
            .push_bind(ms)
            .push(",")
            .push_bind(id)
            .push(")");
    }
    query
        .push(if after {
            " ORDER BY timeline_ms,id LIMIT "
        } else {
            " ORDER BY timeline_ms DESC,id DESC LIMIT "
        })
        .push_bind(limit);
    Ok(query.build_query_as().fetch_all(db).await?)
}
