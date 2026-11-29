use crate::models::{WorkflowNodeRow, WorkflowRow};
use uuid::Uuid;

use super::{AgentTerminal, WorkflowRuntime};
use crate::{Result, SessionCreator, activation::activate_node};

impl<S> WorkflowRuntime<S>
where
    S: SessionCreator + Send + Sync + 'static,
{
    async fn reconcile_unsubmitted(
        &self,
        workflow: &WorkflowRow,
        node: &WorkflowNodeRow,
        session_id: &str,
        terminal: AgentTerminal,
        event: &pontia_agent_control::queries::TerminalSessionEvent,
    ) -> Result<()> {
        match terminal {
            AgentTerminal::TurnCompleted => {
                self.repository
                    .idle_unsubmitted_workflow_node(
                        &workflow.workflow_id,
                        &node.node_id,
                        &Uuid::now_v7().to_string(),
                        event.turn_id.as_deref(),
                    )
                    .await?;
            }
            AgentTerminal::TurnFailed
            | AgentTerminal::TurnInterrupted
            | AgentTerminal::SessionExited => {
                let failure_message = format!(
                    "Agent Client reported {} before Agent Node {} Submission",
                    terminal.event_type(),
                    node.node_id
                );
                self.repository
                    .fail_unsubmitted_workflow_node(
                        &workflow.workflow_id,
                        &node.node_id,
                        &Uuid::now_v7().to_string(),
                        &failure_message,
                        &event.event_id,
                    )
                    .await?;
                if terminal != AgentTerminal::SessionExited
                    && let Err(error) = self
                        .commands
                        .request_exit(session_id, event.runtime_id.as_deref())
                        .await
                {
                    tracing::warn!(workflow_id = %workflow.workflow_id, node_id = %node.node_id, session_id, %error, "failed to request graceful Session cleanup");
                }
            }
        }
        Ok(())
    }

    pub(super) async fn reconcile_node_execution(
        &self,
        workflow_id: &str,
        workflow: &WorkflowRow,
    ) -> Result<()> {
        let nodes = self.repository.list_nodes(workflow_id).await?;
        let Some((index, session_id)) = nodes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, node)| node.session_id.as_deref().map(|id| (index, id)))
        else {
            return Ok(());
        };
        let node = &nodes[index];
        let event = self
            .repository
            .queries
            .latest_terminal_event(session_id, None, None)
            .await?;
        if node.submitted_at.is_some()
            && event
                .as_ref()
                .is_none_or(|event| event.event_type != "session.exited")
        {
            self.commands.exit_when_done(session_id).await?;
            return Ok(());
        }
        let Some(event) = event else {
            return Ok(());
        };
        let Some(terminal) = AgentTerminal::from_event_type(&event.event_type) else {
            return Ok(());
        };
        if terminal == AgentTerminal::TurnInterrupted
            && self
                .repository
                .terminal_event_precedes_latest_resume(workflow_id, &event.created_at)
                .await?
        {
            return Ok(());
        }

        if node.submitted_at.is_none() {
            self.reconcile_unsubmitted(workflow, node, session_id, terminal, &event)
                .await?;
            return Ok(());
        }

        let Some(downstream) = nodes.get(index + 1) else {
            self.repository
                .complete_workflow(workflow_id, &Uuid::now_v7().to_string())
                .await?;
            return Ok(());
        };

        let handoff_dir = self
            .pontia_home
            .join("workflows")
            .join(workflow_id)
            .join("handoff");
        if let Err(failure) = activate_node(
            &self.sessions,
            &self.repository,
            workflow,
            downstream,
            &handoff_dir,
        )
        .await
        {
            tracing::error!(workflow_id, node_id = %downstream.node_id, error = %failure.error, "failed to activate downstream Workflow Agent Node");
            self.repository
                .fail_workflow(
                    workflow_id,
                    &downstream.node_id,
                    &Uuid::now_v7().to_string(),
                    &failure.failure_message,
                )
                .await?;
        }
        Ok(())
    }
}
