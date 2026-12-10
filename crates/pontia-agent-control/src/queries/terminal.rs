use super::ControlQueryService;
use pontia_core::{Result, domain::FailureInfo};
use sqlx::Row;

/// Persisted lifecycle evidence with its historical Runtime correlation.
/// Turn Runtime identity comes from the confirmed start, not the terminal payload.
#[derive(Debug, Clone)]
pub struct TerminalSessionEvent {
    pub event_id: String,
    pub created_at: String,
    pub turn_id: Option<String>,
    pub event_type: String,
    pub failure: Option<FailureInfo>,
    pub runtime_id: Option<String>,
}

impl ControlQueryService {
    pub async fn latest_terminal_event(
        &self,
        session_id: &str,
        runtime_id: Option<&str>,
        turn_id: Option<&str>,
    ) -> Result<Option<TerminalSessionEvent>> {
        let row = sqlx::query(
            r#"WITH session_events AS (
                   SELECT p.position, e.event_id, e.created_at, e.turn_id, e.event_type, e.source, e.payload
                   FROM events e JOIN domain_event_positions p USING(event_id) WHERE e.session_id = ?1
               ), terminals AS (
                   SELECT e.*,
                       (SELECT MIN(started.position) FROM session_events started
                        WHERE started.turn_id = e.turn_id AND started.event_type = 'turn.started'
                          AND started.source IN ('agent_adapter', 'agent_client')) AS start_position
                   FROM session_events e
                   WHERE (e.event_type = 'session.exited' AND e.source IN ('agent_client', 'runtime_manager'))
                      OR (e.event_type = 'session.error' AND e.source IN ('system_monitor','runtime_manager','agent_client','agent_adapter'))
                      OR (e.event_type = 'turn.dispatch_failed' AND e.source = 'runtime_manager' AND (?3 IS NULL OR e.turn_id = ?3))
                      OR (e.event_type IN ('turn.completed', 'turn.failed', 'turn.interrupted')
                          AND e.source IN ('agent_adapter', 'agent_client') AND (?3 IS NULL OR e.turn_id = ?3))
               )
               SELECT e.event_id, e.created_at, e.turn_id, e.event_type, e.payload,
                      CASE WHEN e.event_type IN ('session.exited','session.error','turn.dispatch_failed') THEN json_extract(e.payload, '$.runtime_id')
                           ELSE json_extract(started.payload, '$.runtime_id') END AS runtime_id
               FROM terminals e
               LEFT JOIN session_events started ON started.position = e.start_position AND started.position < e.position
               WHERE (?2 IS NULL OR runtime_id = ?2)
                 AND NOT EXISTS (SELECT 1 FROM session_events startup
                     WHERE startup.event_type IN ('session.starting', 'session.resuming')
                       AND startup.position > CASE WHEN e.event_type IN ('session.exited','session.error') THEN e.position
                                                   ELSE COALESCE(e.start_position, e.position) END)
               ORDER BY (e.event_type IN ('session.exited','session.error')) DESC, e.position DESC LIMIT 1"#,
        )
        .bind(session_id)
        .bind(runtime_id)
        .bind(turn_id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|row| {
            let event_type: String = row.try_get("event_type")?;
            let payload = serde_json::from_str(row.try_get("payload")?)?;
            Ok(TerminalSessionEvent {
                failure: FailureInfo::from_event(event_type.parse()?, &payload)?,
                event_id: row.try_get("event_id")?,
                created_at: row.try_get("created_at")?,
                turn_id: row.try_get("turn_id")?,
                runtime_id: row.try_get("runtime_id")?,
                event_type,
            })
        })
        .transpose()
    }
}
