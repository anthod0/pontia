//! Workflow orchestration over Agent Control.
pub mod models;
pub mod repository;
pub use repository::{WorkflowChanged, WorkflowState};

mod activation;
mod control;
mod coordinator;
mod delivery;
mod error;
mod ports;
mod query;
mod scheduler;
mod types;
mod validation;

pub use control::{
    CancelWorkflowOutcome, WorkflowControlOutcome, WorkflowControlService, WorkflowSendOutcome,
};
pub use coordinator::WorkflowRuntime;
pub use error::{Error, Result};
pub use ports::{ProfileSessionConfig, SessionCreator};
pub use query::{
    ActiveWorkflowSummary, SessionWorkflowAgentNodeView, SessionWorkflowView,
    TargetWorkflowTimelineEntry, WorkflowAgentStatus, WorkflowContextView, WorkflowDetailView,
    WorkflowListItemView, WorkflowListNodeStatusView, WorkflowNodeContextView, WorkflowNodeView,
    WorkflowQueryService, WorkflowTimelineEntryView, WorkflowTimelineView,
};
pub use scheduler::WorkflowScheduler;
pub use types::{
    EditWorkflowOutcome, EditWorkflowRequest, OriginWorkflowRequest, RunWorkflowOutcome,
    RunWorkflowRequest, StartWorkflowOutcome, StartedWorkflowNode, WorkflowNodeDefinition,
    WorkflowNodeUpdate, WorkflowOrigin,
};
pub use validation::validate_node_definitions;
