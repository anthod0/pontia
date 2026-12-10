use crate::models::WorkflowRow;
use pontia_agent_control::TurnTimelineServiceError as TimelineError;
use pontia_core::domain::FailureInfo;
use std::collections::{HashMap, HashSet};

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
                Ok(None) => FailureInfo::from_message(&format!(
                    "Turn {turn_id} has no final assistant reply"
                )),
                Err(TimelineError::Inner(error)) => return Err(error.into()),
                Err(error) => {
                    let message = format!("Cannot read final reply for Turn {turn_id}: {error:?}");
                    // Native transcript writes may settle after the terminal event.
                    if matches!(
                        error,
                        TimelineError::Pending(_)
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
                    FailureInfo::from_message(&message)
                }
            }
        } else {
            event.failure.clone().unwrap_or_else(|| {
                FailureInfo::from_message(&format!(
                    "Agent Node {node_id} ended with {} without a completed Turn",
                    event.event_type
                ))
            })
        };
        self.repository
            .fail_unfinished_workflow_node(workflow_id, node_id, &failure)
            .await?;
        if !terminal.is_session_terminal()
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
        let mut convergence_error = None;
        for node in nodes.iter().filter(|node| {
            node.session_id.is_some()
                && node.completed_at.is_none()
                && node.failure_message.is_none()
        }) {
            let session_id = node.session_id.as_deref().expect("filtered Session");
            let Some(mut event) = self
                .repository
                .queries
                .latest_terminal_event(session_id, None, None)
                .await?
            else {
                continue;
            };
            let Some(terminal) = AgentTerminal::from_event_type(&event.event_type) else {
                continue;
            };
            if !terminal.is_session_terminal()
                && node.blocked_reason.is_none()
                && self
                    .inbox
                    .has_unsettled_input_after(session_id, &event.event_id)
                    .await?
            {
                continue;
            }
            let turns = self.repository.queries.list_turns(session_id).await?;
            let last = turns.last();
            if terminal == AgentTerminal::SessionExited && event.failure.is_none() {
                event.failure = self
                    .repository
                    .queries
                    .session_outcome(session_id)
                    .await?
                    .and_then(|session| session.failure)
                    .or_else(|| last.and_then(|turn| turn.failure.clone()));
            }
            if !terminal.is_session_terminal()
                && last.is_some_and(|turn| Some(turn.turn_id.as_str()) != event.turn_id.as_deref())
            {
                continue;
            }
            if terminal == AgentTerminal::TurnInterrupted
                && let Some(turn_id) = event.turn_id.as_deref()
                && let Some(state) = self
                    .repository
                    .workflow_state_for_pause(&node.node_id, session_id, turn_id)
                    .await?
            {
                if state == "running" {
                    self.inbox
                        .continue_interrupted_turn(session_id, turn_id)
                        .await?;
                }
                continue;
            }
            if node.blocked_reason.is_some() {
                if nodes.iter().any(|node| node.activating) {
                    return Ok(());
                }
                let _guard = self.repository.lock_control(workflow_id).await;
                let targets = self
                    .repository
                    .suspend_with_targets(workflow_id, Some(&node.node_id))
                    .await?;
                crate::control::interrupt_targets(&self.turns, targets).await?;
                return Ok(());
            }
            if node.final_reply.is_none() {
                let completed_turn = last
                    .filter(|turn| {
                        turn.state == "completed"
                            && event.failure.is_none()
                            && matches!(
                                terminal,
                                AgentTerminal::TurnCompleted | AgentTerminal::SessionExited
                            )
                    })
                    .map(|turn| turn.turn_id.as_str());
                match self
                    .complete_node_turn(
                        workflow_id,
                        &node.node_id,
                        session_id,
                        terminal,
                        &event,
                        completed_turn,
                    )
                    .await
                {
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        self.exit_active_sessions(workflow_id).await;
                        return Ok(());
                    }
                    Err(error) => {
                        convergence_error = Some(error);
                        continue;
                    }
                }
            }
            if !terminal.is_session_terminal()
                && let Err(error) = self.commands.exit_when_done(session_id).await
            {
                convergence_error = Some(error.into());
            }
        }
        if let Some(error) = convergence_error {
            return Err(error);
        }

        let Some(current) = self.repository.get_workflow(workflow_id).await? else {
            return Ok(());
        };
        if current.state != "running" {
            if matches!(current.state.as_str(), "cancelled" | "failed") {
                self.exit_active_sessions(workflow_id).await;
            }
            return Ok(());
        }
        let nodes = self.repository.list_nodes(workflow_id).await?;
        if nodes.iter().any(|node| node.blocked_reason.is_some()) {
            return Ok(());
        }
        if nodes.iter().all(|node| node.completed_at.is_some()) {
            self.repository.complete_workflow(workflow_id).await?;
            return Ok(());
        }
        let completed = nodes
            .iter()
            .filter(|node| node.completed_at.is_some())
            .map(|node| node.node_key.as_str())
            .collect::<HashSet<_>>();
        let by_key = nodes
            .iter()
            .map(|node| (node.node_key.as_str(), node))
            .collect::<HashMap<_, _>>();
        for node in nodes.iter().filter(|node| {
            node.session_id.is_none()
                && !node.activating
                && node.completed_at.is_none()
                && node.blocked_reason.is_none()
                && node.failure_message.is_none()
                && node
                    .depends_on
                    .iter()
                    .all(|key| completed.contains(key.as_str()))
        }) {
            let dependencies = node
                .depends_on
                .iter()
                .map(|key| by_key[key.as_str()])
                .collect::<Vec<_>>();
            match activate_node(
                &self.sessions,
                &self.repository,
                workflow,
                node,
                &dependencies,
            )
            .await
            {
                Ok(Some(activated)) if !activated.workflow_running => {
                    if let Err(error) = self
                        .commands
                        .request_exit(&activated.session_id, None)
                        .await
                    {
                        tracing::warn!(workflow_id, session_id = %activated.session_id, %error, "failed to clean up Session created after Workflow termination");
                    }
                    self.exit_active_sessions(workflow_id).await;
                    return Ok(());
                }
                Ok(_) => {}
                Err(failure) => {
                    tracing::error!(workflow_id, node_id = %node.node_id, error = %failure.error, "failed to activate ready Workflow Agent Node");
                    self.repository
                        .fail_unfinished_workflow_node(
                            workflow_id,
                            &node.node_id,
                            &pontia_core::domain::FailureInfo::from_message(
                                &failure.failure_message,
                            ),
                        )
                        .await?;
                    if let Some(session_id) = failure.session_id.as_deref()
                        && let Err(error) = self.commands.request_exit(session_id, None).await
                    {
                        tracing::warn!(workflow_id, %session_id, %error, "failed to stop unbound Session after Workflow activation failure");
                    }
                    self.exit_active_sessions(workflow_id).await;
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    async fn exit_active_sessions(&self, workflow_id: &str) {
        match self.repository.active_session_ids(workflow_id).await {
            Ok(session_ids) => {
                for session_id in session_ids {
                    if let Err(error) = self.commands.request_exit(&session_id, None).await {
                        tracing::warn!(workflow_id, %session_id, %error, "failed to stop sibling Workflow Session");
                    }
                }
            }
            Err(error) => {
                tracing::warn!(workflow_id, %error, "failed to list active Workflow Sessions")
            }
        }
    }
}
