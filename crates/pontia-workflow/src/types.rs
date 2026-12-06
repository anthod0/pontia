use pontia_core::delivery::DeliveryTarget;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct WorkflowOrigin {
    pub application_id: String,
    pub reference: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginWorkflowRequest {
    pub origin: WorkflowOrigin,
    pub target: DeliveryTarget,
    pub session_mode: Option<pontia_core::SessionMode>,
    pub workflow_id: String,
    pub title: String,
    pub cwd: String,
    pub nodes: Vec<WorkflowNodeDefinition>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunWorkflowRequest {
    pub target: Option<DeliveryTarget>,
    pub session_id: String,
    pub runtime_id: Option<String>,
    pub workflow_id: String,
    pub title: String,
    pub cwd: String,
    pub nodes: Vec<WorkflowNodeDefinition>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowNodeDefinition {
    pub id: String,
    pub phase: String,
    pub title: String,
    pub instructions: String,
    pub execution_profile_id: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct StartedWorkflowNode {
    pub id: String,
    pub node_id: String,
    pub session_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunWorkflowOutcome {
    pub workflow_id: String,
    pub started_nodes: Vec<StartedWorkflowNode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartWorkflowOutcome {
    pub started_nodes: Vec<StartedWorkflowNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditWorkflowRequest {
    pub expected_revision: i64,
    #[serde(default)]
    pub update_nodes: Vec<WorkflowNodeUpdate>,
    #[serde(default)]
    pub add_nodes: Vec<WorkflowNodeDefinition>,
    #[serde(default)]
    pub remove_nodes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowNodeUpdate {
    pub id: String,
    pub phase: Option<String>,
    pub title: Option<String>,
    pub instructions: Option<String>,
    pub execution_profile_id: Option<String>,
    pub depends_on: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EditWorkflowOutcome {
    pub workflow_id: String,
    pub state: String,
    pub definition_revision: i64,
    pub updated: Vec<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}
