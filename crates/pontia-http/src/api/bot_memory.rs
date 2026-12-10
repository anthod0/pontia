use axum::{
    Json,
    extract::{Query, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
};
use pontia_bot::{
    memory::{Error, ListMemories, MemoryRequest},
    user::{self, ReplaceUser},
};
use serde_json::{Value, json};

use super::response::{ApiError, ApiResponse, ok};
use crate::BotState;

pub async fn memory_command(
    State(state): State<BotState>,
    headers: HeaderMap,
    request: Result<Json<MemoryRequest>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    super::bot_context::authorize_tool(&state, &headers, &request.session_id).await?;
    let response = state
        .memory_commands()
        .execute(request)
        .await
        .map_err(memory_error)?;
    Ok(ok(json!(response)))
}

fn memory_error(error: Error) -> ApiError {
    match error {
        Error::InvalidInput(message) => ApiError::invalid_request(message),
        Error::UserMemoryLimit => {
            ApiError::custom(StatusCode::CONFLICT, "user_memory_limit", error.to_string())
        }
        Error::Forbidden => ApiError::custom(StatusCode::FORBIDDEN, "forbidden", error.to_string()),
        Error::NotFound => ApiError::not_found(error.to_string()),
        _ => ApiError::custom(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            error.to_string(),
        ),
    }
}

pub async fn memory_graph(
    State(state): State<BotState>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    Ok(ok(json!(
        state.memories().graph().await.map_err(memory_error)?
    )))
}

pub async fn edit_memory(
    State(state): State<BotState>,
    request: Result<Json<pontia_bot::memory::MemoryEdit>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(edit) = request.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    Ok(ok(json!(
        state
            .memories()
            .edit_from_dashboard(edit)
            .await
            .map_err(memory_error)?
    )))
}

pub async fn list_memories(
    State(state): State<BotState>,
    Query(query): Query<ListMemories>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let page = state
        .memories()
        .list(query)
        .await
        .map_err(|error| match error {
            Error::InvalidInput(message) => ApiError::invalid_request(message),
            _ => ApiError::custom(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                error.to_string(),
            ),
        })?;
    Ok(ok(json!(page)))
}

pub async fn get_user_file(
    State(state): State<BotState>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let user = state.user_service().read().await.map_err(|error| {
        ApiError::custom(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            error.to_string(),
        )
    })?;
    Ok(ok(json!({ "user": user })))
}

pub async fn replace_user_file(
    State(state): State<BotState>,
    request: Result<Json<ReplaceUser>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(request) = request.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    let user = state
        .bots()
        .replace_user_file(state.user_service(), request)
        .await
        .map_err(|error| match error {
            user::Error::Rejected {
                reason: reason @ user::Rejection::Changed,
                ..
            } => ApiError::custom(StatusCode::CONFLICT, "state_conflict", reason.to_string()),
            user::Error::Rejected { reason, .. } => ApiError::invalid_request(reason.to_string()),
            _ => ApiError::custom(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                error.to_string(),
            ),
        })?;
    Ok(ok(json!({ "user": user })))
}
