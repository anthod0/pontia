use pontia_agent_control::client_contract::{
    AgentClientAdapter, AgentClientCapabilities, AgentClientSpec, ClientSessionIdentityBehavior,
    ContextUsageCapability, DispatchBehavior, RuntimeBehavior, RuntimeBindingBehavior,
    TerminateBehavior, TurnLifecycleBehavior,
};

pub const CAPABILITIES: AgentClientCapabilities = AgentClientCapabilities {
    accept_task: true,
    steer: false,
    report_turn_started: false,
    report_turn_finished: false,
    interrupt: false,
    stream_output: false,
    heartbeat: false,
    timeline: false,
    topology: false,
    branch_control: false,
    fork_session: false,
    reasoning_effort_control: false,
    manual_compaction: false,
    compaction_events: false,
    compaction_history: false,
    context_usage: ContextUsageCapability::Unsupported,
};

pub const SPEC: AgentClientSpec = AgentClientSpec {
    client_type: "opencode",
    capabilities: CAPABILITIES,
    adapter: AgentClientAdapter {
        lifecycle: pontia_agent_control::client_contract::SessionLifecycleBehavior {
            execution_lifetime: pontia_core::domain::SessionExecutionLifetime::Subscription,
            ..pontia_agent_control::client_contract::SessionLifecycleBehavior::DEFAULT
        },
        native_turn_identity: true,
        runtime: RuntimeBehavior::External,
        control_runtime_role: None,
        dispatch: DispatchBehavior::Connected,
        client_session_identity: ClientSessionIdentityBehavior::RequiredOnReady,
        terminate: TerminateBehavior::Connected,
        turn_lifecycle: TurnLifecycleBehavior::ClientManaged,
        runtime_binding: RuntimeBindingBehavior::SharedBackend,
    },
};
