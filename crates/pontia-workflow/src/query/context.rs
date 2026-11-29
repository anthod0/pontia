use serde::Serialize;

use super::{WorkflowDetailView, WorkflowQueryService};
use crate::{Error, Result};

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowContextView {
    pub workflow: WorkflowDetailView,
    pub current_node: Option<WorkflowNodeContextView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowNodeContextView {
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
        let current_node = match workflow.current_node_id.as_deref() {
            Some(current_node_id) => {
                let node = self
                    .workflows
                    .get_node(current_node_id)
                    .await?
                    .filter(|node| node.workflow_id == workflow_id)
                    .ok_or_else(|| Error::InvalidObservation(workflow_id.to_string()))?;
                Some(WorkflowNodeContextView {
                    instructions: node.instructions,
                })
            }
            None => None,
        };
        Ok(Some(WorkflowContextView {
            workflow,
            current_node,
        }))
    }
}
