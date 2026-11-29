use pontia_core::delivery::DeliveryTarget;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunWorkflowRequest {
    pub target: Option<DeliveryTarget>,
    pub session_id: String,
    pub runtime_id: Option<String>,
    pub workflow_id: String,
    pub title: String,
    pub cwd: String,
    pub handoffs: Vec<InitialHandoff>,
    pub nodes: Vec<WorkflowNodeDefinition>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitialHandoff {
    pub name: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowNodeDefinition {
    pub phase: String,
    pub title: String,
    pub instructions: String,
    #[serde(default)]
    pub inputs: Vec<String>,
    pub output: String,
    pub execution_profile_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunWorkflowOutcome {
    pub workflow_id: String,
    pub node_id: String,
    pub session_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmitWorkflowNodeRequest {
    pub session_id: String,
    pub runtime_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartWorkflowOutcome {
    pub node_id: String,
    pub session_id: String,
}
