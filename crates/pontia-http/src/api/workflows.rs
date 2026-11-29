mod commands;

pub(crate) use commands::run_workflow;
pub use commands::{WorkflowBlockRequest, WorkflowRunRequest, block_workflow_node};

use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use pontia_application::AppState;
use pontia_workflow::WorkflowState;
use pontia_workflow::{
    EditWorkflowRequest, Error as WorkflowError, WorkflowControlService, WorkflowQueryService,
};
use serde_json::{Value, json};

use super::{
    bot_context::authorize_tool,
    bots::bot_tool_error,
    idempotency::idempotent_api,
    response::{ApiError, ApiResponse, ok},
};

use pontia_bot::identity::{TOOL_SESSION_HEADER, TOOL_TOKEN_HEADER};
use pontia_core::delivery::DeliveryTarget;

#[derive(Clone)]
pub(crate) struct BotCaller {
    session_id: String,
    target: DeliveryTarget,
}

pub(crate) async fn authenticate_workflow(
    State((bot, workflows)): State<(crate::BotState, WorkflowState)>,
    Path(params): Path<std::collections::HashMap<String, String>>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let headers = request.headers();
    if !headers.contains_key(TOOL_TOKEN_HEADER) {
        return super::authenticate(State(bot.app().clone()), request, next).await;
    }
    let session = headers
        .get(TOOL_SESSION_HEADER)
        .and_then(|s| s.to_str().ok())
        .unwrap_or_default();
    authorize_tool(&bot, headers, session).await?;
    let owner = bot
        .bots()
        .require_bot(session)
        .await
        .map_err(bot_tool_error)?;
    let target = DeliveryTarget::Application {
        application_id: "bot".into(),
        target_id: owner.bot_id,
    };
    if let Some(id) = params.get("workflow_id")
        && !workflows.has_delivery_target(id, &target).await?
    {
        return Err(ApiError::not_found(format!("workflow {id} not found")));
    }
    let caller = BotCaller {
        session_id: session.into(),
        target,
    };
    request.extensions_mut().insert(caller);
    Ok(next.run(request).await)
}

pub async fn pause_workflow(
    State((state, workflows)): State<(AppState, WorkflowState)>,
    headers: HeaderMap,
    Path(workflow_id): Path<String>,
) -> Result<Response, ApiError> {
    control_workflow(state, workflows, headers, workflow_id, true).await
}

pub async fn resume_workflow(
    State((state, workflows)): State<(AppState, WorkflowState)>,
    headers: HeaderMap,
    Path(workflow_id): Path<String>,
) -> Result<Response, ApiError> {
    control_workflow(state, workflows, headers, workflow_id, false).await
}

pub async fn cancel_workflow(
    State((state, workflows)): State<(AppState, WorkflowState)>,
    headers: HeaderMap,
    Path(workflow_id): Path<String>,
) -> Result<Response, ApiError> {
    let operation = format!("cancel_workflow:{workflow_id}");
    let action_state = state.clone();
    let action_workflow_id = workflow_id.clone();
    let outcome = idempotent_api(&state, &headers, operation, || async move {
        let outcome = WorkflowControlService::new(workflows, action_state.control())
            .cancel(&action_workflow_id)
            .await
            .map_err(commands::map_command_error)?;
        Ok(json!({
            "workflow": {
                "workflow_id": outcome.workflow_id,
                "state": outcome.state,
            },
            "control": {
                "exit_requested_session_ids": outcome.exit_requested_session_ids,
                "exit_request_failed_session_ids": outcome.exit_request_failed_session_ids,
            }
        }))
    })
    .await?;
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}

pub async fn edit_workflow_definition(
    State((state, workflows)): State<(AppState, WorkflowState)>,
    headers: HeaderMap,
    Path(workflow_id): Path<String>,
    request: Result<Json<EditWorkflowRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    let operation = format!("edit_workflow_definition:{workflow_id}");
    let action_state = state.clone();
    let action_workflow_id = workflow_id.clone();
    let outcome = idempotent_api(&state, &headers, operation, || async move {
        let outcome = WorkflowControlService::new(workflows, action_state.control())
            .edit(&action_workflow_id, request)
            .await
            .map_err(commands::map_command_error)?;
        Ok(json!({
            "workflow": {
                "workflow_id": outcome.workflow_id,
                "state": outcome.state,
                "definition_revision": outcome.definition_revision,
            },
            "changes": {
                "updated": outcome.updated,
                "added": outcome.added,
                "removed": outcome.removed,
            }
        }))
    })
    .await?;
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}

async fn control_workflow(
    state: AppState,
    workflows: WorkflowState,
    headers: HeaderMap,
    workflow_id: String,
    pause: bool,
) -> Result<Response, ApiError> {
    let action = if pause { "pause" } else { "resume" };
    let operation = format!("{action}_workflow:{workflow_id}");
    let action_state = state.clone();
    let action_workflow_id = workflow_id.clone();
    let outcome = idempotent_api(&state, &headers, operation, || async move {
        let control = WorkflowControlService::new(workflows.clone(), action_state.control());
        let control_outcome = if pause {
            control.pause(&action_workflow_id).await
        } else {
            control.resume(&action_workflow_id).await
        }
        .map_err(commands::map_command_error)?;
        let workflow = WorkflowQueryService::new(workflows)
            .get_workflow(&action_workflow_id)
            .await
            .map_err(commands::map_command_error)?
            .ok_or_else(|| {
                ApiError::not_found(format!("workflow {action_workflow_id} not found"))
            })?;
        Ok(json!({ "workflow": workflow, "control": control_outcome }))
    })
    .await?;
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}

pub async fn get_workflow_context(
    State((_, workflows)): State<(AppState, WorkflowState)>,
    Path(workflow_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let context = WorkflowQueryService::new(workflows)
        .get_workflow_context(&workflow_id)
        .await
        .map_err(map_workflow_error)?
        .ok_or_else(|| ApiError::not_found(format!("workflow {workflow_id} not found")))?;
    Ok(ok(json!({ "context": context })))
}

fn map_workflow_error(error: WorkflowError) -> ApiError {
    match error {
        WorkflowError::Pontia(error) => error.into(),
        WorkflowError::InvalidObservation(workflow_id) => ApiError::custom(
            StatusCode::CONFLICT,
            "state_conflict",
            format!("workflow {workflow_id} cannot be observed because its definition is invalid"),
        ),
        other => ApiError::custom(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            other.to_string(),
        ),
    }
}
