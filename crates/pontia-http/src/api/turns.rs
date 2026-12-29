use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use pontia_application::AppState;

use super::{
    idempotency::idempotent,
    response::{ApiError, ApiResponse, ok},
    session_guard::ensure_session_exists,
};

pub(super) fn interrupt_mode(body: &[u8]) -> Result<pontia_agent_control::InterruptMode, ApiError> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        #[serde(default)]
        mode: pontia_agent_control::InterruptMode,
    }
    // Existing control clients also encode an absent body as JSON null.
    if body.is_empty() || body.trim_ascii() == b"null" {
        return Ok(Default::default());
    }
    if !body.trim_ascii_start().starts_with(b"{") {
        return Err(ApiError::invalid_request("Expected a JSON object"));
    }
    serde_json::from_slice::<Request>(body)
        .map(|r| r.mode)
        .map_err(|_| ApiError::invalid_request("Expected optional interrupt mode force or safe"))
}

pub async fn interrupt_turn(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((session_id, turn_id)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Result<Response, ApiError> {
    let service = state
        .control()
        .turn_commands()
        .with_origin(pontia_agent_control::CommandOrigin::ExternalApi);
    let mode = interrupt_mode(&body)?;
    let mut operation = format!("interrupt_turn:{session_id}:{turn_id}");
    if mode == pontia_agent_control::InterruptMode::Safe {
        operation.push_str(":safe");
    }
    let outcome = idempotent(&state, &headers, operation, || async move {
        Ok(service
            .interrupt_turn_with_mode(&session_id, &turn_id, mode)
            .await?
            .data)
    })
    .await?;
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}

pub async fn list_turns(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.control().queries();
    ensure_session_exists(&service, &session_id).await?;
    let turns = service.list_turns(&session_id).await?;
    Ok(ok(json!({ "turns": turns })))
}

pub async fn get_turn(
    State(state): State<AppState>,
    Path((session_id, turn_id)): Path<(String, String)>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.control().queries();
    ensure_session_exists(&service, &session_id).await?;
    let turn = service
        .get_turn(&session_id, &turn_id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("turn {turn_id} not found")))?;
    Ok(ok(json!({ "turn": turn })))
}

pub async fn list_session_events(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.control().queries();
    ensure_session_exists(&service, &session_id).await?;
    let events = service.list_session_events(&session_id).await?;
    Ok(ok(json!({ "events": events })))
}

pub async fn list_turn_events(
    State(state): State<AppState>,
    Path((session_id, turn_id)): Path<(String, String)>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.control().queries();
    ensure_session_exists(&service, &session_id).await?;
    service
        .get_turn(&session_id, &turn_id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("turn {turn_id} not found")))?;
    let events = service.list_turn_events(&session_id, &turn_id).await?;
    Ok(ok(json!({ "events": events })))
}
