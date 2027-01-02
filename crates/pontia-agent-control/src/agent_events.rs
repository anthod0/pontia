use pontia_core::domain::DomainEvent;

const AGENT_EVENT_CHANNEL_CAPACITY: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStateScope {
    Control,
    Queue,
    Management,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateChange {
    SessionStateChange {
        session_id: String,
        scope: SessionStateScope,
    },
    ClientHealthChange {
        client_type: String,
    },
}

#[derive(Clone)]
pub struct AgentEventBroker {
    pub(crate) head_position: tokio::sync::watch::Sender<i64>,
    sender: tokio::sync::broadcast::Sender<DomainEvent>,
    changes: tokio::sync::broadcast::Sender<StateChange>,
    history: tokio::sync::broadcast::Sender<String>,
}

impl AgentEventBroker {
    pub fn session_state_changed(&self, session_id: &str, scope: SessionStateScope) {
        let _ = self.changes.send(StateChange::SessionStateChange {
            session_id: session_id.into(),
            scope,
        });
    }

    pub fn client_health_changed(&self, client_type: &str) {
        let _ = self.changes.send(StateChange::ClientHealthChange {
            client_type: client_type.into(),
        });
    }

    pub fn subscribe_state(&self) -> tokio::sync::broadcast::Receiver<StateChange> {
        self.changes.subscribe()
    }

    pub fn history_changed(&self, session: &str) {
        let _ = self.history.send(session.into());
    }
    pub fn subscribe_history(&self) -> tokio::sync::broadcast::Receiver<String> {
        self.history.subscribe()
    }

    pub(crate) fn publish(&self, event: DomainEvent) {
        let _ = self.sender.send(event);
    }

    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<DomainEvent> {
        self.sender.subscribe()
    }
}

impl Default for AgentEventBroker {
    fn default() -> Self {
        let (sender, _) = tokio::sync::broadcast::channel(AGENT_EVENT_CHANNEL_CAPACITY);
        let (history, _) = tokio::sync::broadcast::channel(AGENT_EVENT_CHANNEL_CAPACITY);
        Self {
            sender,
            history,
            changes: tokio::sync::broadcast::channel(AGENT_EVENT_CHANNEL_CAPACITY).0,
            head_position: tokio::sync::watch::channel(0).0,
        }
    }
}
