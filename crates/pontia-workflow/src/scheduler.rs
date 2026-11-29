use crate::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord, WorkflowState};
use pontia_agent_control::SessionCommandService;

use uuid::Uuid;

use crate::{
    Error, Result, RunWorkflowOutcome, RunWorkflowRequest, SessionCreator, StartWorkflowOutcome,
    StartedWorkflowNode,
    activation::{ActivationNotification, activate_claimed_node},
    validation::validate_run_request,
};

pub struct WorkflowScheduler<S> {
    repository: WorkflowState,
    sessions: S,
    commands: SessionCommandService,
}

impl WorkflowScheduler<pontia_agent_control::AgentControl> {
    pub fn new(repository: WorkflowState, sessions: pontia_agent_control::AgentControl) -> Self {
        let commands = sessions.session_commands();
        Self::with_services(repository, sessions, commands)
    }
}

impl<S> WorkflowScheduler<S>
where
    S: SessionCreator,
{
    pub fn with_services(
        repository: WorkflowState,
        sessions: S,
        commands: SessionCommandService,
    ) -> Self {
        Self {
            repository,
            sessions,
            commands,
        }
    }

    pub async fn run(&self, mut request: RunWorkflowRequest) -> Result<RunWorkflowOutcome> {
        validate_run_request(&request)?;
        self.ensure_control_target(&request.session_id, request.runtime_id.as_deref())
            .await?;
        for node in &mut request.nodes {
            node.id = node.id.trim().to_string();
            node.phase = node.phase.trim().to_string();
            for dependency in &mut node.depends_on {
                *dependency = dependency.trim().to_string();
            }
        }
        let mut nodes = Vec::with_capacity(request.nodes.len());
        for (index, definition) in request.nodes.iter().enumerate() {
            let node_id = format!("node_{}", Uuid::now_v7());
            nodes.push(CreateWorkflowNodeRecord {
                node_id,
                workflow_id: request.workflow_id.clone(),
                node_key: definition.id.clone(),
                depends_on: definition.depends_on.clone(),
                step_index: index as i64,
                phase: definition.phase.clone(),
                title: definition.title.clone(),
                instructions: definition.instructions.clone(),
                execution_profile_id: Some(definition.execution_profile_id.clone()),
            });
        }
        let record = CreateWorkflowRecord {
            initiator_session_id: request.session_id,
            workflow_id: request.workflow_id.clone(),
            title: request.title,
            cwd: request.cwd,
            state: "pending".to_string(),
        };
        match request.target {
            Some(target) => {
                self.repository
                    .create_definition_for_target(record, nodes, target)
                    .await
            }
            None => self.repository.create_definition(record, nodes).await,
        }?;

        let started = self.start(&request.workflow_id).await?;
        Ok(RunWorkflowOutcome {
            workflow_id: request.workflow_id,
            started_nodes: started.started_nodes,
        })
    }

    pub async fn start(&self, workflow_id: &str) -> Result<StartWorkflowOutcome> {
        let workflow = self
            .repository
            .get_workflow(workflow_id)
            .await?
            .ok_or_else(|| Error::WorkflowNotFound(workflow_id.to_string()))?;
        let nodes = self.repository.list_nodes(workflow_id).await?;
        let roots = nodes
            .iter()
            .filter(|node| node.depends_on.is_empty())
            .collect::<Vec<_>>();
        if roots.is_empty() {
            return Err(Error::RootNodeNotFound(workflow_id.to_string()));
        }

        self.repository.start_workflow(workflow_id).await?;
        let mut started_nodes = Vec::with_capacity(roots.len());
        for root in roots {
            let activated = match activate_claimed_node(
                &self.sessions,
                &self.repository,
                &workflow,
                root,
                &[],
                ActivationNotification::Deferred,
            )
            .await
            {
                Ok(activated) => activated,
                Err(failure) => {
                    self.repository
                        .fail_unfinished_workflow_node(
                            workflow_id,
                            &root.node_id,
                            &failure.failure_message,
                        )
                        .await?;
                    self.repository
                        .release_workflow_activations(workflow_id)
                        .await?;
                    self.exit_created_session(workflow_id, failure.session_id.as_deref())
                        .await;
                    self.exit_active_sessions(workflow_id).await;
                    return Err(failure.error);
                }
            };
            if !activated.workflow_running {
                if let Err(error) = self
                    .commands
                    .request_exit(&activated.session_id, None)
                    .await
                {
                    tracing::warn!(workflow_id, session_id = %activated.session_id, %error, "failed to clean up Session created after Workflow termination");
                }
                self.repository
                    .release_workflow_activations(workflow_id)
                    .await?;
                self.exit_active_sessions(workflow_id).await;
                return Err(Error::Pontia(pontia_core::Error::StateConflict(format!(
                    "workflow {workflow_id} stopped during startup"
                ))));
            }
            started_nodes.push(StartedWorkflowNode {
                id: root.node_key.clone(),
                node_id: root.node_id.clone(),
                session_id: activated.session_id,
            });
        }
        self.repository.notify_changed(workflow_id);
        Ok(StartWorkflowOutcome { started_nodes })
    }

    pub async fn block(
        &self,
        session_id: &str,
        runtime_id: Option<&str>,
        reason: &str,
    ) -> Result<()> {
        let reason = reason.trim();
        if reason.is_empty() {
            return Err(Error::InvalidDefinition(
                "block reason must not be empty".into(),
            ));
        }
        self.ensure_control_target(session_id, runtime_id).await?;
        let node = self
            .repository
            .get_node_by_session(session_id)
            .await?
            .ok_or_else(|| Error::NodeForSessionNotFound(session_id.into()))?;
        self.repository
            .block_node(&node.node_id, session_id, runtime_id, reason)
            .await?;
        Ok(())
    }

    async fn ensure_control_target(
        &self,
        session_id: &str,
        runtime_id: Option<&str>,
    ) -> Result<()> {
        self.commands
            .ensure_control_target(session_id, runtime_id)
            .await
            .map_err(|error| match error {
                pontia_core::Error::Unavailable(message)
                | pontia_core::Error::Unsupported(message)
                | pontia_core::Error::NotFound(message) => Error::RuntimeControlUnavailable {
                    session_id: session_id.into(),
                    message,
                },
                other => other.into(),
            })
    }

    async fn exit_active_sessions(&self, workflow_id: &str) {
        match self.repository.active_session_ids(workflow_id).await {
            Ok(session_ids) => {
                for session_id in session_ids {
                    if let Err(error) = self.commands.request_exit(&session_id, None).await {
                        tracing::warn!(workflow_id, %session_id, %error, "failed to stop Session after Workflow startup failure");
                    }
                }
            }
            Err(error) => {
                tracing::warn!(workflow_id, %error, "failed to list Sessions after Workflow startup failure")
            }
        }
    }

    async fn exit_created_session(&self, workflow_id: &str, session_id: Option<&str>) {
        if let Some(session_id) = session_id
            && let Err(error) = self.commands.request_exit(session_id, None).await
        {
            tracing::warn!(workflow_id, %session_id, %error, "failed to stop unbound Session after Workflow startup failure");
        }
    }
}
