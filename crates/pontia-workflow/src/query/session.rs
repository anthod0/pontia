use serde::Serialize;

use super::WorkflowQueryService;
use crate::Result;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionWorkflowView {
    pub has_related_workflows: bool,
    pub agent_node: Option<SessionWorkflowAgentNodeView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionWorkflowAgentNodeView {
    pub workflow_id: String,
    pub node_id: String,
}

impl WorkflowQueryService {
    pub async fn get_session_workflow(
        &self,
        session_id: &str,
    ) -> Result<Option<SessionWorkflowView>> {
        if self.queries.get_session(session_id).await?.is_none() {
            return Ok(None);
        }
        let agent_node = self
            .workflows
            .get_node_by_session(session_id)
            .await?
            .map(|node| SessionWorkflowAgentNodeView {
                workflow_id: node.workflow_id,
                node_id: node.node_id,
            });
        let has_related_workflows = agent_node.is_some()
            || self
                .workflows
                .session_has_related_workflows(session_id)
                .await?;
        Ok(Some(SessionWorkflowView {
            has_related_workflows,
            agent_node,
        }))
    }
}
