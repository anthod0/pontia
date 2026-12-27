use axum::{
    Json,
    extract::{Query, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
};
use pontia_bot::memory::{Error, ListMemories, MemoryRequest};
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

pub(super) fn memory_error(error: Error) -> ApiError {
    match error {
        Error::Chat(error) => super::bots::bot_tool_error(error),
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
