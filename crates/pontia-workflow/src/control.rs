use crate::repository::WorkflowState;
use pontia_agent_control::{
    InboxCommandService, InputPayload, SendMode, SendOutcome, SessionCommandService,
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

#[derive(Debug, Serialize)]
pub struct WorkflowSendOutcome {
    pub workflow_id: String,
    pub node_id: String,
    pub session_id: String,
    pub delivery: &'static str,
}

#[derive(Clone)]
pub struct WorkflowControlService {
    turns: TurnCommandService,
    inbox: std::sync::Arc<InboxCommandService>,
    sessions: SessionCommandService,
    workflows: WorkflowState,
    #[cfg(test)]
    cancel_state_conflict_timeout: std::time::Duration,
}

impl WorkflowControlService {
    pub fn new(workflows: WorkflowState, app: &pontia_agent_control::AgentControl) -> Self {
        Self {
            workflows,
            turns: app
                .turn_commands()
                .with_origin(pontia_agent_control::CommandOrigin::application("workflow")),
            inbox: app.inbox_commands(),
            sessions: app
                .session_commands()
                .with_origin(pontia_agent_control::CommandOrigin::application("workflow")),
            #[cfg(test)]
            cancel_state_conflict_timeout: CANCEL_STATE_CONFLICT_TIMEOUT,
        }
    }

    pub async fn send_to_node(
        &self,
        workflow_id: &str,
        node_key: &str,
        message: &str,
    ) -> Result<WorkflowSendOutcome> {
        if message.trim().is_empty() {
            return Err(Error::InvalidMessage);
        }
        let _guard = self.workflows.lock_control(workflow_id).await;
        let state = self
            .require_state(workflow_id, &["running", "blocked"])
            .await?;
        let node = self
            .workflows
            .get_node_by_key(workflow_id, node_key)
            .await?
            .ok_or_else(|| Error::WorkflowNodeNotFound(node_key.into()))?;
        let session_id = node
            .session_id
            .filter(|_| {
                !node.activating
                    && node.completed_at.is_none()
                    && (state == "blocked") == node.blocked_reason.is_some()
                    && node.failure_message.is_none()
            })
            .ok_or_else(|| {
                pontia_core::Error::StateConflict(format!(
                    "workflow node {node_key} cannot receive input while the workflow is {state}"
                ))
            })?;
        let outcome = if state == "blocked" {
            let session = self
                .workflows
                .queries
                .session_snapshot(&session_id)
                .await?
                .ok_or_else(|| {
                    pontia_core::Error::NotFound(format!("Session {session_id} not found"))
                })?;
            match session.state.as_str() {
                "exited" => self.sessions.resume_for_input(&session_id).await?,
                "error" => return Err(pontia_core::Error::StateConflict(format!(
                    "Session {session_id} is in error. Use workflow edit to reset node {node_key}."
                ))
                .into()),
                _ => {}
            }
            let input = InputPayload::new(message)
                .with_metadata(serde_json::json!({
                    "correlation_id": uuid::Uuid::now_v7().to_string()
                }))
                .force_queue();
            let outcome = self
                .inbox
                .send(&session_id, input, SendMode::Queue)
                .await
                .map_err(pontia_core::Error::from)?;
            let targets = self
                .workflows
                .resume_with_targets(workflow_id, "blocked", Some((&node.node_id, &session_id)))
                .await?;
            self.continue_targets(targets).await?;
            outcome
        } else {
            self.inbox
                .steer_active(&session_id, InputPayload::new(message))
                .await
                .map_err(pontia_core::Error::from)?
        };
        let delivery = match outcome {
            SendOutcome::Delivered => "accepted",
            SendOutcome::Queued { .. } => "queued",
        };
        Ok(WorkflowSendOutcome {
            workflow_id: workflow_id.into(),
            node_id: node_key.into(),
            session_id,
            delivery,
        })
    }

    pub async fn pause(&self, workflow_id: &str) -> Result<WorkflowControlOutcome> {
        let _guard = self.workflows.lock_control(workflow_id).await;
        self.require_state(workflow_id, &["running"]).await?;
        let targets = self.workflows.pause_with_targets(workflow_id).await?;
        let interrupt_requested = interrupt_targets(&self.turns, targets).await?;
        Ok(WorkflowControlOutcome {
            workflow_id: workflow_id.to_string(),
            state: "paused".to_string(),
            interrupt_requested,
            continue_sent: false,
        })
    }

    pub async fn resume(&self, workflow_id: &str) -> Result<WorkflowControlOutcome> {
        let _guard = self.workflows.lock_control(workflow_id).await;
        let state = self
            .require_state(workflow_id, &["paused", "blocked"])
            .await?;
        let targets = self
            .workflows
            .resume_with_targets(workflow_id, &state, None)
            .await?;
        let continue_sent = self.continue_targets(targets).await?;
        Ok(WorkflowControlOutcome {
            workflow_id: workflow_id.to_string(),
            state: "running".to_string(),
            interrupt_requested: false,
            continue_sent,
        })
    }

    async fn continue_targets(&self, targets: Vec<(String, Option<String>)>) -> Result<bool> {
        let mut continue_sent = false;
        for (session_id, turn_id) in targets {
            if let Some(turn_id) = turn_id {
                continue_sent |= self
                    .inbox
                    .continue_interrupted_turn(&session_id, &turn_id)
                    .await?;
            }
        }
        Ok(continue_sent)
    }

    pub async fn fail_pending(&self, workflow_id: &str, reason: &str) -> Result<()> {
        Ok(self.workflows.fail_pending(workflow_id, reason).await?)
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
                            wait_for_cancel_retry(
                                workflow_id,
                                &mut conflict_deadline,
                                self.cancel_state_conflict_timeout(),
                            )
                            .await?;
                            continue;
                        }
                        return Err(error);
                    }
                },
                "pending" | "paused" | "blocked" | "cancelled" => {
                    let _guard = self.workflows.lock_control(workflow_id).await;
                    match self.workflows.cancel_workflow(workflow_id).await {
                        Ok(cancelled) => break cancelled,
                        Err(pontia_core::Error::StateConflict(_)) => {
                            wait_for_cancel_retry(
                                workflow_id,
                                &mut conflict_deadline,
                                self.cancel_state_conflict_timeout(),
                            )
                            .await?;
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
        let _guard = self.workflows.lock_control(workflow_id).await;
        let (outcome, sessions) = self.workflows.edit_definition(workflow_id, request).await?;
        for session_id in sessions {
            if let Err(error) = self.sessions.request_exit(&session_id, None).await {
                tracing::warn!(workflow_id, %session_id, %error, "failed to close replaced Workflow Session");
            }
        }
        Ok(outcome)
    }

    async fn require_state(&self, workflow_id: &str, expected: &[&str]) -> Result<String> {
        let workflow = self
            .workflows
            .get_workflow(workflow_id)
            .await?
            .ok_or_else(|| Error::WorkflowNotFound(workflow_id.to_string()))?;
        if !expected.contains(&workflow.state.as_str()) {
            return Err(pontia_core::Error::StateConflict(format!(
                "workflow {workflow_id} must be {}, but is {}",
                expected.join(" or "),
                workflow.state
            ))
            .into());
        }
        Ok(workflow.state)
    }

    fn cancel_state_conflict_timeout(&self) -> std::time::Duration {
        #[cfg(test)]
        {
            self.cancel_state_conflict_timeout
        }
        #[cfg(not(test))]
        {
            CANCEL_STATE_CONFLICT_TIMEOUT
        }
    }
}

pub(crate) async fn interrupt_targets(
    turns: &TurnCommandService,
    targets: Vec<(String, Option<String>)>,
) -> Result<bool> {
    let mut interrupt_requested = false;
    let mut failure = None;
    for (session_id, turn_id) in targets {
        let interrupt = match turn_id {
            Some(turn_id) => turns.interrupt_turn(&session_id, &turn_id).await,
            None => turns.interrupt_waiting_session(&session_id).await,
        };
        match interrupt {
            Ok(_) => interrupt_requested = true,
            Err(pontia_core::Error::StateConflict(_)) => {}
            Err(error) => {
                tracing::warn!(%session_id, %error, "failed to interrupt Workflow Session");
                failure = Some(error);
            }
        }
    }

    failure.map_or(Ok(interrupt_requested), |error| Err(error.into()))
}

async fn wait_for_cancel_retry(
    workflow_id: &str,
    deadline: &mut Option<tokio::time::Instant>,
    timeout: std::time::Duration,
) -> Result<()> {
    let deadline = *deadline.get_or_insert_with(|| tokio::time::Instant::now() + timeout);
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

#[cfg(test)]
mod tests {
    use pontia_agent_control::{
        AgentControl, client_contract::test_registration, clients::ClientRegistry,
    };
    use pontia_storage_sqlite::{connect_sqlite, run_migrations};

    use super::*;
    use crate::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord};

    #[tokio::test]
    async fn cancel_stops_waiting_when_an_activation_remains_claimed() {
        let home = tempfile::tempdir().unwrap();
        let pool = connect_sqlite("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        let mut clients = ClientRegistry::default();
        clients.register(test_registration());
        let control = AgentControl::builder(pool.clone(), home.path().into())
            .clients(clients)
            .build();
        let repository = WorkflowState::new(pool, &control).await.unwrap();
        repository
            .create_definition(
                CreateWorkflowRecord {
                    initiator_session_id: Some("origin".into()),
                    workflow_id: "wf_stuck_activation".into(),
                    title: "Stuck activation".into(),
                    cwd: "/work".into(),
                    state: "running".into(),
                },
                vec![CreateWorkflowNodeRecord {
                    node_id: "node_wf_stuck_activation".into(),
                    workflow_id: "wf_stuck_activation".into(),
                    node_key: "work".into(),
                    depends_on: vec![],
                    step_index: 0,
                    phase: "Build".into(),
                    title: "Work".into(),
                    instructions: "Work".into(),
                    execution_profile_id: Some("coder".into()),
                }],
            )
            .await
            .unwrap();
        repository
            .claim_node_activation("wf_stuck_activation", "node_wf_stuck_activation")
            .await
            .unwrap();
        let mut service = WorkflowControlService::new(repository.clone(), &control);
        service.cancel_state_conflict_timeout = std::time::Duration::from_millis(50);

        let error = service.cancel("wf_stuck_activation").await.unwrap_err();

        assert!(matches!(
            error,
            Error::Pontia(pontia_core::Error::StateConflict(_))
        ));
        assert_eq!(
            repository
                .get_workflow("wf_stuck_activation")
                .await
                .unwrap()
                .unwrap()
                .state,
            "running"
        );
    }
}
