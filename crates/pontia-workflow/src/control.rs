use crate::repository::WorkflowState;
use pontia_agent_control::{
    ControlQueryService, InboxCommandService, InputPayload, SendMode, TurnCommandService,
};
use serde::Serialize;

use crate::{Error, Result};

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowControlOutcome {
    pub workflow_id: String,
    pub state: String,
    pub interrupt_requested: bool,
    pub continue_sent: bool,
}

#[derive(Clone)]
pub struct WorkflowControlService {
    queries: ControlQueryService,
    turns: TurnCommandService,
    inbox: std::sync::Arc<InboxCommandService>,
    workflows: WorkflowState,
}

impl WorkflowControlService {
    pub fn new(workflows: WorkflowState, app: &pontia_agent_control::AgentControl) -> Self {
        Self {
            workflows,
            queries: app.queries(),
            turns: app.turn_commands(),
            inbox: app.inbox_commands(),
        }
    }

    pub async fn pause(&self, workflow_id: &str) -> Result<WorkflowControlOutcome> {
        self.require_state(workflow_id, "running").await?;
        self.workflows.pause_workflow(workflow_id).await?;

        let mut interrupt_requested = false;
        for session_id in self.active_session_ids(workflow_id).await? {
            let session = self.queries.get_session(&session_id).await?;
            if session.as_ref().is_some_and(|session| {
                matches!(session.state.as_str(), "busy" | "waiting_for_interaction")
            }) {
                match self.turns.interrupt_current_turn(&session_id).await {
                    Ok(_) => interrupt_requested = true,
                    Err(pontia_core::Error::StateConflict(_)) => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }

        Ok(WorkflowControlOutcome {
            workflow_id: workflow_id.to_string(),
            state: "paused".to_string(),
            interrupt_requested,
            continue_sent: false,
        })
    }

    pub async fn resume(&self, workflow_id: &str) -> Result<WorkflowControlOutcome> {
        self.require_state(workflow_id, "paused").await?;
        let mut continue_sent = false;
        for session_id in self.active_session_ids(workflow_id).await? {
            let session = self.queries.get_session(&session_id).await?;
            if session
                .as_ref()
                .is_some_and(|session| session.state == "interrupted")
            {
                self.inbox
                    .send(&session_id, InputPayload::from("continue"), SendMode::Queue)
                    .await
                    .map_err(pontia_core::Error::from)?;
                continue_sent = true;
            }
        }

        self.workflows.resume_workflow(workflow_id).await?;
        Ok(WorkflowControlOutcome {
            workflow_id: workflow_id.to_string(),
            state: "running".to_string(),
            interrupt_requested: false,
            continue_sent,
        })
    }

    async fn active_session_ids(&self, workflow_id: &str) -> Result<Vec<String>> {
        let nodes = self.workflows.list_nodes(workflow_id).await?;
        Ok(nodes
            .into_iter()
            .filter(|node| {
                node.completed_at.is_none()
                    && node.blocked_reason.is_none()
                    && node.failure_message.is_none()
            })
            .filter_map(|node| node.session_id)
            .collect())
    }

    async fn require_state(&self, workflow_id: &str, expected: &str) -> Result<()> {
        let workflow = self
            .workflows
            .get_workflow(workflow_id)
            .await?
            .ok_or_else(|| Error::WorkflowNotFound(workflow_id.to_string()))?;
        if workflow.state != expected {
            return Err(pontia_core::Error::StateConflict(format!(
                "workflow {workflow_id} must be {expected}, but is {}",
                workflow.state
            ))
            .into());
        }
        Ok(())
    }
}
