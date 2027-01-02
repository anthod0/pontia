use crate::AgentEventBroker;
use std::ops::{Deref, DerefMut};
use tokio::sync::{Mutex, MutexGuard};

/// The portion of a client's peer state visible in a Session snapshot.
pub trait ControlState {
    type Snapshot: PartialEq;
    fn control_snapshot(&self) -> Self::Snapshot;
}

pub struct ControlMutex<T> {
    state: Mutex<T>,
    session: String,
    events: Option<AgentEventBroker>,
}

impl<T: ControlState> ControlMutex<T> {
    pub fn new(state: T, session: &str, events: Option<&AgentEventBroker>) -> Self {
        Self {
            state: Mutex::new(state),
            session: session.into(),
            events: events.cloned(),
        }
    }

    pub async fn lock(&self) -> ControlGuard<'_, T> {
        let guard = self.state.lock().await;
        ControlGuard {
            before: guard.control_snapshot(),
            guard: Some(guard),
            owner: self,
        }
    }
}

pub struct ControlGuard<'a, T: ControlState> {
    owner: &'a ControlMutex<T>,
    guard: Option<MutexGuard<'a, T>>,
    before: T::Snapshot,
}

impl<T: ControlState> Deref for ControlGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.guard.as_deref().unwrap()
    }
}
impl<T: ControlState> DerefMut for ControlGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        self.guard.as_deref_mut().unwrap()
    }
}
impl<T: ControlState> Drop for ControlGuard<'_, T> {
    fn drop(&mut self) {
        if let Some(events) = &self.owner.events
            && self.before != self.control_snapshot()
        {
            drop(self.guard.take());
            events.session_state_changed(&self.owner.session, crate::SessionStateScope::Control);
        }
    }
}
