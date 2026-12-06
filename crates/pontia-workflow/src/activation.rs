use std::collections::BTreeMap;

use crate::{
    models::{WorkflowNodeRow, WorkflowRow},
    repository::WorkflowState,
};
use pontia_agent_control::{CreateSessionRequest, InitialTaskRequest};
use serde_json::json;

use crate::{Error, SessionCreator};

#[derive(Debug)]
pub(crate) struct ActivationFailure {
    pub(crate) error: Error,
    pub(crate) failure_message: String,
    pub(crate) session_id: Option<String>,
}

pub(crate) struct ActivatedNode {
    pub(crate) session_id: String,
    pub(crate) workflow_running: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum ActivationNotification {
    Immediate,
    Deferred,
}

pub(crate) async fn activate_node<S: SessionCreator>(
    sessions: &S,
    repository: &WorkflowState,
    workflow: &WorkflowRow,
    node: &WorkflowNodeRow,
    dependencies: &[&WorkflowNodeRow],
) -> std::result::Result<Option<ActivatedNode>, ActivationFailure> {
    let claimed = repository
        .claim_node_activation(&workflow.workflow_id, &node.node_id)
        .await
        .map_err(|error| ActivationFailure {
            failure_message: format!(
                "failed to claim activation for Workflow Agent Node {}: {error}",
                node.node_id
            ),
            error: error.into(),
            session_id: None,
        })?;
    if !claimed {
        return Ok(None);
    }

    let result = activate_claimed_node(
        sessions,
        repository,
        workflow,
        node,
        dependencies,
        ActivationNotification::Immediate,
    )
    .await
    .map(Some);
    if result.is_err()
        && let Err(error) = repository
            .release_node_activation(&workflow.workflow_id, &node.node_id)
            .await
    {
        tracing::error!(
            workflow_id = %workflow.workflow_id,
            node_id = %node.node_id,
            %error,
            "failed to release Workflow Agent Node activation claim"
        );
    }
    result
}

pub(crate) async fn activate_claimed_node<S: SessionCreator>(
    sessions: &S,
    repository: &WorkflowState,
    workflow: &WorkflowRow,
    node: &WorkflowNodeRow,
    dependencies: &[&WorkflowNodeRow],
    notification: ActivationNotification,
) -> std::result::Result<ActivatedNode, ActivationFailure> {
    let mut initial_task = format!(
        "You are an Agent Node in a workflow, managed by pontia.\n\n{}\n\nReturn your result in your final reply. If blocked, run `pontia workflow block --reason <TEXT>` and finish your turn.",
        node.instructions
    );
    if !dependencies.is_empty() {
        initial_task.push_str("\n\n## Dependency outputs");
        for dependency in dependencies {
            let Some(reply) = dependency.final_reply.as_deref() else {
                let failure_message = format!(
                    "Completed dependency {} has no final reply",
                    dependency.node_key
                );
                return Err(ActivationFailure {
                    error: Error::InvalidDefinition(failure_message.clone()),
                    failure_message,
                    session_id: None,
                });
            };
            initial_task.push_str(&format!(
                "\n\n<dependency id=\"{}\" title=\"{}\" phase=\"{}\">\n{}\n</dependency>",
                dependency.node_key,
                escape_attribute(&dependency.title),
                escape_attribute(&dependency.phase),
                reply
            ));
        }
    }
    let launch = match node.execution_profile_id.as_deref() {
        Some(id) => sessions.resolve_profile(id).await,
        None => Err(Error::InvalidDefinition(format!(
            "Agent Node {} requires an Agent Profile",
            node.node_id
        ))),
    }
    .map_err(|error| ActivationFailure {
        failure_message: format!(
            "Session configuration failed for Workflow Agent Node {}: {error}",
            node.node_id
        ),
        error,
        session_id: None,
    })?;
    let session_id = sessions
        .create_session(session_request(workflow, node, initial_task, launch))
        .await
        .map_err(|error| ActivationFailure {
            failure_message: format!(
                "Session creation failed for Workflow Agent Node {}: {error}",
                node.node_id
            ),
            error,
            session_id: None,
        })?;
    let state = match notification {
        ActivationNotification::Immediate => {
            repository
                .finish_node_activation(&node.node_id, &session_id)
                .await
        }
        ActivationNotification::Deferred => {
            repository
                .finish_node_activation_silently(&node.node_id, &session_id)
                .await
        }
    }
    .map_err(|error| ActivationFailure {
        failure_message: format!(
            "failed to bind Session {session_id} to Workflow Agent Node {}: {error}",
            node.node_id
        ),
        error: error.into(),
        session_id: Some(session_id.clone()),
    })?;
    Ok(ActivatedNode {
        session_id,
        workflow_running: state == "running",
    })
}

fn escape_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn session_request(
    workflow: &WorkflowRow,
    node: &WorkflowNodeRow,
    initial_task: String,
    launch: crate::ProfileSessionConfig,
) -> CreateSessionRequest {
    let runtime_environment = BTreeMap::from([(
        "PONTIA_WORKFLOW_ID".to_string(),
        workflow.workflow_id.clone(),
    )]);
    CreateSessionRequest {
        reasoning_effort: launch.reasoning_effort,
        launch_mode: Default::default(),
        mode: workflow.session_mode.unwrap_or(launch.mode),
        model: launch.model,
        ownership: Some(pontia_agent_control::SessionOwnership {
            application_id: "workflow".into(),
            reference: format!("node:{}", node.node_id),
        }),
        client_type: launch.client_type,
        title: Some(node.title.clone()),
        workspace: Some(workflow.cwd.clone()),
        workspace_id: None,
        handle: None,
        role: None,
        description: None,
        system_instructions: launch.system_instructions,
        include_standalone_session_instructions: false,
        metadata: launch.metadata,
        initial_task: Some(InitialTaskRequest {
            input: initial_task,
            metadata: json!({}),
        }),
        runtime_environment,
    }
}
