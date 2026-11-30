use std::collections::HashMap;

use pontia_core::delivery::DeliveryTarget;

use super::WorkflowQueryService;
use crate::{
    Result,
    models::{WorkflowNodeRow, WorkflowRow},
};

struct ActiveRow {
    workflow: WorkflowRow,
    node: Option<WorkflowNodeRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveWorkflowSummary {
    pub workflow_id: String,
    pub workflow_title: String,
    pub node_id: Option<String>,
    pub node_title: Option<String>,
    pub activity_at: String,
}

impl WorkflowQueryService {
    pub async fn active_workflows(
        &self,
        target: &DeliveryTarget,
    ) -> Result<Vec<ActiveWorkflowSummary>> {
        let workflows = self.workflows.list_active_workflows(target).await?;
        let mut active = Vec::new();
        for workflow in workflows {
            let mut has_active_node = false;
            for node in self.workflows.list_nodes(&workflow.workflow_id).await? {
                if node.completed_at.is_none()
                    && node.blocked_reason.is_none()
                    && node.failure_message.is_none()
                    && (node.activating || node.session_id.is_some())
                {
                    has_active_node = true;
                    active.push(ActiveRow {
                        workflow: workflow.clone(),
                        node: Some(node),
                    });
                }
            }
            if !has_active_node {
                active.push(ActiveRow {
                    workflow,
                    node: None,
                });
            }
        }
        let session_ids = active
            .iter()
            .filter_map(|active| active.node.as_ref()?.session_id.clone())
            .collect::<Vec<_>>();
        let session_times = self
            .queries
            .session_creation_summaries(&session_ids)
            .await?
            .into_iter()
            .map(|session| (session.session_id, session.created_at))
            .collect::<HashMap<_, _>>();

        Ok(active
            .into_iter()
            .map(|active| ActiveWorkflowSummary {
                workflow_id: active.workflow.workflow_id,
                workflow_title: active.workflow.title,
                node_id: active.node.as_ref().map(|node| node.node_id.clone()),
                node_title: active.node.as_ref().map(|node| node.title.clone()),
                activity_at: active
                    .node
                    .and_then(|node| node.session_id)
                    .and_then(|session_id| session_times.get(&session_id).cloned())
                    .unwrap_or(active.workflow.updated_at),
            })
            .collect())
    }
}
