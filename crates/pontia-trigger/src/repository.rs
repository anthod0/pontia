use crate::{source::EmittedEvent, *};
use sqlx::SqliteConnection;
use uuid::Uuid;

pub(crate) const DISABLED_STATE: &str = "CASE WHEN source_kind='system_load'
    THEN json_remove(source_state,'$.phase','$.breach_since','$.alerted_at','$.notified_in_cycle')
    ELSE '{}' END";

pub fn columns(target: &DeliveryTarget) -> (&'static str, Option<&str>, &str) {
    match target {
        DeliveryTarget::Session { session_id } => ("session", None, session_id),
        DeliveryTarget::Application {
            application_id,
            target_id,
        } => ("application", Some(application_id), target_id),
    }
}

pub async fn inspect_target_invalidation(
    db: &mut SqliteConnection,
    target: &DeliveryTarget,
) -> Result<Option<&'static str>> {
    if let DeliveryTarget::Session { session_id } = target {
        let live: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE session_id=? AND state NOT IN
             ('exited', 'error'))",
        )
        .bind(session_id)
        .fetch_one(db)
        .await?;
        return Ok((!live).then_some("target_unavailable"));
    }
    let (bot, topic) = if let Some(bot) = target.as_bot() {
        (bot, None)
    } else if let Some((bot, t)) = target.as_bot_topic() {
        (bot, Some(t))
    } else {
        return Err(Error::Domain("invalid trigger target".into()));
    };
    let archived: Option<bool> =
        sqlx::query_scalar("SELECT archived_at IS NOT NULL FROM bots WHERE bot_id=?")
            .bind(bot)
            .fetch_optional(&mut *db)
            .await?;
    match archived {
        None => return Ok(Some("bot_deleted")),
        Some(true) => return Ok(Some("bot_archived")),
        Some(false) => {}
    }
    if let Some(t) = topic {
        let open: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM bot_topics WHERE bot_id=? AND id=? AND
             status='open')",
        )
        .bind(bot)
        .bind(t)
        .fetch_one(db)
        .await?;
        if !open {
            return Ok(Some("topic_archived"));
        }
    }
    Ok(None)
}

pub async fn require_target(db: &mut SqliteConnection, target: &DeliveryTarget) -> Result<()> {
    if let Some(code) = inspect_target_invalidation(db, target).await? {
        return Err(Error::Conflict {
            code,
            message: "trigger target unavailable".into(),
        });
    }
    Ok(())
}

pub async fn get(db: &mut SqliteConnection, id: &str) -> Result<TriggerRow> {
    sqlx::query_as("SELECT * FROM triggers WHERE trigger_id=?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| Error::NotFound(id.into()))
}

impl TriggerService {
    pub async fn disable_for_bot(
        db: &mut SqliteConnection,
        bot: &str,
        topic: Option<&str>,
    ) -> Result<()> {
        let (reason, filter) = if topic.is_some() {
            (
                "topic_archived",
                "target_application_id='bot_topic' AND target_id=?2",
            )
        } else {
            (
                inspect_target_invalidation(db, &DeliveryTarget::bot(bot))
                    .await?
                    .unwrap_or("bot_deleted"),
                "((target_application_id='bot' AND target_id=?2) OR
                 (target_application_id='bot_topic' AND target_id>=?3 AND target_id<?4))",
            )
        };
        let sql = format!(
            "UPDATE triggers SET enabled=0, disabled_reason=?1, next_check_at=NULL,
             source_state={DISABLED_STATE},
             updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
             WHERE target_kind='application' AND (enabled OR disabled_reason='manual') AND {filter}");
        let query = sqlx::query(&sql).bind(reason);
        if let Some(t) = topic {
            query.bind(format!("{bot}:{t}")).execute(db).await?;
        } else {
            query
                .bind(bot)
                .bind(format!("{bot}:"))
                .bind(format!("{bot};"))
                .execute(db)
                .await?;
        }
        Ok(())
    }

    pub async fn events(
        &self,
        id: &str,
        limit: u32,
        before: Option<&str>,
    ) -> Result<Vec<TriggerEvent>> {
        let rows = sqlx::query_as(
            "SELECT * FROM trigger_events WHERE trigger_id=?1 AND
             (?2 IS NULL OR (occurred_at, event_id)<(SELECT occurred_at, event_id FROM
             trigger_events WHERE trigger_id=?1 AND event_id=?2))
             ORDER BY occurred_at DESC, event_id DESC LIMIT ?3",
        )
        .bind(id)
        .bind(before)
        .bind(limit)
        .fetch_all(&self.db)
        .await?;
        if self.expected_target.is_some() {
            self.get(id).await?;
        }
        Ok(rows)
    }
}

pub async fn record(
    db: &mut SqliteConnection,
    row: &TriggerRow,
    now: Timestamp,
    event: &EmittedEvent,
) -> Result<Option<String>> {
    let id = format!("tevt_{}", Uuid::now_v7());
    let suppressed = event.kind == "suppressed";
    let result = sqlx::query(
        "INSERT INTO trigger_events
         (event_id, trigger_id, trigger_name, source_kind, note, event_kind, dedup_key, summary, payload, action_kind,
         target_kind, target_application_id, target_id, delivery_status, occurred_at)
         VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(trigger_id, dedup_key) WHERE dedup_key IS NOT NULL DO UPDATE SET
         occurrence_count=occurrence_count+1, summary=excluded.summary,
         payload=excluded.payload, occurred_at=excluded.occurred_at
         WHERE excluded.event_kind='suppressed'",
    )
    .bind(&id)
    .bind(&row.trigger_id)
    .bind(&row.name)
    .bind(&row.source_kind)
    .bind(&row.action_config.note)
    .bind(event.kind)
    .bind(&event.dedup_key)
    .bind(&event.summary)
    .bind(Json(&event.payload))
    .bind(&row.action_kind)
    .bind(&row.target_kind)
    .bind(&row.target_application_id)
    .bind(&row.target_id)
    .bind(if suppressed { "suppressed" } else { "pending" })
    .bind(stamp(now))
    .execute(&mut *db)
    .await?;
    trim_history(db, row).await?;
    Ok((!suppressed && result.rows_affected() > 0).then_some(id))
}

pub async fn trim_history(db: &mut SqliteConnection, row: &TriggerRow) -> Result<()> {
    sqlx::query(
        "DELETE FROM trigger_events WHERE (?2 OR delivery_status<>'pending' OR event_kind<>'fired')
         AND event_id IN (SELECT event_id FROM trigger_events
         WHERE trigger_id=?1 ORDER BY occurred_at DESC, event_id DESC LIMIT -1 OFFSET 500)",
    )
    .bind(&row.trigger_id)
    .bind(row.poll_interval_sec.is_some())
    .execute(db)
    .await?;
    Ok(())
}
