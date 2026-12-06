mod activity;
mod context;
mod overview;
mod session;
mod target_timeline;
mod timeline;

use crate::repository::WorkflowState;

pub use activity::ActiveWorkflowSummary;
pub use context::{WorkflowContextView, WorkflowNodeContextView};
pub use overview::{
    WorkflowAgentStatus, WorkflowDetailView, WorkflowListItemView, WorkflowListNodeStatusView,
    WorkflowNodeView,
};
pub use session::{SessionWorkflowAgentNodeView, SessionWorkflowView};
pub use target_timeline::TargetWorkflowTimelineEntry;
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

    pub fn subscribe_changes(&self) -> tokio::sync::broadcast::Receiver<crate::WorkflowChanged> {
        self.workflows.subscribe_changes()
    }

    pub async fn find_by_origin(
        &self,
        application_id: &str,
        reference: &str,
    ) -> crate::Result<Option<String>> {
        Ok(self
            .workflows
            .find_by_origin(application_id, reference)
            .await?)
    }

    pub async fn list_by_origin(
        &self,
        application_id: &str,
    ) -> crate::Result<Vec<crate::models::WorkflowRow>> {
        Ok(self.workflows.list_by_origin(application_id).await?)
    }

    pub async fn list_unfinished_by_origin_prefix(
        &self,
        application_id: &str,
        prefix: &str,
    ) -> crate::Result<Vec<crate::models::WorkflowRow>> {
        Ok(self
            .workflows
            .list_unfinished_by_origin_prefix(application_id, prefix)
            .await?)
    }

    pub async fn delivery_target(
        &self,
        workflow_id: &str,
    ) -> crate::Result<Option<pontia_core::delivery::DeliveryTarget>> {
        Ok(self.workflows.delivery_target(workflow_id).await?)
    }
}
