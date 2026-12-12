use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use pontia_agent_control::UpsertAgentProfileRequest;
use pontia_application::AppState;

use super::{
    idempotency::idempotent,
    response::{ApiError, ApiResponse, ok},
};

pub async fn profile_command(
    axum::Extension(principal): axum::Extension<super::authentication::Principal>,
    State(bots): State<pontia_bot::conversation::ConversationService>,
    request: Result<Json<pontia_bot::conversation::profiles::ProfileRequest>, JsonRejection>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(mut request) =
        request.map_err(|error| ApiError::invalid_request(error.body_text()))?;
    if let super::authentication::Principal::Session(id) = principal {
        let (_, topic) = bots
            .require_conversation_session(&id)
            .await
            .map_err(super::bots::bot_tool_error)?;
        if topic.is_some() && !request.is_read_only() {
            return Err(super::authentication::forbidden());
        }
        request.session_id = Some(id);
    }
    Ok(ok(bots.profile_command(request).await?))
}

pub async fn list_agent_profiles(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let profiles = state.control().agent_profiles().list().await?;
    Ok(ok(json!({ "agent_profiles": profiles })))
}

pub async fn get_agent_profile(
    State(state): State<AppState>,
    Path(profile_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.control().agent_profiles();
    let profile = service
        .get(&profile_id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("agent profile {profile_id} not found")))?;
    Ok(ok(json!({ "agent_profile": profile })))
}

pub async fn create_agent_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<UpsertAgentProfileRequest>,
) -> Result<Response, ApiError> {
    let service = state.control().agent_profiles();
    let outcome = idempotent(&state, &headers, "create_agent_profile", || async move {
        Ok(json!({"agent_profile": service.create(request, None).await?}))
    })
    .await?;
    let status = if outcome.duplicate {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((status, ok(outcome.data)).into_response())
}

pub async fn delete_agent_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(profile_id): Path<String>,
) -> Result<Response, ApiError> {
    let service = state.control().agent_profiles();
    let operation = format!("delete_agent_profile:{profile_id}");
    let outcome = idempotent(&state, &headers, operation, || async move {
        service.delete(&profile_id, None).await?;
        Ok(json!({"profile_id": profile_id}))
    })
    .await?;
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}

pub async fn update_agent_profile(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(profile_id): Path<String>,
    Json(request): Json<UpsertAgentProfileRequest>,
) -> Result<Response, ApiError> {
    let service = state.control().agent_profiles();
    let operation = format!("update_agent_profile:{profile_id}");
    let outcome = idempotent(&state, &headers, operation, || async move {
        Ok(json!({"agent_profile": service.update(&profile_id, request, None).await?}))
    })
    .await?;
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}
