mod commands;

pub(crate) use commands::run_workflow;
pub use commands::{WorkflowBlockRequest, WorkflowRunRequest, block_workflow_node};

use axum::{
    Json,
    extract::{Extension, Path, Query, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use pontia_application::AppState;
use pontia_workflow::WorkflowState;
use pontia_workflow::{
    EditWorkflowRequest, Error as WorkflowError, WorkflowControlService, WorkflowQueryService,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    authentication::{Principal, forbidden, principal},
    bots::bot_tool_error,
    idempotency::idempotent_api,
    response::{ApiError, ApiResponse, ok},
};

use pontia_core::delivery::DeliveryTarget;

#[derive(Clone)]
pub struct WorkflowCaller {
    session_id: String,
    target: DeliveryTarget,
    bot_id: Option<String>,
    topic_target: Option<DeliveryTarget>,
}

impl WorkflowCaller {
    fn is_bot(&self) -> bool {
        self.bot_id.is_some()
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowListQuery {
    bot_id: Option<String>,
    session_id: Option<String>,
}

pub(crate) async fn authenticate_workflow(
    State((bot, workflows)): State<(crate::BotState, WorkflowState)>,
    Path(params): Path<std::collections::HashMap<String, String>>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    request.extensions_mut().insert(bot.bots().clone());
    let Principal::Session(session) = principal(bot.app(), request.headers()).await? else {
        return Ok(next.run(request).await);
    };
    let path = request.uri().path();
    if let Some(node) = workflows.get_node_by_session(&session).await? {
        let own_context = request.method() == axum::http::Method::GET
            && params.get("workflow_id") == Some(&node.workflow_id);
        if !path.ends_with("/block") && !own_context {
            return Err(forbidden());
        }
        request.extensions_mut().insert(Principal::Session(session));
        return Ok(next.run(request).await);
    }
    if path.ends_with("/block") {
        return Err(forbidden());
    }
    let owned = bot
        .app()
        .control()
        .queries()
        .session_ownership(&session)
        .await?
        .is_some();
    let owner = if owned {
        Some(
            bot.bots()
                .require_conversation_session(&session)
                .await
                .map_err(bot_tool_error)?,
        )
    } else {
        None
    };
    let target = match &owner {
        Some((bot_id, None)) => DeliveryTarget::Application {
            application_id: "bot".into(),
            target_id: bot_id.clone(),
        },
        _ => DeliveryTarget::Session {
            session_id: session.clone(),
        },
    };
    let topic_target = owner
        .as_ref()
        .and_then(|(bot, topic)| topic.as_ref().map(|id| DeliveryTarget::bot_topic(bot, id)));
    if let Some(id) = params.get("workflow_id") {
        let delivery = workflows.delivery_target(id).await?;
        if !delivery
            .as_ref()
            .is_some_and(|value| value == &target || Some(value) == topic_target.as_ref())
        {
            return Err(ApiError::not_found(format!("workflow {id} not found")));
        }
    }
    let caller = WorkflowCaller {
        session_id: session,
        target,
        topic_target,
        bot_id: owner.map(|(bot_id, _)| bot_id),
    };
    request.extensions_mut().insert(caller);
    Ok(next.run(request).await)
}

pub async fn list_workflows(
    State((_, workflows)): State<(AppState, WorkflowState)>,
    caller: Option<Extension<WorkflowCaller>>,
    Query(query): Query<WorkflowListQuery>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let target = match caller.as_deref() {
        Some(caller)
            if query
                .bot_id
                .as_deref()
                .is_some_and(|id| caller.bot_id.as_deref() != Some(id)) =>
        {
            return Ok(ok(json!({ "workflows": [] })));
        }
        Some(caller) => Some(caller.target.clone()),
        None => query.bot_id.map(|target_id| DeliveryTarget::Application {
            application_id: "bot".into(),
            target_id,
        }),
    };
    let service = WorkflowQueryService::new(workflows);
    let mut workflows = service
        .list_workflows(u32::MAX, target.as_ref(), query.session_id.as_deref())
        .await
        .map_err(map_workflow_error)?;
    if let Some(topic) = caller.as_deref().and_then(|c| c.topic_target.as_ref()) {
        workflows.extend(
            service
                .list_workflows(u32::MAX, Some(topic), query.session_id.as_deref())
                .await
                .map_err(map_workflow_error)?,
        );
        workflows
            .sort_by(|a, b| (&b.created_at, &b.workflow_id).cmp(&(&a.created_at, &a.workflow_id)));
    }
    Ok(ok(json!({ "workflows": workflows })))
}

pub async fn pause_workflow(
    State((state, workflows)): State<(AppState, WorkflowState)>,
    caller: Option<Extension<WorkflowCaller>>,
    Extension(bots): Extension<pontia_bot::conversation::ConversationService>,
    headers: HeaderMap,
    Path(workflow_id): Path<String>,
) -> Result<Response, ApiError> {
    control_workflow(
        state,
        workflows,
        bots,
        caller.as_deref().is_some_and(WorkflowCaller::is_bot),
        headers,
        workflow_id,
        true,
    )
    .await
}

pub async fn resume_workflow(
    State((state, workflows)): State<(AppState, WorkflowState)>,
    caller: Option<Extension<WorkflowCaller>>,
    Extension(bots): Extension<pontia_bot::conversation::ConversationService>,
    headers: HeaderMap,
    Path(workflow_id): Path<String>,
) -> Result<Response, ApiError> {
    control_workflow(
        state,
        workflows,
        bots,
        caller.as_deref().is_some_and(WorkflowCaller::is_bot),
        headers,
        workflow_id,
        false,
    )
    .await
}

pub async fn cancel_workflow(
    State((state, workflows)): State<(AppState, WorkflowState)>,
    caller: Option<Extension<WorkflowCaller>>,
    Extension(bots): Extension<pontia_bot::conversation::ConversationService>,
    headers: HeaderMap,
    Path(workflow_id): Path<String>,
) -> Result<Response, ApiError> {
    let notice = workflow_user_notice(
        &workflows,
        caller.as_deref().is_some_and(WorkflowCaller::is_bot),
        &workflow_id,
    )
    .await?;
    let operation = format!("cancel_workflow:{workflow_id}");
    let action_state = state.clone();
    let action_workflow_id = workflow_id.clone();
    let action_workflows = workflows.clone();
    let outcome = idempotent_api(&state, &headers, operation, || async move {
        let outcome = WorkflowControlService::new(action_workflows, action_state.control())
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
    notify_user_workflow_control(
        &bots,
        notice,
        outcome.duplicate,
        &workflow_id,
        UserWorkflowControl::Cancelled,
    );
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkflowNodeMessage {
    message: String,
}

pub(crate) async fn send_workflow_message(
    State((state, workflows)): State<(AppState, WorkflowState)>,
    caller: Option<Extension<WorkflowCaller>>,
    headers: HeaderMap,
    Path((workflow_id, node_key)): Path<(String, String)>,
    request: Result<Json<WorkflowNodeMessage>, axum::extract::rejection::JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(request) = request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    let operation = format!("send_workflow_message:{}", json!([workflow_id, node_key]));
    let control = WorkflowControlService::new(workflows, state.control());
    let outcome = idempotent_api(&state, &headers, operation, || async move {
        if request.message.trim().is_empty() {
            return Err(commands::map_command_error(WorkflowError::InvalidMessage));
        }
        let message = if caller.as_deref().is_some_and(WorkflowCaller::is_bot) {
            format!("Source: Bot\n\n{}", request.message)
        } else {
            request.message
        };
        Ok(json!(
            control
                .send_to_node(&workflow_id, &node_key, &message)
                .await
                .map_err(commands::map_command_error)?
        ))
    })
    .await?;
    Ok(ok(outcome.data).into_response())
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
    bots: pontia_bot::conversation::ConversationService,
    bot_call: bool,
    headers: HeaderMap,
    workflow_id: String,
    pause: bool,
) -> Result<Response, ApiError> {
    let action = if pause { "pause" } else { "resume" };
    let notice = workflow_user_notice(&workflows, bot_call, &workflow_id).await?;
    let operation = format!("{action}_workflow:{workflow_id}");
    let action_state = state.clone();
    let action_workflow_id = workflow_id.clone();
    let action_workflows = workflows.clone();
    let outcome = idempotent_api(&state, &headers, operation, || async move {
        let control = WorkflowControlService::new(action_workflows.clone(), action_state.control());
        let control_outcome = if pause {
            control.pause(&action_workflow_id).await
        } else {
            control.resume(&action_workflow_id).await
        }
        .map_err(commands::map_command_error)?;
        let workflow = WorkflowQueryService::new(action_workflows)
            .get_workflow(&action_workflow_id)
            .await
            .map_err(commands::map_command_error)?
            .ok_or_else(|| {
                ApiError::not_found(format!("workflow {action_workflow_id} not found"))
            })?;
        Ok(json!({ "workflow": workflow, "control": control_outcome }))
    })
    .await?;
    notify_user_workflow_control(
        &bots,
        notice,
        outcome.duplicate,
        &workflow_id,
        if pause {
            UserWorkflowControl::Paused
        } else {
            UserWorkflowControl::Resumed
        },
    );
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}

struct WorkflowUserNotice {
    bot_id: String,
    title: String,
}

#[derive(Clone, Copy)]
enum UserWorkflowControl {
    Paused,
    Resumed,
    Cancelled,
}

impl UserWorkflowControl {
    fn action(self) -> &'static str {
        match self {
            Self::Paused => "paused",
            Self::Resumed => "resumed",
            Self::Cancelled => "cancelled",
        }
    }

    fn state(self) -> &'static str {
        match self {
            Self::Paused => "paused",
            Self::Resumed => "running",
            Self::Cancelled => "cancelled",
        }
    }
}

async fn workflow_user_notice(
    workflows: &WorkflowState,
    bot_call: bool,
    workflow_id: &str,
) -> Result<Option<WorkflowUserNotice>, ApiError> {
    if bot_call {
        return Ok(None);
    }
    let Some(DeliveryTarget::Application {
        application_id,
        target_id: bot_id,
    }) = workflows.delivery_target(workflow_id).await?
    else {
        return Ok(None);
    };
    if application_id != "bot" {
        return Ok(None);
    }
    let workflow = workflows
        .get_workflow(workflow_id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("workflow {workflow_id} not found")))?;
    Ok(Some(WorkflowUserNotice {
        bot_id,
        title: workflow.title,
    }))
}

fn notify_user_workflow_control(
    bots: &pontia_bot::conversation::ConversationService,
    notice: Option<WorkflowUserNotice>,
    duplicate: bool,
    workflow_id: &str,
    control: UserWorkflowControl,
) {
    let Some(notice) = notice.filter(|_| !duplicate) else {
        return;
    };
    bots.notify_system(
        &notice.bot_id,
        &format!("workflow-user-control:{workflow_id}:{}", control.action()),
        format!(
            "User {} Workflow {} ({workflow_id}).\nCurrent state: {}",
            control.action(),
            notice.title,
            control.state(),
        ),
    );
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

pub async fn get_session_workflow(
    State((_, workflows)): State<(AppState, WorkflowState)>,
    Path(session_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let workflow = WorkflowQueryService::new(workflows)
        .get_session_workflow(&session_id)
        .await
        .map_err(map_workflow_error)?
        .ok_or_else(|| ApiError::not_found(format!("session {session_id} not found")))?;
    Ok(ok(json!({ "workflow": workflow })))
}

pub(super) fn map_workflow_error(error: WorkflowError) -> ApiError {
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
