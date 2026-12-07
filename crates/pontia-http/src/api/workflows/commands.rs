use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use pontia_application::AppState;
use pontia_workflow::WorkflowState;
use pontia_workflow::{RunWorkflowRequest, WorkflowNodeDefinition, WorkflowScheduler};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::response::{ApiError, ApiResponse, ok};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowRunRequest {
    session_id: String,
    runtime_id: Option<String>,
    workflow_id: String,
    title: String,
    cwd: String,
    nodes: Vec<WorkflowNodeDefinition>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowBlockRequest {
    reason: String,
    session_id: String,
    runtime_id: Option<String>,
}

pub(crate) async fn run_workflow(
    State((state, workflows)): State<(AppState, WorkflowState)>,
    caller: Option<axum::Extension<super::WorkflowCaller>>,
    request: Result<Json<WorkflowRunRequest>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    let target = if let Some(axum::Extension(caller)) = caller {
        if request.session_id != caller.session_id {
            return Err(ApiError::custom(
                axum::http::StatusCode::FORBIDDEN,
                "forbidden",
                "Workflow initiator must match the authenticated Session",
            ));
        }
        Some(caller.target)
    } else {
        None
    };
    let workflow_id = request.workflow_id;
    let scheduler = WorkflowScheduler::new(workflows, state.control().clone());
    let outcome = scheduler
        .run(RunWorkflowRequest {
            target,
            workflow_id,
            session_id: request.session_id,
            runtime_id: request.runtime_id,
            title: request.title,
            cwd: request.cwd,
            nodes: request.nodes,
        })
        .await
        .map_err(map_command_error)?;
    Ok(ok(json!({
        "workflow_id": outcome.workflow_id,
        "started_nodes": outcome.started_nodes,
    })))
}

pub async fn block_workflow_node(
    caller: Option<axum::Extension<super::Principal>>,
    State((state, workflows)): State<(AppState, WorkflowState)>,
    request: Result<Json<WorkflowBlockRequest>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    if let Some(axum::Extension(super::Principal::Session(session))) = caller
        && session != request.session_id
    {
        return Err(super::forbidden());
    }
    WorkflowScheduler::new(workflows, state.control().clone())
        .block(
            &request.session_id,
            request.runtime_id.as_deref(),
            &request.reason,
        )
        .await
        .map_err(map_command_error)?;
    Ok(ok(json!({"blocked":true})))
}

pub(super) fn map_command_error(error: pontia_workflow::Error) -> ApiError {
    use axum::http::StatusCode;
    use pontia_core::Error as CoreError;
    use pontia_workflow::Error as WorkflowError;

    match error {
        WorkflowError::Pontia(CoreError::Domain(message)) => {
            ApiError::custom(StatusCode::CONFLICT, "state_conflict", message)
        }
        WorkflowError::Pontia(error) => error.into(),
        WorkflowError::WorkflowNotFound(workflow_id) => {
            ApiError::not_found(format!("workflow {workflow_id} not found"))
        }
        WorkflowError::WorkflowNodeNotFound(node_id) => {
            ApiError::not_found(format!("workflow Agent Node {node_id} not found"))
        }
        conflict @ WorkflowError::RevisionConflict { current, .. } => ApiError::custom_with_meta(
            StatusCode::CONFLICT,
            "revision_conflict",
            conflict.to_string(),
            json!({"current_revision": current}),
        ),
        WorkflowError::NodeForSessionNotFound(session_id) => ApiError::not_found(format!(
            "session {session_id} is not bound to a workflow Agent Node"
        )),
        WorkflowError::InvalidMessage => ApiError::invalid_request(error.to_string()),
        WorkflowError::InvalidDefinition(message) => ApiError::invalid_request(message),
        WorkflowError::InvalidWorkflowId(workflow_id) => {
            ApiError::invalid_request(format!("invalid Workflow ID: {workflow_id}"))
        }
        WorkflowError::RuntimeControlUnavailable { .. } => {
            ApiError::custom(StatusCode::CONFLICT, "state_conflict", error.to_string())
        }
        WorkflowError::RootNodeNotFound(_)
        | WorkflowError::InvalidObservation(_)
        | WorkflowError::Io(_)
        | WorkflowError::Json(_) => ApiError::custom(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            error.to_string(),
        ),
    }
}
