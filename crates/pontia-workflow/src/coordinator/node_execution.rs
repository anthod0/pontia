use crate::models::WorkflowRow;
use pontia_agent_control::TurnTimelineServiceError as TimelineError;
use uuid::Uuid;

use super::{AgentTerminal, WorkflowRuntime};
use crate::{Result, SessionCreator, activation::activate_node};

impl<S> WorkflowRuntime<S>
where
    S: SessionCreator + Send + Sync + 'static,
{
    async fn final_reply(
        &self,
        session_id: &str,
        turn_id: &str,
    ) -> std::result::Result<Option<String>, TimelineError> {
        use pontia_agent_control::{MessageCategory, SessionMessagesQuery, TurnTimelineDirection};
        let page = self
            .timeline
            .messages(SessionMessagesQuery {
                session_id: session_id.into(),
                turn_id: Some(turn_id.into()),
                direction: TurnTimelineDirection::Backward,
                limit: 1,
                categories: vec![MessageCategory::Assistant],
                history_source: None,
            })
            .await?;
        Ok(page
            .items
            .into_iter()
            .rev()
            .find(|entry| {
                entry.turn_id.as_deref() == Some(turn_id)
                    && entry.item.kind == "assistant"
                    && !entry.item.content_preview.trim().is_empty()
            })
            .map(|entry| entry.item.content_preview))
    }

    async fn complete_node_turn(
        &self,
        workflow_id: &str,
        node_id: &str,
        session_id: &str,
        terminal: AgentTerminal,
        event: &pontia_agent_control::queries::TerminalSessionEvent,
        completed_turn: Option<&str>,
    ) -> Result<Option<String>> {
        let failure = if let Some(turn_id) = completed_turn {
            match self.final_reply(session_id, turn_id).await {
                Ok(Some(reply)) => {
                    self.repository.record_reply(node_id, &reply).await?;
                    return Ok(Some(reply));
                }
                Ok(None) => format!("Turn {turn_id} has no final assistant reply"),
                Err(TimelineError::Inner(error)) => return Err(error.into()),
                Err(error) => {
                    let message = format!("Cannot read final reply for Turn {turn_id}: {error:?}");
                    // Native transcript writes may settle after the terminal event.
                    if matches!(
                        error,
                        TimelineError::Pending
                            | TimelineError::SourceUnavailable
                            | TimelineError::TurnUnavailable { .. }
                            | TimelineError::NativeAssociationUnavailable { .. }
                    ) && time::OffsetDateTime::parse(
                        &event.created_at,
                        &time::format_description::well_known::Rfc3339,
                    )
                    .is_ok_and(|at| pontia_core::time::utc_now() - at < time::Duration::minutes(1))
                    {
                        return Err(pontia_core::Error::Unavailable(message).into());
                    }
                    message
                }
            }
        } else {
            format!(
                "Agent Node {node_id} ended with {} without a completed Turn",
                terminal.event_type()
            )
        };
        self.repository
            .fail_unfinished_workflow_node(
                workflow_id,
                node_id,
                &Uuid::now_v7().to_string(),
                &failure,
                &event.event_id,
            )
            .await?;
        if terminal != AgentTerminal::SessionExited
            && let Err(error) = self
                .commands
                .request_exit(session_id, event.runtime_id.as_deref())
                .await
        {
            tracing::warn!(workflow_id, session_id, %error, "failed to request graceful Session cleanup");
        }
        Ok(None)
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

        let id = || Uuid::now_v7().to_string();
        let turns = self.repository.queries.list_turns(session_id).await?;
        let last = turns.last();
        if terminal != AgentTerminal::SessionExited
            && last.is_some_and(|turn| Some(turn.turn_id.as_str()) != event.turn_id.as_deref())
        {
            return Ok(());
        }
        if let Some(reason) = &node.blocked_reason {
            self.repository
                .finish_blocked_node(workflow_id, &node.node_id, &id(), reason)
                .await?;
            return Ok(());
        }
        let reply = match &node.final_reply {
            Some(reply) => reply.clone(),
            None => {
                let completed_turn = last
                    .filter(|turn| {
                        turn.state == "completed"
                            && matches!(
                                terminal,
                                AgentTerminal::TurnCompleted | AgentTerminal::SessionExited
                            )
                    })
                    .map(|turn| turn.turn_id.as_str());
                let Some(reply) = self
                    .complete_node_turn(
                        workflow_id,
                        &node.node_id,
                        session_id,
                        terminal,
                        &event,
                        completed_turn,
                    )
                    .await?
                else {
                    return Ok(());
                };
                reply
            }
        };

        if terminal != AgentTerminal::SessionExited {
            self.commands.exit_when_done(session_id).await?;
        }
        let Some(downstream) = nodes.get(index + 1) else {
            self.repository
                .complete_workflow(workflow_id, &Uuid::now_v7().to_string())
                .await?;
            return Ok(());
        };

        if let Err(failure) = activate_node(
            &self.sessions,
            &self.repository,
            workflow,
            downstream,
            Some(&reply),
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
