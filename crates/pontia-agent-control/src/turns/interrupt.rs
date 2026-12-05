use super::TurnCommandService;
use crate::{ControlCommandOutcome, PontiaEvent, PontiaEventSource, PontiaEventType};
use pontia_core::{Error, Result};
use pontia_storage_sqlite::repositories::turns::SqliteTurnRepository;
use serde_json::json;
impl TurnCommandService {
    pub async fn interrupt_current_turn(&self, session_id: &str) -> Result<ControlCommandOutcome> {
        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        self.interrupt_current_turn_locked(session_id, &actor).await
    }

    pub(crate) async fn interrupt_current_turn_locked(
        &self,
        session_id: &str,
        actor: &crate::inbox::SessionActor,
    ) -> Result<ControlCommandOutcome> {
        if let Some(active_turn) = SqliteTurnRepository::new(self.pool.clone())
            .active_turn(session_id)
            .await?
        {
            return self
                .interrupt_turn_scoped_locked(session_id, &active_turn.turn_id, None, actor)
                .await;
        }
        self.interrupt_waiting_session_locked(session_id, actor)
            .await
    }

    /// Interrupt an interaction observed without a Turn, only while that is still true.
    pub async fn interrupt_waiting_session(
        &self,
        session_id: &str,
    ) -> Result<ControlCommandOutcome> {
        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        if self.queries.active_turn(session_id).await?.is_some() {
            return Err(Error::StateConflict(format!(
                "session {session_id} now has an active turn"
            )));
        }
        self.interrupt_waiting_session_locked(session_id, &actor)
            .await
    }

    async fn interrupt_waiting_session_locked(
        &self,
        session_id: &str,
        actor: &crate::inbox::SessionActor,
    ) -> Result<ControlCommandOutcome> {
        let query = &self.queries;
        let session = query
            .get_session_control(session_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("session {session_id} not found")))?;
        if session.state != "waiting_for_interaction" {
            return Err(Error::StateConflict(format!(
                "session {session_id} has no active turn to interrupt"
            )));
        }
        session.require_capability(|caps| caps.interrupt, "interrupt")?;
        let target = crate::runtime::ControlTarget::resolve(
            &self.pool,
            self.clients.registry(),
            session_id,
            None,
        )
        .await?;
        actor.set_phase(crate::inbox::SessionPhase::Interrupting);
        self.clients
            .for_client(&session.client_type)?
            .interrupt(&target)
            .await
            .into_result()?;
        // A Session-level request is not evidence that a Turn exists or has ended.
        Ok(ControlCommandOutcome {
            data: json!({"turn": null}),
            duplicate: false,
        })
    }

    pub async fn interrupt_turn_for_runtime(
        &self,
        session_id: &str,
        turn_id: &str,
        runtime_id: &str,
    ) -> Result<ControlCommandOutcome> {
        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        self.interrupt_turn_scoped_locked(session_id, turn_id, Some(runtime_id), &actor)
            .await
    }

    pub async fn interrupt_turn(
        &self,
        session_id: &str,
        turn_id: &str,
    ) -> Result<ControlCommandOutcome> {
        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        self.interrupt_turn_scoped_locked(session_id, turn_id, None, &actor)
            .await
    }

    async fn interrupt_turn_scoped_locked(
        &self,
        session_id: &str,
        turn_id: &str,
        expected: Option<&str>,
        actor: &crate::inbox::SessionActor,
    ) -> Result<ControlCommandOutcome> {
        let target = crate::runtime::ControlTarget::resolve(
            &self.pool,
            self.clients.registry(),
            session_id,
            expected,
        )
        .await?;
        let query = &self.queries;
        let session = query
            .get_session_control(session_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("session {session_id} not found")))?;
        let turn = query
            .get_turn(session_id, turn_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("turn {turn_id} not found")))?;

        if matches!(turn.state.as_str(), "completed" | "failed" | "interrupted") {
            return Err(Error::StateConflict(format!(
                "turn {turn_id} is already terminal"
            )));
        }
        if SqliteTurnRepository::new(self.pool.clone())
            .active_turn(session_id)
            .await?
            .as_ref()
            .map(|turn| turn.turn_id.as_str())
            != Some(turn_id)
        {
            return Err(Error::StateConflict(format!(
                "turn {turn_id} is not the active turn for session {session_id}"
            )));
        }
        session.require_capability(|caps| caps.interrupt, "interrupt")?;
        actor.set_phase(crate::inbox::SessionPhase::Interrupting);
        self.interrupt_validated(&session, &turn, target).await
    }

    async fn interrupt_validated(
        &self,
        session: &crate::queries::SessionControlState,
        turn: &crate::TurnView,
        target: crate::runtime::ControlTarget,
    ) -> Result<ControlCommandOutcome> {
        let session_id = &session.session_id;
        let turn_id = &turn.turn_id;
        let query = &self.queries;
        self.clients
            .for_client(&session.client_type)?
            .interrupt(&target)
            .await
            .into_result()?;
        let ingest = self.event_ingest.clone();
        ingest
            .ingest_pontia_event(PontiaEvent::new(
                session_id.to_string(),
                Some(turn_id.to_string()),
                PontiaEventSource::ExternalApi,
                session.client_type.clone(),
                PontiaEventType::TurnInterruptRequested,
                json!({}),
            ))
            .await?;
        let turn = query
            .get_turn(session_id, turn_id)
            .await?
            .ok_or_else(|| Error::Domain("interrupted turn missing".to_string()))?;
        let data = json!({ "turn": turn });
        Ok(ControlCommandOutcome {
            data,
            duplicate: false,
        })
    }
}
