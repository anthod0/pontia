mod command;
mod connection;
mod events;
mod handlers;
mod session_load;

pub(crate) use command::{resolve_command, start_command};
pub(crate) use events::{fact, report_disconnect, runtime_event};
pub(crate) use handlers::finish;

use crate::{
    capabilities::{self, AgentBounds, Live, Negotiated},
    history::HistoryIssue,
    transport::{Receipts, Relay},
};
use agent_client_protocol::{
    Agent,
    v1::{
        ConnectionTo,
        schema::{Meta, SessionConfigOption, SessionId, SystemPrompt},
    },
};
use pontia_agent_control::EventIngestService;
use pontia_core::{Error, Result};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};
use tokio::sync::{Mutex, oneshot, watch};

const LOG_TARGET: &str = module_path!();

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Prompt {
    pub request_id: Value,
    pub turn: String,
    pub started: bool,
    pub sequence: u64,
    // Only IDs of accepted calls; bounded by the shared stream item limit.
    pub raw_results: std::collections::HashSet<String>,
    #[serde(skip)]
    pub tool_states: HashMap<String, crate::tool_use::ToolState>,
    // Live item extended by consecutive thought chunks; any other agent output ends it.
    pub thought: Option<String>,
    pub cancelled: bool,
    pub history_index: usize,
    pub history_end: usize,
    pub prompt_index: Option<usize>,
}

pub(crate) struct SessionState {
    pub current: bool,
    pub ready: bool,
    pub blocked: bool,
    reconnect_needed: bool,
    pub connection_error: Option<String>,
    pub agent: AgentBounds,
    pub negotiated: Negotiated,
    pub system_prompt: Option<SystemPrompt>,
    load_meta: Option<Meta>,
    pub prompt_prefix: Option<String>,
    pub native: Option<SessionId>,
    pub capabilities: Option<pontia_core::client_capabilities::AgentClientCapabilities>,
    pub current_model: Option<String>,
    pub verified_model: Option<String>,
    pub model_options_available: watch::Sender<bool>,
    pub model_windows: std::collections::BTreeMap<String, u64>,
    pub config_options: Vec<SessionConfigOption>,
    pub active: Option<Prompt>,
    pub steering_receipts: HashMap<String, oneshot::Sender<Result<()>>>,
    pub interjections: HashMap<String, crate::steering::Interjection>,
    pub promoted: Option<String>,
    pub compaction: Option<crate::compaction::Pending>,
    pub checkpoints: Vec<crate::compaction::Checkpoint>,
    pub checkpoints_need_replay: bool,
    pub closing: bool,
    pub permissions: HashMap<String, crate::interactions::Permission>,
    pub history: Vec<crate::history::Message>,
    pub replay: Option<crate::history::Replay>,
    pub history_error: Option<HistoryIssue>,
    pub history_dirty: bool,
    load_waiters: Option<tokio::sync::broadcast::WeakSender<LoadResult>>,
    pub steering_history_pending: bool,
    pub steered_inputs: Option<(usize, String)>,
    pub cwd: std::path::PathBuf,
}

type LoadResult = std::result::Result<(), (&'static str, String)>;

pub(crate) type Peers = Arc<Mutex<HashMap<String, Arc<Peer>>>>;

pub(crate) struct PeerOwner {
    pub policy: crate::restrictions::SessionPolicy,
    pub agent: AgentBounds,
    pub reconnect: tokio::sync::mpsc::UnboundedSender<crate::adapter::RecoveryRequest>,
    pub peers: Weak<Mutex<HashMap<String, Arc<Peer>>>>,
}

pub(crate) struct PeerIdentity<'a> {
    pub session: &'a str,
    pub runtime: &'a str,
}

impl pontia_agent_control::ControlState for SessionState {
    type Snapshot = (
        bool,
        bool,
        Option<String>,
        Option<pontia_core::client_capabilities::AgentClientCapabilities>,
    );
    fn control_snapshot(&self) -> Self::Snapshot {
        (
            self.current && self.ready,
            self.available(),
            self.connection_error.clone(),
            self.capabilities.clone(),
        )
    }
}

impl SessionState {
    pub fn available(&self) -> bool {
        self.current && !self.closing && !self.promotion_pending() && self.capabilities.is_some()
    }

    pub fn promotion_pending(&self) -> bool {
        self.promoted.is_some() && self.active.as_ref().is_none_or(|p| !p.request_id.is_null())
    }

    pub fn refresh_capabilities(&mut self) {
        self.capabilities = capabilities::live(
            &self.agent,
            self.negotiated,
            Live {
                current: self.current,
                ready: self.ready,
                has_native: self.native.is_some(),
                has_reasoning_effort: crate::models::effort(&self.config_options).is_some(),
                closing: self.closing,
                active: self.active.is_some(),
                replaying: self.replay.is_some(),
                blocked: self.blocked || self.compaction.is_some() || self.promotion_pending(),
            },
        );
    }
}

pub(crate) struct Peer {
    pub policy: crate::restrictions::SessionPolicy,
    pub connection: ConnectionTo<Agent>,
    pub relay: Arc<Relay>,
    pub attached: watch::Receiver<bool>,
    pub state: Arc<pontia_agent_control::ControlMutex<SessionState>>,
    pub receipts: Arc<Receipts>,
    pub registering_permissions: std::sync::Mutex<HashMap<String, watch::Sender<()>>>,
    pub interactions: pontia_agent_control::interactions::InteractionService,
    pub runtime: String,
    pub stop: watch::Sender<bool>,
    pub done: watch::Receiver<bool>,
    pub(crate) events: EventIngestService,
    pub(crate) session: String,
}

pub(crate) fn protocol_error(error: agent_client_protocol::Error) -> Error {
    Error::ControlUnknown(format!("ACP operation could not be confirmed: {error}"))
}

pub(crate) fn submission_error(error: agent_client_protocol::Error) -> Error {
    Error::Unavailable(format!("ACP operation could not be submitted: {error}"))
}
