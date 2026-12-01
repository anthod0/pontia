use pontia_agent_control::queries::TimePage;
use pontia_core::delivery::DeliveryTarget;

use super::WorkflowQueryService;
use crate::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetWorkflowTimelineEntry {
    pub workflow_id: String,
    pub title: String,
    pub created_at: String,
    pub timeline_ms: i64,
}

impl From<crate::repository::TargetWorkflowTimelineRow> for TargetWorkflowTimelineEntry {
    fn from(row: crate::repository::TargetWorkflowTimelineRow) -> Self {
        Self {
            workflow_id: row.workflow_id,
            title: row.title,
            created_at: row.created_at,
            timeline_ms: row.timeline_ms,
        }
    }
}

impl WorkflowQueryService {
    pub async fn target_workflow_timeline_page(
        &self,
        target: &DeliveryTarget,
        page: TimePage<'_>,
        limit: u32,
    ) -> Result<Vec<TargetWorkflowTimelineEntry>> {
        Ok(self
            .workflows
            .target_workflow_timeline_page(target, page, limit)
            .await?
            .into_iter()
            .map(TargetWorkflowTimelineEntry::from)
            .collect())
    }

    pub async fn target_workflow_timeline_entry(
        &self,
        target: &DeliveryTarget,
        workflow_id: &str,
    ) -> Result<Option<TargetWorkflowTimelineEntry>> {
        Ok(self
            .workflows
            .target_workflow_timeline_entry(target, workflow_id)
            .await?
            .map(TargetWorkflowTimelineEntry::from))
    }
}

#[cfg(test)]
mod tests;
