use std::path::{Component, Path, PathBuf};

use crate::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord, WorkflowState};
use pontia_agent_control::SessionCommandService;

use uuid::Uuid;

use crate::{
    Error, Result, RunWorkflowOutcome, RunWorkflowRequest, SessionCreator, StartWorkflowOutcome,
    SubmitWorkflowNodeRequest,
    activation::activate_node,
    validation::{validate_handoff_file_name, validate_run_request},
};

pub struct WorkflowScheduler<S> {
    repository: WorkflowState,
    sessions: S,
    commands: SessionCommandService,
    pontia_home: PathBuf,
}

impl WorkflowScheduler<pontia_agent_control::AgentControl> {
    pub fn new(
        repository: WorkflowState,
        sessions: pontia_agent_control::AgentControl,
        pontia_home: PathBuf,
    ) -> Self {
        let commands = sessions.session_commands();
        Self::with_services(repository, sessions, commands, pontia_home)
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
        pontia_home: PathBuf,
    ) -> Self {
        Self {
            repository,
            sessions,
            commands,
            pontia_home,
        }
    }

    pub async fn run(&self, mut request: RunWorkflowRequest) -> Result<RunWorkflowOutcome> {
        validate_run_request(&request)?;
        self.ensure_control_target(&request.session_id, request.runtime_id.as_deref())
            .await?;
        validate_pontia_home_boundary(&self.pontia_home)?;
        for node in &mut request.nodes {
            node.phase = node.phase.trim().to_string();
            node.inputs.sort();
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
                inputs: serde_json::to_string(&definition.inputs)?,
                output: definition.output.clone(),
                execution_profile_id: Some(definition.execution_profile_id.clone()),
            });
        }
        let workflow_dir = self
            .pontia_home
            .join("workflows")
            .join(&request.workflow_id);
        let handoff_dir = workflow_dir.join("handoff");
        let workflows_dir = self.pontia_home.join("workflows");
        match std::fs::symlink_metadata(&workflows_dir) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(Error::InvalidWorkflowId(request.workflow_id));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        tokio::fs::create_dir_all(&workflows_dir).await?;
        tokio::fs::create_dir(&workflow_dir).await?;
        if let Err(error) = tokio::fs::create_dir(&handoff_dir).await {
            let _ = self.remove_workflow_tree(&workflow_dir).await;
            return Err(error.into());
        }
        for handoff in &request.handoffs {
            if let Err(error) =
                tokio::fs::write(handoff_dir.join(&handoff.name), &handoff.content).await
            {
                let _ = self.remove_workflow_tree(&workflow_dir).await;
                return Err(error.into());
            }
        }
        let record = CreateWorkflowRecord {
            initiator_session_id: request.session_id,
            workflow_id: request.workflow_id.clone(),
            title: request.title,
            cwd: request.cwd,
            state: "pending".to_string(),
        };
        let created = match request.target {
            Some(target) => {
                self.repository
                    .create_definition_for_target(record, nodes, target)
                    .await
            }
            None => self.repository.create_definition(record, nodes).await,
        };
        if let Err(error) = created {
            let _ = self.remove_workflow_tree(&workflow_dir).await;
            return Err(error.into());
        }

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
        validate_pontia_home_boundary(&self.pontia_home)?;
        let handoff_dir = self.handoff_dir(workflow_id);
        if let Err(error) = tokio::fs::create_dir_all(&handoff_dir).await {
            let failure_message = format!(
                "failed to create Workflow Handoff directory {}: {error}",
                handoff_dir.display()
            );
            self.repository
                .fail_workflow(
                    workflow_id,
                    &root.node_id,
                    &Uuid::now_v7().to_string(),
                    &failure_message,
                )
                .await?;
            return Err(error.into());
        }
        let session_id = match activate_node(
            &self.sessions,
            &self.repository,
            &workflow,
            &root,
            &handoff_dir,
        )
        .await
        {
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

    pub async fn terminate(&self, session_id: &str, runtime_id: Option<&str>) -> Result<()> {
        self.ensure_control_target(session_id, runtime_id).await?;
        let node = self
            .repository
            .get_node_by_session(session_id)
            .await?
            .ok_or_else(|| Error::NodeForSessionNotFound(session_id.to_owned()))?;
        let directory = self
            .pontia_home
            .join("workflows")
            .join(&node.workflow_id)
            .join("nodes")
            .join(&node.node_id);
        let path = directory.join("termination.md");
        let metadata = tokio::fs::symlink_metadata(&path).await.map_err(|error| {
            Error::AgentFileUnavailable {
                path: path.display().to_string(),
                message: error.to_string(),
            }
        })?;
        if !metadata.is_file()
            || metadata.len() > 64 * 1024
            || tokio::fs::canonicalize(&path).await? != path
        {
            return Err(Error::AgentFileUnavailable {
                path: path.display().to_string(),
                message: "expected a regular termination report of at most 64 KiB".into(),
            });
        }
        let reason = tokio::fs::read_to_string(&path).await?;
        if reason.trim().is_empty() {
            return Err(Error::InvalidDefinition(
                "termination reason must not be empty".into(),
            ));
        }
        self.repository
            .request_termination(&node.node_id, session_id, runtime_id, reason.trim())
            .await?;
        Ok(())
    }

    pub async fn submit(&self, request: SubmitWorkflowNodeRequest) -> Result<()> {
        let node = self
            .repository
            .get_node_by_session(&request.session_id)
            .await?
            .ok_or_else(|| Error::NodeForSessionNotFound(request.session_id.clone()))?;
        let workflow = self
            .repository
            .get_workflow(&node.workflow_id)
            .await?
            .ok_or_else(|| Error::WorkflowNotFound(node.workflow_id.clone()))?;
        if workflow.state != "running" {
            return Err(Error::WorkflowNotRunning {
                workflow_id: workflow.workflow_id,
                state: workflow.state,
            });
        }
        if let Some(conflicting) = self
            .repository
            .list_nodes(&workflow.workflow_id)
            .await?
            .into_iter()
            .find(|candidate| candidate.node_id != node.node_id && candidate.output == node.output)
        {
            return Err(Error::InvalidDefinition(format!(
                "Agent Node {} output {} conflicts with Agent Node {}; every Agent Node must use a unique output name so each Handoff file has exactly one writer",
                node.title, node.output, conflicting.title
            )));
        }
        if let Err(error) = self
            .ensure_control_target(&request.session_id, request.runtime_id.as_deref())
            .await
        {
            if matches!(error, Error::RuntimeControlUnavailable { .. }) {
                let failure_message = format!(
                    "runtime binding is unavailable for Workflow Session {}: {error}",
                    request.session_id
                );
                self.repository
                    .fail_workflow(
                        &workflow.workflow_id,
                        &node.node_id,
                        &Uuid::now_v7().to_string(),
                        &failure_message,
                    )
                    .await?;
            }
            return Err(error);
        }
        validate_handoff_file_name(&node.output)?;
        validate_pontia_home_boundary(&self.pontia_home)?;
        let output_file = self.handoff_dir(&workflow.workflow_id).join(&node.output);
        let metadata = tokio::fs::symlink_metadata(&output_file)
            .await
            .map_err(|error| Error::AgentFileUnavailable {
                path: output_file.display().to_string(),
                message: error.to_string(),
            })?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(Error::AgentFileUnavailable {
                path: output_file.display().to_string(),
                message: "expected a regular file written by the Agent Node".to_string(),
            });
        }
        self.repository
            .record_node_submission_for_target(
                &node.node_id,
                request.runtime_id.as_deref(),
                &Uuid::now_v7().to_string(),
            )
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

    async fn remove_workflow_tree(&self, target: &Path) -> Result<()> {
        validate_pontia_home_boundary(&self.pontia_home)?;
        let workflows_dir = self.pontia_home.join("workflows");
        let name = target
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .ok_or_else(|| Error::InvalidWorkflowId(target.display().to_string()))?;
        if target.parent() != Some(workflows_dir.as_path())
            || target == workflows_dir
            || !name.starts_with("wf_")
        {
            return Err(Error::InvalidWorkflowId(target.display().to_string()));
        }
        for path in [&workflows_dir, target] {
            let metadata = std::fs::symlink_metadata(path)?;
            if metadata.file_type().is_symlink() {
                return Err(Error::InvalidWorkflowId(target.display().to_string()));
            }
        }
        tokio::fs::remove_dir_all(target).await?;
        Ok(())
    }

    fn handoff_dir(&self, workflow_id: &str) -> PathBuf {
        self.pontia_home
            .join("workflows")
            .join(workflow_id)
            .join("handoff")
    }
}

fn validate_pontia_home_boundary(pontia_home: &Path) -> Result<()> {
    if pontia_home.as_os_str().is_empty()
        || !pontia_home.is_absolute()
        || pontia_home.parent().is_none()
        || pontia_home
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(Error::InvalidWorkflowId(pontia_home.display().to_string()));
    }
    match std::fs::symlink_metadata(pontia_home) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(Error::InvalidWorkflowId(pontia_home.display().to_string()))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}
