use std::path::{Component, Path};

use crate::{Error, Result, RunWorkflowRequest};

pub(crate) fn validate_run_request(request: &RunWorkflowRequest) -> Result<()> {
    validate_workflow_id(&request.workflow_id)?;
    if request.title.trim().is_empty() {
        return Err(Error::InvalidDefinition(
            "title must not be empty".to_string(),
        ));
    }
    if request.nodes.is_empty() {
        return Err(Error::InvalidDefinition(
            "at least one Agent Node is required".to_string(),
        ));
    }

    for node in &request.nodes {
        if node.title.trim().is_empty() {
            return Err(Error::InvalidDefinition(
                "Agent Node title must not be empty".to_string(),
            ));
        }
        let phase = node.phase.trim();
        if phase.is_empty() {
            return Err(Error::InvalidDefinition(
                "Agent Node phase must not be empty".to_string(),
            ));
        }
        if phase.chars().count() > 80 {
            return Err(Error::InvalidDefinition(
                "Agent Node phase must be at most 80 characters".to_string(),
            ));
        }
        if node.execution_profile_id.trim().is_empty() {
            return Err(Error::InvalidDefinition(format!(
                "Agent Node {} requires an Agent Profile",
                node.title
            )));
        }
    }
    Ok(())
}

fn validate_workflow_id(workflow_id: &str) -> Result<()> {
    let mut components = Path::new(workflow_id).components();
    if matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none()
        && workflow_id.starts_with("wf_")
    {
        return Ok(());
    }
    Err(Error::InvalidWorkflowId(workflow_id.to_string()))
}
