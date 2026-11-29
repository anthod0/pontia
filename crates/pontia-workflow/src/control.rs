use crate::repository::WorkflowState;
use pontia_agent_control::{
    ControlQueryService, InboxCommandService, InputPayload, SendMode, SessionCommandService,
    TurnCommandService,
};
use serde::Serialize;

use crate::{EditWorkflowOutcome, EditWorkflowRequest, Error, Result};

const CANCEL_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(10);
const CANCEL_STATE_CONFLICT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowControlOutcome {
    pub workflow_id: String,
    pub state: String,
    pub interrupt_requested: bool,
    pub continue_sent: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CancelWorkflowOutcome {
    pub workflow_id: String,
    pub state: String,
    pub cancelled_at: String,
    pub exit_requested_session_ids: Vec<String>,
    pub exit_request_failed_session_ids: Vec<String>,
}

#[derive(Clone)]
pub struct WorkflowControlService {
    queries: ControlQueryService,
    turns: TurnCommandService,
    inbox: std::sync::Arc<InboxCommandService>,
    sessions: SessionCommandService,
    workflows: WorkflowState,
}

impl WorkflowControlService {
    pub fn new(workflows: WorkflowState, app: &pontia_agent_control::AgentControl) -> Self {
        Self {
            workflows,
            queries: app.queries(),
            turns: app.turn_commands(),
            inbox: app.inbox_commands(),
            sessions: app.session_commands(),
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

    pub async fn cancel(&self, workflow_id: &str) -> Result<CancelWorkflowOutcome> {
        let mut conflict_deadline = None;
        let cancelled = loop {
            let workflow = self
                .workflows
                .get_workflow(workflow_id)
                .await?
                .ok_or_else(|| Error::WorkflowNotFound(workflow_id.to_string()))?;
            match workflow.state.as_str() {
                "running" => match self.pause(workflow_id).await {
                    Ok(_) => continue,
                    Err(error) => {
                        let concurrent_conflict =
                            matches!(&error, Error::Pontia(pontia_core::Error::StateConflict(_)));
                        let state = self
                            .workflows
                            .get_workflow(workflow_id)
                            .await?
                            .ok_or_else(|| Error::WorkflowNotFound(workflow_id.to_string()))?
                            .state;
                        if state == "paused" {
                            tracing::warn!(workflow_id, %error, "Workflow paused during cancellation with an interruption error");
                            continue;
                        }
                        if concurrent_conflict {
                            wait_for_cancel_retry(workflow_id, &mut conflict_deadline).await?;
                            continue;
                        }
                        return Err(error);
                    }
                },
                "pending" | "paused" | "blocked" | "cancelled" => {
                    match self.workflows.cancel_workflow(workflow_id).await {
                        Ok(cancelled) => break cancelled,
                        Err(pontia_core::Error::StateConflict(_)) => {
                            wait_for_cancel_retry(workflow_id, &mut conflict_deadline).await?;
                        }
                        Err(error) => return Err(error.into()),
                    }
                }
                "completed" | "failed" => {
                    return Err(pontia_core::Error::StateConflict(format!(
                        "workflow {workflow_id} cannot be cancelled from {}",
                        workflow.state
                    ))
                    .into());
                }
                state => {
                    return Err(pontia_core::Error::StateConflict(format!(
                        "workflow {workflow_id} has unknown state {state}"
                    ))
                    .into());
                }
            }
        };
        let mut requested = Vec::with_capacity(cancelled.session_ids.len());
        let mut failed = Vec::new();
        for session_id in cancelled.session_ids {
            match self.sessions.request_exit(&session_id, None).await {
                Ok(_) => requested.push(session_id),
                Err(error) => {
                    tracing::warn!(workflow_id, %session_id, %error, "failed to request Workflow Session exit during cancellation");
                    failed.push(session_id);
                }
            }
        }
        Ok(CancelWorkflowOutcome {
            workflow_id: workflow_id.to_string(),
            state: "cancelled".to_string(),
            cancelled_at: cancelled.cancelled_at,
            exit_requested_session_ids: requested,
            exit_request_failed_session_ids: failed,
        })
    }

    pub async fn edit(
        &self,
        workflow_id: &str,
        request: EditWorkflowRequest,
    ) -> Result<EditWorkflowOutcome> {
        self.workflows.edit_definition(workflow_id, request).await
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

async fn wait_for_cancel_retry(
    workflow_id: &str,
    deadline: &mut Option<tokio::time::Instant>,
) -> Result<()> {
    let deadline = *deadline
        .get_or_insert_with(|| tokio::time::Instant::now() + CANCEL_STATE_CONFLICT_TIMEOUT);
    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
    if remaining.is_zero() {
        return Err(pontia_core::Error::StateConflict(format!(
            "timed out waiting for workflow {workflow_id} state conflict to clear during cancellation"
        ))
        .into());
    }
    tokio::time::sleep(remaining.min(CANCEL_RETRY_INTERVAL)).await;
    Ok(())
}
