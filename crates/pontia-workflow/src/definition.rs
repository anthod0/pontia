use crate::{EditWorkflowOutcome, EditWorkflowRequest, Result, WorkflowState};

#[derive(Clone)]
pub struct WorkflowDefinitionService {
    workflows: WorkflowState,
}

impl WorkflowDefinitionService {
    pub fn new(workflows: WorkflowState) -> Self {
        Self { workflows }
    }

    pub async fn edit(
        &self,
        workflow_id: &str,
        request: EditWorkflowRequest,
    ) -> Result<EditWorkflowOutcome> {
        self.workflows.edit_definition(workflow_id, request).await
    }
}
