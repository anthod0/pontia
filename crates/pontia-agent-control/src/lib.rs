pub mod agent_clients;
mod agent_events;
mod control_state;
pub use control_state::{ControlGuard, ControlMutex, ControlState};
pub mod event_delivery;
pub use event_delivery::{
    DurableSubscription, EventDeliveryService, EventScope, EventTail, PositionedEvent,
    SubscriptionConfig,
};
mod control_changes;
pub use control_changes::{ControlChange, ControlChanges};
mod agent_profiles;
mod branch_replay;
pub mod client_auth;
pub mod clients;
pub mod context;
pub mod control;
mod inbox;
pub mod ingestion;
pub mod interactions;
pub mod ipc;
pub mod live_output;
pub mod mcp;
pub mod queries;
mod raw_transcripts;
pub mod runtime;
pub mod sessions;
pub mod turns;
pub mod views;
pub mod workspaces;

pub use agent_events::{AgentEventBroker, SessionStateScope, StateChange};
pub use agent_profiles::{
    AgentProfileService, AgentProfileView, LaunchableAgentProfile, ProfileLaunchConfig,
    ResolvedAgentProfile, UpsertAgentProfileRequest,
};
pub use branch_replay::{
    BranchReplayOutcome, BranchReplayService, ResolveBranchReplayRequest, ResolvedBranchReplay,
    SubmitBranchReplayRequest,
};
pub use client_contract::{DeliveryError, DeliveryOperation, InputPayload};
pub use context::{AgentControl, ClientServiceContext};
pub use control::ControlCommandOutcome;
pub use inbox::{InboxCommandService, SendMode, SendOutcome};
pub use ingestion::{
    EventIngestResult, EventIngestService, EventReportError, EventReportNormalizer,
    InternalEventValidationService, PontiaEvent, PontiaEventSource, PontiaEventType, ReportedFact,
};
pub use live_output::{
    LiveOutputBatch, LiveOutputClose, LiveOutputCloseReason, LiveOutputIdentity, LiveOutputItem,
    LiveOutputProducer, LiveOutputPublishOutcome, LiveOutputService, LiveOutputSnapshot,
    LiveOutputSnapshotReplacement, LiveOutputSource, LiveOutputStreamEvent, LiveOutputSubscription,
    LiveOutputUpdate, LiveReasoningBound, LiveToolOutcome, LiveToolOutput, LiveToolPhase,
    LiveToolResult, LiveToolStatus,
};
pub use queries::{ControlQueryService, SessionOwnership, SessionSnapshot};
pub use raw_transcripts::{
    MessageCategory, SessionItemChunk, SessionItemQuery, SessionMessagesPage, SessionMessagesQuery,
    SessionMessagesRead, SessionMessagesResult, TurnTimelineDirection, TurnTimelineGroup,
    TurnTimelineItem, TurnTimelinePage, TurnTimelineService, TurnTimelineServiceError,
    TurnTreeHistoryPage, TurnTreeUpdatesPage,
};
pub use runtime::{RuntimeBindingUpsertRequest, RuntimeBindingUpsertService};
pub use runtime::{RuntimeObservationService, RuntimeReadinessService};
pub use sessions::{
    AgentBinding, AgentBindingService, AgentBindingSessionContext, UpsertAgentBindingRequest,
};
pub use sessions::{
    CommandOrigin, CreateSessionRequest, CreatedSession, InitialTaskRequest, SessionCommandService,
    SessionCreationStatus, SetSessionReasoningEffortRequest, UpdateSessionRequest,
};
pub use turns::{InterruptMode, TurnCommandService};
pub use views::{
    ContextUsageCapability, ContextUsageView, EventView, QueuedMessageView, SessionCapabilities,
    SessionLineageView, SessionView, TurnInputView, TurnOutputView, TurnView,
};

pub use workspaces::{WorkspaceRecord, get_workspace_record};

pub mod client_contract;
mod client_store;
pub use client_store::ClientControlStore;

pub use pontia_core::SessionMode;
pub use views::WorkspaceView;

pub use sessions::instructions::{
    SessionInstructionsService, device_secrets_instruction, standalone_session_instructions,
};

mod timeline_cache;
pub use timeline_cache::TimelineCacheWriter;

pub use sessions::SessionMetadataStore;
