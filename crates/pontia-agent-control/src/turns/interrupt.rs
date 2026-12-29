use super::TurnCommandService;
use crate::{ControlCommandOutcome, PontiaEvent, PontiaEventSource, PontiaEventType};
use pontia_core::{Error, Result};
use pontia_storage_sqlite::repositories::turns::SqliteTurnRepository;
use serde_json::json;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterruptMode {
    #[default]
    Force,
    Safe,
}

impl TurnCommandService {
    pub async fn interrupt_current_turn(&self, session_id: &str) -> Result<ControlCommandOutcome> {
        self.interrupt_current_turn_with_mode(session_id, InterruptMode::Force)
            .await
    }

    pub async fn interrupt_current_turn_with_mode(
        &self,
        session_id: &str,
        mode: InterruptMode,
    ) -> Result<ControlCommandOutcome> {
        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        self.interrupt_current_turn_locked(session_id, &actor, mode)
            .await
    }

    pub(crate) async fn interrupt_current_turn_locked(
        &self,
        session_id: &str,
        actor: &crate::inbox::SessionActor,
        mode: InterruptMode,
    ) -> Result<ControlCommandOutcome> {
        if mode == InterruptMode::Force {
            self.safe.cancel(session_id);
        }
        if let Some(active_turn) = SqliteTurnRepository::new(self.pool.clone())
            .active_turn(session_id)
            .await?
        {
            return self
                .interrupt_turn_scoped_locked(session_id, &active_turn.turn_id, None, actor, mode)
                .await;
        }
        self.interrupt_waiting_session_locked(session_id, actor, mode)
            .await
    }

    /// Interrupt an interaction observed without a Turn, only while that is still true.
    pub async fn interrupt_waiting_session(
        &self,
        session_id: &str,
    ) -> Result<ControlCommandOutcome> {
        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        self.safe.cancel(session_id);
        if self.queries.active_turn(session_id).await?.is_some() {
            return Err(Error::StateConflict(format!(
                "session {session_id} now has an active turn"
            )));
        }
        self.interrupt_waiting_session_locked(session_id, &actor, InterruptMode::Force)
            .await
    }

    async fn interrupt_waiting_session_locked(
        &self,
        session_id: &str,
        actor: &crate::inbox::SessionActor,
        mode: InterruptMode,
    ) -> Result<ControlCommandOutcome> {
        let position = actor.phase_position();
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
        actor.set_phase_if_unchanged(position, crate::inbox::SessionPhase::Interrupting);
        self.clients
            .for_client(&session.client_type)?
            .interrupt(&target)
            .await
            .into_result()?;
        // A Session-level request is not evidence that a Turn exists or has ended.
        Ok(ControlCommandOutcome {
            data: json!({ "turn": null, "mode": mode, "status": "requested" }),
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
        self.safe.cancel(session_id);
        self.interrupt_turn_scoped_locked(
            session_id,
            turn_id,
            Some(runtime_id),
            &actor,
            InterruptMode::Force,
        )
        .await
    }

    pub async fn interrupt_turn(
        &self,
        session_id: &str,
        turn_id: &str,
    ) -> Result<ControlCommandOutcome> {
        self.interrupt_turn_with_mode(session_id, turn_id, InterruptMode::Force)
            .await
    }

    pub async fn interrupt_turn_with_mode(
        &self,
        session_id: &str,
        turn_id: &str,
        mode: InterruptMode,
    ) -> Result<ControlCommandOutcome> {
        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        if mode == InterruptMode::Force {
            self.safe.cancel(session_id);
        }
        self.interrupt_turn_scoped_locked(session_id, turn_id, None, &actor, mode)
            .await
    }

    async fn interrupt_turn_scoped_locked(
        &self,
        session_id: &str,
        turn_id: &str,
        expected: Option<&str>,
        actor: &crate::inbox::SessionActor,
        mode: InterruptMode,
    ) -> Result<ControlCommandOutcome> {
        let position = actor.phase_position();
        let (session, turn, target) = self
            .validate_interrupt(session_id, turn_id, expected)
            .await?;
        if mode == InterruptMode::Safe && self.safe.defer(self, &session, turn_id) {
            return Ok(ControlCommandOutcome {
                data: json!({ "turn": turn, "mode": mode, "status": "waiting_for_tools" }),
                duplicate: false,
            });
        }
        actor.set_phase_if_unchanged(position, crate::inbox::SessionPhase::Interrupting);
        self.interrupt_validated(&session, &turn, target, mode)
            .await
    }

    pub(super) async fn validate_interrupt(
        &self,
        session_id: &str,
        turn_id: &str,
        expected: Option<&str>,
    ) -> Result<(
        crate::queries::SessionControlState,
        crate::TurnView,
        crate::runtime::ControlTarget,
    )> {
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
        Ok((session, turn, target))
    }

    pub(super) async fn interrupt_validated(
        &self,
        session: &crate::queries::SessionControlState,
        turn: &crate::TurnView,
        target: crate::runtime::ControlTarget,
        mode: InterruptMode,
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
        let data = json!({ "turn": turn, "mode": mode, "status": "requested" });
        Ok(ControlCommandOutcome {
            data,
            duplicate: false,
        })
    }
}
