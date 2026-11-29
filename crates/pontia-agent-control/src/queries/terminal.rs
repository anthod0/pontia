use super::ControlQueryService;
use pontia_core::Result;

/// Persisted lifecycle evidence with its historical Runtime correlation.
/// Turn Runtime identity comes from the confirmed start, not the terminal payload.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TerminalSessionEvent {
    pub event_id: String,
    pub created_at: String,
    pub turn_id: Option<String>,
    pub event_type: String,
    pub runtime_id: Option<String>,
}

impl ControlQueryService {
    pub async fn latest_terminal_event(
        &self,
        session_id: &str,
        runtime_id: Option<&str>,
        turn_id: Option<&str>,
    ) -> Result<Option<TerminalSessionEvent>> {
        Ok(sqlx::query_as(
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
                      OR (e.event_type IN ('turn.completed', 'turn.failed', 'turn.interrupted')
                          AND e.source IN ('agent_adapter', 'agent_client') AND (?3 IS NULL OR e.turn_id = ?3))
               )
               SELECT e.event_id, e.created_at, e.turn_id, e.event_type,
                      CASE WHEN e.event_type = 'session.exited' THEN json_extract(e.payload, '$.runtime_id')
                           ELSE json_extract(started.payload, '$.runtime_id') END AS runtime_id
               FROM terminals e
               LEFT JOIN session_events started ON started.position = e.start_position AND started.position < e.position
               WHERE (?2 IS NULL OR runtime_id = ?2)
                 AND NOT EXISTS (SELECT 1 FROM session_events startup
                     WHERE startup.event_type IN ('session.starting', 'session.resuming')
                       AND startup.position > CASE WHEN e.event_type = 'session.exited' THEN e.position
                                                   ELSE COALESCE(e.start_position, e.position) END)
               ORDER BY (e.event_type = 'session.exited') DESC, e.position DESC LIMIT 1"#,
        )
        .bind(session_id)
        .bind(runtime_id)
        .bind(turn_id)
        .fetch_optional(&self.pool)
        .await?)
    }
}
