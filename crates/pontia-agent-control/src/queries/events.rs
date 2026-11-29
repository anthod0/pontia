use pontia_core::error::Result;
use pontia_storage_sqlite::repositories::events::SqliteEventRepository;

use super::ControlQueryService;
use crate::views::events::EventView;

impl ControlQueryService {
    pub async fn positioned_session_events(
        &self,
        session_id: &str,
    ) -> Result<Vec<crate::PositionedEvent>> {
        Ok(sqlx::query_as("SELECT p.position, e.event_id, e.session_id, e.turn_id, e.source, e.client_type,
                e.event_type, e.occurred_at, e.payload, e.created_at, s.application_id, s.application_ref
            FROM events e JOIN domain_event_positions p USING(event_id)
            LEFT JOIN sessions s USING(session_id) WHERE e.session_id = ? ORDER BY p.position")
            .bind(session_id).fetch_all(&self.pool).await?)
    }

    pub async fn list_session_events(&self, session_id: &str) -> Result<Vec<EventView>> {
        let repository = SqliteEventRepository::new(self.pool.clone());
        let rows = repository.list_session_events(session_id).await?;

        rows.into_iter().map(EventView::try_from).collect()
    }

    pub async fn list_turn_events(
        &self,
        session_id: &str,
        turn_id: &str,
    ) -> Result<Vec<EventView>> {
        let repository = SqliteEventRepository::new(self.pool.clone());
        let rows = repository.list_turn_events(session_id, turn_id).await?;

        rows.into_iter().map(EventView::try_from).collect()
    }
}
