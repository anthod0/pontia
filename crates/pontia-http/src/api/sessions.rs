use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use pontia_agent_control::{CreateSessionRequest, SessionCreationStatus, UpdateSessionRequest};
use pontia_application::{AppState, SessionOverviewRequest, SessionOverviewView};

use super::{
    idempotency::idempotent,
    response::{ApiError, ApiResponse, ok},
};

pub async fn session_creation_options(
    State(state): State<AppState>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    Ok(ok(
        json!({ "options": state.control().clients().creation_options(&state.db()).await? }),
    ))
}

pub async fn create_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CreateSessionRequest>,
) -> Result<Response, ApiError> {
    let service = state.control().session_commands();
    let outcome = idempotent(&state, &headers, "create_session", || async move {
        let created = service.create_session(request).await?;
        Ok(match created.status {
            SessionCreationStatus::Started => {
                json!({"session": created.session, "initial_turn": created.initial_turn})
            }
            SessionCreationStatus::Existing | SessionCreationStatus::AwaitingRuntime => {
                json!({"session": created.session})
            }
        })
    })
    .await?;
    let status = if outcome.duplicate {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((status, ok(outcome.data)).into_response())
}

#[derive(Debug, Deserialize)]
pub struct SessionOverviewQuery {
    sections: Option<String>,
    workspace_id: Option<String>,
    limit: Option<String>,
    cursor: Option<String>,
}

pub async fn session_overview(
    State(state): State<AppState>,
    Query(query): Query<SessionOverviewQuery>,
) -> Result<Json<SessionOverviewView>, ApiError> {
    let overview = state
        .queries()
        .session_overview(SessionOverviewRequest {
            sections: query.sections,
            workspace_id: query.workspace_id,
            limit: query.limit,
            cursor: query.cursor,
        })
        .await?;
    Ok(Json(overview))
}

pub async fn update_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Json(request): Json<UpdateSessionRequest>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.control().session_commands();
    let session = service.update_session(&session_id, request).await?;
    Ok(ok(json!({"session": session})))
}

pub async fn pin_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.control().session_commands();
    let session = service.pin_session(&session_id).await?;
    Ok(ok(json!({"session": session})))
}

pub async fn unpin_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.control().session_commands();
    let session = service.unpin_session(&session_id).await?;
    Ok(ok(json!({"session": session})))
}

pub async fn archive_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.control().session_commands();
    let session = service.archive_session(&session_id).await?;
    Ok(ok(json!({"session": session})))
}

pub async fn unarchive_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.control().session_commands();
    let session = service.unarchive_session(&session_id).await?;
    Ok(ok(json!({"session": session})))
}

pub async fn get_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let service = state.control().queries();
    let session = service
        .get_session(&session_id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("session {session_id} not found")))?;
    Ok(ok(
        json!({ "session": state.queries().dashboard_session(session).await? }),
    ))
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "outcome", content = "data", rename_all = "snake_case")]
enum CompactionReceipt {
    Accepted(Value),
    Unknown(String),
}

pub async fn compact_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let service = state.control().session_commands();
    let operation = format!("compact_session:{session_id}");
    let outcome = idempotent(&state, &headers, operation, || async move {
        // A lost receipt may follow a successful native send. Cache that uncertainty
        // as a command result so replay cannot request another native compaction.
        let receipt = match service.compact_session(&session_id).await {
            Ok(accepted) => CompactionReceipt::Accepted(serde_json::to_value(accepted)?),
            Err(pontia_core::Error::ControlUnknown(message)) => CompactionReceipt::Unknown(message),
            Err(error) => return Err(error),
        };
        Ok(serde_json::to_value(receipt)?)
    })
    .await?;
    match serde_json::from_value(outcome.data).map_err(pontia_core::Error::from)? {
        CompactionReceipt::Accepted(data) => Ok((StatusCode::ACCEPTED, ok(data)).into_response()),
        CompactionReceipt::Unknown(message) => {
            Err(pontia_core::Error::ControlUnknown(message).into())
        }
    }
}

pub async fn set_session_reasoning_effort(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Json(request): Json<pontia_agent_control::SetSessionReasoningEffortRequest>,
) -> Result<Response, ApiError> {
    state
        .control()
        .session_commands()
        .set_reasoning_effort(&session_id, request)
        .await?;
    Ok((StatusCode::ACCEPTED, ok(json!({"accepted":true}))).into_response())
}

pub async fn interrupt_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> Result<Response, ApiError> {
    let service = state.control().turn_commands();
    let operation = format!("interrupt_current:{session_id}");
    let outcome = idempotent(&state, &headers, operation, || async move {
        Ok(service.interrupt_current_turn(&session_id).await?.data)
    })
    .await?;
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}

pub async fn exit_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> Result<Response, ApiError> {
    let service = state.control().session_commands();
    let operation = format!("exit_session:{session_id}");
    let outcome = idempotent(&state, &headers, operation, || async move {
        Ok(json!({"session": service.terminate_session(&session_id).await?}))
    })
    .await?;
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}

pub async fn restart_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> Result<Response, ApiError> {
    let service = state.control().session_commands();
    let pontia_home = state.pontia_home().to_path_buf();
    let operation = format!("restart_session:{session_id}");
    let outcome = idempotent(&state, &headers, operation, || async move {
        Ok(json!({"session": service.restart_session(&session_id, &pontia_home).await?}))
    })
    .await?;
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}

pub async fn resume_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> Result<Response, ApiError> {
    let service = state.control().session_commands();
    let pontia_home = state.pontia_home().to_path_buf();
    let operation = format!("resume_session:{session_id}");
    let outcome = idempotent(&state, &headers, operation, || async move {
        Ok(json!({"session": service.resume_session(&session_id, &pontia_home).await?}))
    })
    .await?;
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}

pub async fn fork_session(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Json(request): Json<pontia_agent_control::sessions::ForkSessionRequest>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let result = state
        .control()
        .session_commands()
        .fork_session(&session_id, request)
        .await?;
    Ok(ok(
        serde_json::to_value(result).map_err(pontia_core::Error::from)?
    ))
}
