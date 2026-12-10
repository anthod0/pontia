use pontia_agent_control::queries::TimePage;
use pontia_core::delivery::DeliveryTarget;

use super::WorkflowQueryService;
use crate::Result;

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct TargetWorkflowTimelineEntry {
    pub workflow_id: String,
    pub title: String,
    pub state: String,
    pub failure_message: Option<String>,
    pub created_at: String,
    pub timeline_ms: i64,
}

impl WorkflowQueryService {
    pub async fn target_workflow_timeline_page(
        &self,
        target: &DeliveryTarget,
        page: TimePage<'_>,
        limit: u32,
    ) -> Result<Vec<TargetWorkflowTimelineEntry>> {
        Ok(crate::repository::target_workflow_timeline_rows(
            &self.workflows.pool,
            target,
            page,
            limit,
            None,
        )
        .await?)
    }

    pub async fn target_workflow_timeline_entry(
        &self,
        target: &DeliveryTarget,
        workflow_id: &str,
    ) -> Result<Option<TargetWorkflowTimelineEntry>> {
        Ok(crate::repository::target_workflow_timeline_rows(
            &self.workflows.pool,
            target,
            TimePage::Latest,
            1,
            Some(workflow_id),
        )
        .await?
        .pop())
    }
}

#[cfg(test)]
mod tests;
