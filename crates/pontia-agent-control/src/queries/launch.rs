use crate::ControlQueryService;
use pontia_core::{Error, Result, SessionMode};
use std::collections::BTreeMap;

impl ControlQueryService {
    pub async fn runtime_environment(&self, session: &str) -> Result<BTreeMap<String, String>> {
        let (stored, token): (String, String) = sqlx::query_as(
            "SELECT runtime_environment, session_token FROM sessions WHERE session_id=?",
        )
        .bind(session)
        .fetch_one(&self.pool)
        .await?;
        let mut environment: BTreeMap<String, String> = serde_json::from_str(&stored)?;
        environment.insert(pontia_runtime::SESSION_TOKEN_ENV.into(), token);
        Ok(environment)
    }

    pub async fn session_mode(&self, session: &str) -> Result<SessionMode> {
        // Keep the small ancestor set outermost so events use the Session index.
        let mode: Option<String> = sqlx::query_scalar(
            "WITH RECURSIVE ancestors(session_id, depth) AS (
                 SELECT session_id, 0 FROM sessions WHERE session_id=?
                 UNION ALL
                 SELECT l.parent_session_id, a.depth+1 FROM session_lineage l
                 JOIN ancestors a ON l.child_session_id=a.session_id
             )
             SELECT e.payload -> '$.mode' FROM ancestors a
             CROSS JOIN events e ON e.session_id=a.session_id AND e.event_type='session.created'
             ORDER BY (json_type(e.payload, '$.mode') IS NULL), a.depth
             LIMIT 1",
        )
        .bind(session)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| Error::NotFound(format!("Session {session} not found")))?;
        Ok(mode
            .map(|value| serde_json::from_str(&value))
            .transpose()?
            .unwrap_or_default())
    }
}
