use tokio::sync::broadcast;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlChange {
    AgentClientConfigurationChanged {
        client_type: String,
    },
    WorkspaceRegistered {
        workspace_id: String,
        name: Option<String>,
        canonical_path: String,
        description: Option<String>,
        source_session_id: Option<String>,
    },
    WorkspaceRenamed {
        workspace_id: String,
        name: Option<String>,
    },
    WorkspaceDeleted {
        workspace_id: String,
    },
    AgentProfileCreated {
        source_session_id: Option<String>,
        profile_id: String,
        name: String,
        description: Option<String>,
    },
    AgentProfileDeleted {
        source_session_id: Option<String>,
        profile_id: String,
    },
    AgentProfileUpdated {
        source_session_id: Option<String>,
        profile_id: String,
        description: Option<String>,
        client_type: Option<String>,
        client_key: Option<String>,
        model: Option<String>,
        reasoning_effort: Option<String>,
    },
}

#[derive(Clone)]
pub struct ControlChanges(broadcast::Sender<ControlChange>);

impl Default for ControlChanges {
    fn default() -> Self {
        Self(broadcast::channel(1024).0)
    }
}

impl ControlChanges {
    pub fn subscribe(&self) -> broadcast::Receiver<ControlChange> {
        self.0.subscribe()
    }

    pub(crate) fn publish(&self, change: ControlChange) {
        let _ = self.0.send(change);
    }

    pub(crate) fn client_configuration_changed(&self, client_type: &str) {
        self.publish(ControlChange::AgentClientConfigurationChanged {
            client_type: client_type.into(),
        });
    }
}
