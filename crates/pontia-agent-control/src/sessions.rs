mod agent_bindings;
mod observations;
pub use agent_bindings::{
    AgentBinding, AgentBindingService, AgentBindingSessionContext, UpsertAgentBindingRequest,
};
pub(crate) use agent_bindings::{
    register_agent_binding_for_ready_event_in_tx, upsert_agent_binding_in_tx,
};
pub use observations::{NativeSessionIdentity, NativeSessionService, NativeSubscription};
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
};
use tokio::sync::Mutex as AsyncMutex;

use serde::Deserialize;
use serde_json::Value;
use sqlx::SqlitePool;

mod commands;
mod compaction;
mod fork;
pub mod instructions;
mod reasoning_effort;
pub use fork::{ForkSessionOutcome, ForkSessionRequest};
mod models;
pub use compaction::CompactionAccepted;
pub use models::{ReasoningEffortOption, SessionModel};
pub use reasoning_effort::SetSessionReasoningEffortRequest;
mod lifecycle;
mod runtime_binding;

mod persistence;
mod validation;

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CreateSessionRequest {
    #[serde(default)]
    pub mode: pontia_core::SessionMode,
    pub model: Option<String>,
    pub reasoning_effort: Option<String>,
    #[serde(deserialize_with = "deserialize_client_type")]
    pub client_type: String,
    pub title: Option<String>,
    pub workspace: Option<String>,
    pub workspace_id: Option<String>,
    pub handle: Option<String>,
    pub description: Option<String>,
    pub system_instructions: Option<String>,
    #[serde(default)]
    pub include_standalone_session_instructions: bool,
    #[serde(default)]
    pub metadata: Value,
    pub initial_task: Option<InitialTaskRequest>,
    #[serde(skip)]
    pub runtime_environment: BTreeMap<String, String>,
    #[serde(skip)]
    pub ownership: Option<crate::SessionOwnership>,
}

fn deserialize_client_type<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<String, D::Error> {
    let client = String::deserialize(deserializer)?;
    if client.is_empty() {
        return Err(serde::de::Error::custom("client_type cannot be empty"));
    }
    Ok(client)
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct UpdateSessionRequest {
    pub title: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct InitialTaskRequest {
    pub input: String,
    #[serde(default)]
    pub metadata: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreatedSession {
    pub session: crate::SessionView,
    pub initial_turn: Option<crate::TurnView>,
    pub status: SessionCreationStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCreationStatus {
    Existing,
    AwaitingRuntime,
    Started,
}

type CreationGates = HashMap<crate::SessionOwnership, Weak<AsyncMutex<()>>>;

#[derive(Clone, serde::Serialize)]
#[serde(tag = "origin", rename_all = "snake_case")]
pub enum CommandOrigin {
    ExternalApi,
    Application { application_id: String },
    System,
}

impl CommandOrigin {
    pub(crate) fn event_source(&self) -> crate::PontiaEventSource {
        match self {
            Self::ExternalApi => crate::PontiaEventSource::ExternalApi,
            Self::Application { .. } | Self::System => crate::PontiaEventSource::SystemMonitor,
        }
    }

    pub fn application(application_id: &str) -> Self {
        Self::Application {
            application_id: application_id.into(),
        }
    }
}

#[derive(Clone)]
pub struct SessionCommandService {
    origin: CommandOrigin,
    pool: SqlitePool,
    event_ingest: crate::EventIngestService,
    queries: crate::ControlQueryService,
    clients: crate::clients::ClientExecutionService,
    turns: crate::TurnCommandService,
    inbox: std::sync::Arc<crate::InboxCommandService>,
    pontia_home: PathBuf,
    creation_gates: Arc<Mutex<CreationGates>>,
    fork_gate: std::sync::Arc<tokio::sync::Mutex<()>>,
}

impl SessionCommandService {
    pub fn with_origin(mut self, origin: CommandOrigin) -> Self {
        self.origin = origin;
        self
    }

    pub fn queries(&self) -> crate::ControlQueryService {
        self.queries.clone()
    }

    pub(crate) fn new(
        pool: SqlitePool,
        event_ingest: crate::EventIngestService,
        queries: crate::ControlQueryService,
        clients: crate::clients::ClientExecutionService,
        turns: crate::TurnCommandService,
        inbox: std::sync::Arc<crate::InboxCommandService>,
        pontia_home: PathBuf,
    ) -> Self {
        Self {
            origin: CommandOrigin::System,
            creation_gates: Arc::default(),
            fork_gate: std::sync::Arc::default(),
            pool,
            event_ingest,
            queries,
            clients,
            turns,
            inbox,
            pontia_home,
        }
    }
}

#[cfg(test)]
mod auto_exit_tests;

mod metadata;
pub use metadata::SessionMetadataStore;
