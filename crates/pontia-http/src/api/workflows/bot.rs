use axum::{
    Json,
    extract::{Path, Query, State, rejection::JsonRejection},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use pontia_core::delivery::DeliveryTarget;
use pontia_workflow::WorkflowState;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    commands, control_workflow, get_workflow, get_workflow_context, get_workflow_timeline,
};
use crate::{
    BotState,
    api::{ApiError, ApiResponse, bot_context::authorize_tool, bots::bot_tool_error},
};

type Services = (BotState, WorkflowState);

async fn target(
    bot: &BotState,
    headers: &HeaderMap,
    session: &str,
) -> Result<DeliveryTarget, ApiError> {
    authorize_tool(bot, headers, session).await?;
    let owner = bot
        .bots()
        .require_bot(session)
        .await
        .map_err(bot_tool_error)?;
    Ok(DeliveryTarget::Application {
        application_id: "bot".into(),
        target_id: owner.bot_id,
    })
}

pub(crate) async fn run(
    State((bot, workflows)): State<Services>,
    headers: HeaderMap,
    request: Result<Json<commands::WorkflowRunRequest>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    let target = target(&bot, &headers, &request.session_id).await?;
    commands::launch(bot.app().clone(), workflows, request, Some(target)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Caller {
    session_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Action {
    Detail,
    Context,
    Timeline,
    Pause,
    Resume,
}

pub(crate) async fn operate(
    State((bot, workflows)): State<Services>,
    headers: HeaderMap,
    Path((id, action)): Path<(String, Action)>,
    request: Result<Json<Caller>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(caller) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    let target = target(&bot, &headers, &caller.session_id).await?;
    if !workflows.has_delivery_target(&id, &target).await? {
        return Err(ApiError::not_found(format!("workflow {id} not found")));
    }
    let state = bot.app().clone();
    match action {
        Action::Detail => Ok(get_workflow(State((state, workflows)), Path(id))
            .await?
            .into_response()),
        Action::Context => Ok(get_workflow_context(State((state, workflows)), Path(id))
            .await?
            .into_response()),
        Action::Timeline => Ok(get_workflow_timeline(State((state, workflows)), Path(id))
            .await?
            .into_response()),
        Action::Pause | Action::Resume => {
            control_workflow(
                state,
                workflows,
                headers,
                id,
                matches!(action, Action::Pause),
            )
            .await
        }
    }
}

pub(crate) async fn list(
    State((bot, workflows)): State<Services>,
    headers: HeaderMap,
    Query(query): Query<super::ListWorkflowsQuery>,
    request: Result<Json<Caller>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(caller) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    let target = target(&bot, &headers, &caller.session_id).await?;
    let limit = super::parse_limit(query.limit.as_deref())?;
    let workflows = pontia_workflow::WorkflowQueryService::new(workflows)
        .list_workflows(limit, Some(&target))
        .await
        .map_err(super::map_workflow_error)?;
    Ok(super::ok(json!({"workflows": workflows})))
}
