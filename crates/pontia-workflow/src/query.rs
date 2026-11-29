mod context;
mod overview;
mod session;
mod timeline;

use crate::repository::WorkflowState;

pub use context::{WorkflowContextView, WorkflowNodeContextView};
pub use overview::{
    WorkflowAgentStatus, WorkflowDetailView, WorkflowListAttentionView, WorkflowListItemView,
    WorkflowListNodeStatusView, WorkflowNodeView,
};
pub use session::{SessionWorkflowAgentNodeView, SessionWorkflowView};
pub use timeline::{WorkflowTimelineEntryView, WorkflowTimelineView};

#[derive(Clone)]
pub struct WorkflowQueryService {
    workflows: WorkflowState,
    queries: pontia_agent_control::ControlQueryService,
}

impl WorkflowQueryService {
    pub fn new(workflows: WorkflowState) -> Self {
        Self {
            queries: workflows.queries.clone(),
            workflows,
        }
    }
}
