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

/// Build a non-session client process from an explicit environment snapshot.
pub fn client_command<'a>(
    program: impl AsRef<std::ffi::OsStr>,
    vars: impl IntoIterator<Item = (&'a String, &'a String)>,
) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(program);
    command.env_clear().envs(vars);
    pontia_runtime::clear_session_environment(command.as_std_mut());
    command
}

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

#[tokio::test]
async fn client_command_removes_only_session_variables_after_overrides() {
    let vars = pontia_runtime::SESSION_ENVIRONMENT_VARIABLES
        .map(|name| (name.to_owned(), "parent".to_owned()));
    let overrides = [
        ("PONTIA_SESSION_TOKEN".to_owned(), "override".to_owned()),
        ("PONTIA_HOME".to_owned(), "/managed".to_owned()),
        ("HOME".to_owned(), "/user".to_owned()),
    ];
    let output = client_command(
        "/usr/bin/env",
        vars.iter().chain(&overrides).map(|(k, v)| (k, v)),
    )
    .output()
    .await
    .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let mut lines: Vec<_> = stdout.lines().collect();
    lines.sort_unstable();
    assert_eq!(lines, ["HOME=/user", "PONTIA_HOME=/managed"]);
}
