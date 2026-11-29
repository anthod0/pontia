use serde::Serialize;

use super::{WorkflowDetailView, WorkflowQueryService};
use crate::{Error, Result};

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowContextView {
    pub workflow: WorkflowDetailView,
    pub active_nodes: Vec<WorkflowNodeContextView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowNodeContextView {
    pub id: String,
    pub node_id: String,
    pub phase: String,
    pub title: String,
    pub status: super::WorkflowAgentStatus,
    pub instructions: String,
}

impl WorkflowQueryService {
    pub async fn get_workflow_context(
        &self,
        workflow_id: &str,
    ) -> Result<Option<WorkflowContextView>> {
        let Some(workflow) = self.get_workflow(workflow_id).await? else {
            return Ok(None);
        };
        let mut active_nodes = Vec::with_capacity(workflow.active_node_ids.len());
        for active_node_id in &workflow.active_node_ids {
            let node = self
                .workflows
                .get_node(active_node_id)
                .await?
                .filter(|node| node.workflow_id == workflow_id)
                .ok_or_else(|| Error::InvalidObservation(workflow_id.to_string()))?;
            let view = workflow
                .nodes
                .iter()
                .find(|view| view.node_id == node.node_id)
                .ok_or_else(|| Error::InvalidObservation(workflow_id.to_string()))?;
            active_nodes.push(WorkflowNodeContextView {
                id: node.node_key,
                node_id: node.node_id,
                phase: node.phase,
                title: node.title,
                status: view.status,
                instructions: node.instructions,
            });
        }
        Ok(Some(WorkflowContextView {
            workflow,
            active_nodes,
        }))
    }
}
