use super::InboxCommandService;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};
use tokio::sync::Mutex as AsyncMutex;

#[derive(Clone, Default)]
pub(crate) struct InboxScheduler(Arc<Mutex<State>>);
#[derive(Default)]
struct State {
    sessions: HashMap<String, Arc<SessionActor>>,
    running: HashMap<String, bool>,
    stopped: bool,
    // AgentControl owns delivery; a weak link prevents the event/scheduler/delivery cycle from leaking.
    delivery: Weak<InboxCommandService>,
    lifecycle: Weak<crate::SessionCommandService>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SessionPhase {
    #[default]
    Idle,
    StartingTurn,
    Busy,
    Interrupting,
}

#[derive(Debug, Default)]
pub(crate) struct SessionActor {
    serial: AsyncMutex<()>,
    pub(crate) runtime_replacement: tokio::sync::RwLock<()>,
    phase: Mutex<PhaseState>,
}

#[derive(Debug, Default)]
struct PhaseState {
    current: SessionPhase,
    position: i64,
}

impl SessionActor {
    pub(crate) async fn lock(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.serial.lock().await
    }

    fn phase_state(&self) -> std::sync::MutexGuard<'_, PhaseState> {
        self.phase.lock().expect("session phase lock")
    }

    pub(crate) fn phase(&self) -> SessionPhase {
        self.phase_state().current
    }

    pub(crate) fn phase_position(&self) -> i64 {
        self.phase_state().position
    }

    // Commands hold the serial lock, but client facts can commit during their awaits.
    pub(crate) fn set_phase_if_unchanged(&self, position: i64, phase: SessionPhase) {
        let mut state = self.phase_state();
        if state.position == position {
            state.current = phase;
        }
    }

    pub(crate) fn set_phase(&self, phase: SessionPhase) {
        self.phase_state().current = phase;
    }

    pub(crate) fn finish_start(&self) {
        self.resolve_start(SessionPhase::Busy);
    }

    pub(crate) fn cancel_start(&self) {
        self.resolve_start(SessionPhase::Idle);
    }

    fn resolve_start(&self, phase: SessionPhase) {
        let mut state = self.phase_state();
        if state.current == SessionPhase::StartingTurn {
            state.current = phase;
        }
    }
}

impl InboxScheduler {
    pub(crate) fn connect(
        &self,
        delivery: &Arc<InboxCommandService>,
        lifecycle: &Arc<crate::SessionCommandService>,
    ) {
        let mut state = self.0.lock().expect("inbox scheduler lock");
        state.delivery = Arc::downgrade(delivery);
        state.lifecycle = Arc::downgrade(lifecycle);
    }

    pub(crate) fn session(&self, session: &str) -> Arc<SessionActor> {
        self.0
            .lock()
            .expect("inbox scheduler lock")
            .sessions
            .entry(session.into())
            .or_default()
            .clone()
    }

    pub(crate) fn observe_phase(&self, session: &str, position: i64, phase: SessionPhase) {
        let actor = self.session(session);
        let mut state = actor.phase_state();
        if position > state.position {
            state.position = position;
            state.current = phase;
        }
    }

    pub fn wake(&self, session: String) {
        let mut state = self.0.lock().expect("inbox scheduler lock");
        if state.stopped {
            return;
        }
        if let Some(pending) = state.running.get_mut(&session) {
            *pending = true;
            return;
        }
        let Some(inbox) = state.delivery.upgrade() else {
            return;
        };
        let lifecycle = state.lifecycle.upgrade();
        state.running.insert(session.clone(), false);
        let scheduler = self.clone();
        tokio::spawn(async move {
            loop {
                if let Err(error) = inbox.drain_inbox(&session).await {
                    tracing::warn!(%session, %error, "Inbox scheduling failed");
                }
                if let Some(lifecycle) = &lifecycle
                    && let Err(error) = lifecycle.auto_exit_if_done(&session).await
                {
                    tracing::warn!(%session, %error, "Automatic Session exit failed");
                }
                let mut state = scheduler.0.lock().expect("inbox scheduler lock");
                if !state.stopped && state.running.get(&session) == Some(&true) {
                    state.running.insert(session.clone(), false);
                } else {
                    state.running.remove(&session);
                    break;
                }
            }
        });
    }

    pub async fn stop(&self) {
        self.0.lock().expect("inbox scheduler lock").stopped = true;
        loop {
            if self
                .0
                .lock()
                .expect("inbox scheduler lock")
                .running
                .is_empty()
            {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }
}

impl InboxCommandService {
    pub fn notify_available(&self, session: &str) {
        self.scheduler.wake(session.into());
    }

    pub async fn resume_pending(&self) -> pontia_core::Result<()> {
        let sessions: Vec<String> = sqlx::query_scalar(
            "SELECT session_id FROM inbox_messages UNION SELECT session_id FROM sessions WHERE exit_when_done=1 AND state='idle'",
        )
        .fetch_all(&self.pool)
        .await?;
        for session in sessions {
            self.notify_available(&session);
        }
        Ok(())
    }

    pub async fn stop_scheduling(&self) {
        self.scheduler.stop().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn committed_phase_updates_are_not_dropped_while_the_actor_is_locked() {
        let scheduler = InboxScheduler::default();
        let actor = scheduler.session("session");
        let _guard = actor.lock().await;
        actor.set_phase(SessionPhase::StartingTurn);

        let before = actor.phase_position();
        scheduler.observe_phase("session", 5, SessionPhase::Idle);
        actor.finish_start();
        actor.set_phase_if_unchanged(before, SessionPhase::Interrupting);

        assert_eq!(actor.phase(), SessionPhase::Idle);
    }

    #[test]
    fn local_starts_preserve_the_last_committed_phase_position() {
        let scheduler = InboxScheduler::default();
        let actor = scheduler.session("session");
        scheduler.observe_phase("session", 5, SessionPhase::Idle);
        actor.set_phase(SessionPhase::StartingTurn);
        scheduler.observe_phase("session", 4, SessionPhase::Busy);
        scheduler.observe_phase("session", 5, SessionPhase::Idle);
        assert_eq!(actor.phase(), SessionPhase::StartingTurn);
        actor.finish_start();
        scheduler.observe_phase("session", 3, SessionPhase::Idle);
        assert_eq!(actor.phase(), SessionPhase::Busy);
        scheduler.observe_phase("session", 6, SessionPhase::Idle);
        assert_eq!(actor.phase(), SessionPhase::Idle);
    }
}
