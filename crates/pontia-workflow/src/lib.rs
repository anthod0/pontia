//! Workflow orchestration over Agent Control.
pub mod models;
pub mod repository;
pub use repository::WorkflowState;

mod activation;
mod control;
mod coordinator;
mod definition;
mod delivery;
mod error;
mod ports;
mod query;
mod scheduler;
mod types;
mod validation;

pub use control::{CancelWorkflowOutcome, WorkflowControlOutcome, WorkflowControlService};
pub use coordinator::WorkflowRuntime;
pub use definition::WorkflowDefinitionService;
pub use error::{Error, Result};
pub use ports::{ProfileSessionConfig, SessionCreator};
pub use query::{
    WorkflowAgentStatus, WorkflowContextView, WorkflowDetailView, WorkflowListItemView,
    WorkflowNodeContextView, WorkflowNodeView, WorkflowQueryService, WorkflowTimelineEntryView,
    WorkflowTimelineView,
};
pub use scheduler::WorkflowScheduler;
pub use types::{
    EditWorkflowOutcome, EditWorkflowRequest, RunWorkflowOutcome, RunWorkflowRequest,
    StartWorkflowOutcome, StartedWorkflowNode, WorkflowNodeDefinition, WorkflowNodeUpdate,
};
