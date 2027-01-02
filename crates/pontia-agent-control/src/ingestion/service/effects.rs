use crate::{
    AgentEventBroker, LiveOutputService,
    inbox::{InboxScheduler, SessionPhase},
};
use pontia_core::{
    Result,
    domain::{DomainEvent, EventType},
};

#[derive(Clone, Default)]
pub(crate) struct PostCommitEffects {
    pub(super) agent_events: Option<AgentEventBroker>,
    pub(super) live_output: Option<LiveOutputService>,
    pub(super) scheduler: InboxScheduler,
}

impl PostCommitEffects {
    pub(crate) fn new(
        agent_events: AgentEventBroker,
        live_output: LiveOutputService,
        scheduler: InboxScheduler,
    ) -> Self {
        Self {
            agent_events: Some(agent_events),
            live_output: Some(live_output),
            scheduler,
        }
    }

    pub(super) fn advance_head(&self, position: i64) {
        if let Some(broker) = &self.agent_events {
            broker.head_position.send_if_modified(|head| {
                if position <= *head {
                    return false;
                }
                *head = position;
                true
            });
        }
    }

    pub(super) fn projected_phase(
        event: &DomainEvent,
        projection: &pontia_core::domain::ProjectionState,
    ) -> Option<SessionPhase> {
        match event.event_type {
            // The client may finish before its interrupt receipt arrives. The
            // projection ignores attempts to reopen an already terminal Turn.
            EventType::TurnStarted | EventType::TurnInterruptRequested => {
                let turn = projection.turn(event.turn_id.as_deref()?)?;
                if turn.state.is_terminal() {
                    return None;
                }
                Some(if event.event_type == EventType::TurnStarted {
                    SessionPhase::Busy
                } else {
                    SessionPhase::Interrupting
                })
            }
            EventType::InteractionUnblocked
            | EventType::SessionExited
            | EventType::SessionError
            | EventType::TurnCompleted
            | EventType::TurnFailed
            | EventType::TurnDispatchFailed
            | EventType::TurnInterrupted => Some(SessionPhase::Idle),
            _ => None,
        }
    }

    pub(super) async fn apply(&self, event: &DomainEvent) -> Result<()> {
        if let Some(agent_events) = &self.agent_events {
            agent_events.publish(event.clone());
            if matches!(
                event.event_type,
                EventType::InboxMessageFailed | EventType::TurnDispatchFailed
            ) && event.payload["message_id"].is_string()
            {
                agent_events
                    .session_state_changed(&event.session_id, crate::SessionStateScope::Queue);
            }
        }
        if let Some(live_output) = &self.live_output {
            match event.event_type {
                EventType::TurnCompleted
                | EventType::TurnFailed
                | EventType::TurnDispatchFailed
                | EventType::TurnInterrupted => {
                    if let Some(turn_id) = event.turn_id.as_deref() {
                        live_output.discard_turn(&event.session_id, turn_id);
                    }
                }
                EventType::SessionExited | EventType::SessionError => {
                    live_output.discard_session(&event.session_id);
                }
                _ => {}
            }
        }

        let manual_compaction_finished = event.payload["trigger"] == "manual"
            && matches!(
                event.event_type,
                EventType::SessionCompactionCompleted | EventType::SessionCompactionFailed
            );
        if manual_compaction_finished
            || matches!(
                event.event_type,
                EventType::SessionReady
                    | EventType::InteractionUnblocked
                    | EventType::TurnStarted
                    | EventType::TurnCompleted
                    | EventType::TurnFailed
                    | EventType::TurnDispatchFailed
                    | EventType::TurnInterrupted
            )
        {
            self.scheduler.wake(event.session_id.clone());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn out_of_order_post_commit_effects_leave_the_larger_watermark_visible() {
        let broker = AgentEventBroker::default();
        let mut watch = broker.head_position.subscribe();
        let effects = PostCommitEffects {
            agent_events: Some(broker),
            ..Default::default()
        };
        effects.advance_head(5);
        assert_eq!(*watch.borrow_and_update(), 5);
        effects.advance_head(3);
        effects.advance_head(5);
        assert!(!watch.has_changed().unwrap());
        assert_eq!(*watch.borrow(), 5);
    }
}
