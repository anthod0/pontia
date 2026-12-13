pub mod auth;
#[cfg(feature = "conformance")]
pub mod conformance;
mod detection;
pub mod install;
pub mod model_settings;
pub use detection::{ClientDetection, DetectionContext, DetectionStatus};
mod launch_file;
pub mod version;
pub use launch_file::{LaunchFile, install_launch_file};
mod configuration;
pub use configuration::{ClientConfiguration, ModelContext};
mod interactions;
pub use interactions::ClientInteractions;
mod lifecycle;
pub use lifecycle::{ClientEventInterpreter, ProcessObservationBehavior, SessionLifecycleBehavior};
mod instructions;
pub use instructions::{ClientInstructions, InstructionsBindingInput};
mod data;
mod delivery;
pub mod history;
pub mod native_history;
pub mod quota;
mod service;
mod session;
mod setup;
pub use auth::ClientAuth;
pub use data::{
    BranchTargetRequest, ClientData, ClientLaunchRequest, NativeEventEvidence, ResidentTimeline,
    TimelineCachePolicy,
};
pub use delivery::{DeliveryError, DeliveryOperation, InputPayload};
pub use quota::ClientQuota;
pub use service::{ClientService, ClientServicePhase, PreparedServiceShutdown};
pub use session::{
    ClientExitMode, ClientExitOutcome, ClientOperation, ClientSession, ClientSessionDetails,
    NativeSessionFork, SessionCapabilityState, SessionCreationOption,
};
pub use setup::{
    ClientIntegration, ClientSetup, PreparedClientIntegration, PreparedClientUninstall,
};
#[cfg(any(test, feature = "generic-test-client"))]
mod generic_test;
pub mod raw_transcripts;
pub mod topology;
mod types;

#[cfg(any(test, feature = "generic-test-client"))]
pub use generic_test::{
    GenericTestClient, SPEC as TEST_SPEC, registration as test_registration, seed_model_catalog,
};
pub use topology::{
    TopologyDiagnostic, TopologyResolution, TopologyResolveRequest, TopologyResolveResult,
    TurnTopologyCandidate, TurnTopologyResolver,
};
pub use types::{
    AgentClientAdapter, AgentClientCapabilities, AgentClientSpec, AgentInput,
    ClientSessionIdentityBehavior, ContextUsageCapability, DispatchBehavior, DispatchMode,
    HookLogBehavior, RuntimeBehavior, RuntimeBindingBehavior, TerminateBehavior,
    TmuxRuntimeBehavior, TurnLifecycleBehavior,
};

use raw_transcripts::{AgentBindingResolver, TimelineBoundaryCapturer, TurnTimelineReader};

pub struct TimelineBoundaryBackend {
    pub resolver: Box<dyn AgentBindingResolver + Send + Sync>,
    pub capturer: Box<dyn TimelineBoundaryCapturer + Send + Sync>,
}

pub struct TurnTimelineBackend {
    pub resolver: Box<dyn AgentBindingResolver + Send + Sync>,
    pub reader: Box<dyn TurnTimelineReader + Send + Sync>,
}

pub struct TurnTopologyBackend {
    pub resolver: Box<dyn TurnTopologyResolver + Send + Sync>,
}
