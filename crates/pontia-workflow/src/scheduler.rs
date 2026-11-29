use crate::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord, WorkflowState};
use pontia_agent_control::SessionCommandService;

use uuid::Uuid;

use crate::{
    Error, Result, RunWorkflowOutcome, RunWorkflowRequest, SessionCreator, StartWorkflowOutcome,
    activation::activate_node, validation::validate_run_request,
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
            node.phase = node.phase.trim().to_string();
        }
        let mut nodes = Vec::with_capacity(request.nodes.len());
        for (index, definition) in request.nodes.iter().enumerate() {
            let node_id = format!("node_{}", Uuid::now_v7());
            nodes.push(CreateWorkflowNodeRecord {
                node_id,
                workflow_id: request.workflow_id.clone(),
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
            node_id: started.node_id,
            session_id: started.session_id,
        })
    }

    pub async fn start(&self, workflow_id: &str) -> Result<StartWorkflowOutcome> {
        let workflow = self
            .repository
            .get_workflow(workflow_id)
            .await?
            .ok_or_else(|| Error::WorkflowNotFound(workflow_id.to_string()))?;
        let nodes = self.repository.list_nodes(workflow_id).await?;
        let root = nodes
            .into_iter()
            .next()
            .ok_or_else(|| Error::RootNodeNotFound(workflow_id.to_string()))?;

        self.repository
            .start_workflow(workflow_id, &Uuid::now_v7().to_string())
            .await?;
        let session_id =
            match activate_node(&self.sessions, &self.repository, &workflow, &root, None).await {
                Ok(session_id) => session_id,
                Err(failure) => {
                    self.repository
                        .fail_workflow(
                            workflow_id,
                            &root.node_id,
                            &Uuid::now_v7().to_string(),
                            &failure.failure_message,
                        )
                        .await?;
                    return Err(failure.error);
                }
            };

        Ok(StartWorkflowOutcome {
            node_id: root.node_id,
            session_id,
        })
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
}
