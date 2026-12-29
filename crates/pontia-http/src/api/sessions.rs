use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use pontia_agent_control::{
    CreateSessionRequest, SessionCreationStatus, SessionOwnership, SessionView,
    UpdateSessionRequest,
};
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
    if !matches!(
        request.mode,
        pontia_core::SessionMode::Default | pontia_core::SessionMode::Yolo
    ) {
        return Err(ApiError::invalid_request(
            "Session mode must be 'default' or 'yolo'",
        ));
    }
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

#[derive(Debug, Clone, Serialize)]
pub struct DashboardSessionView {
    #[serde(flatten)]
    session: SessionView,
    ownership: Option<OwnershipView>,
}

#[derive(Debug, Clone, Serialize)]
struct OwnershipView {
    #[serde(skip_serializing_if = "Option::is_none")]
    bot_id: Option<String>,
    application_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    schedule_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scheduled_for: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    device_timezone: Option<String>,
}

async fn dashboard_session(
    pool: &sqlx::SqlitePool,
    session: SessionView,
    owner: Option<SessionOwnership>,
) -> pontia_core::Result<DashboardSessionView> {
    let ownership = if let Some(owner) = owner {
        let run = if owner.application_id == pontia_schedule::APPLICATION_ID {
            match pontia_schedule::RunReference::decode(&owner.reference) {
                Ok(run) => Some(run),
                Err(err) => {
                    tracing::warn!(session_id = %session.session_id, %err, "Invalid schedule run reference");
                    None
                }
            }
        } else {
            None
        };
        Some(OwnershipView {
            bot_id: pontia_bot::conversation::session_bot_id(pool, &session.session_id, &owner)
                .await?,
            application_id: owner.application_id,
            schedule_id: run.as_ref().map(|r| r.schedule_id().to_owned()),
            device_timezone: run
                .as_ref()
                .map(|r| pontia_schedule::cron::device_timezone(r.scheduled_for())),
            scheduled_for: run.map(|r| format!("{:.3}", r.scheduled_for())),
        })
    } else {
        None
    };
    Ok(DashboardSessionView { session, ownership })
}

pub async fn session_overview(
    State(state): State<AppState>,
    Query(query): Query<SessionOverviewQuery>,
) -> Result<Json<SessionOverviewView<DashboardSessionView>>, ApiError> {
    let pool = state.db();
    let overview = state
        .queries()
        .session_overview(
            SessionOverviewRequest {
                sections: query.sections,
                workspace_id: query.workspace_id,
                limit: query.limit,
                cursor: query.cursor,
            },
            |session, owner| dashboard_session(&pool, session, owner),
        )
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
    let ownership = service.session_ownership(&session_id).await?;
    Ok(ok(
        json!({ "session": dashboard_session(&state.db(), session, ownership).await? }),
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
    body: axum::body::Bytes,
) -> Result<Response, ApiError> {
    let service = state
        .control()
        .turn_commands()
        .with_origin(pontia_agent_control::CommandOrigin::ExternalApi);
    let mode = super::turns::interrupt_mode(&body)?;
    let mut operation = format!("interrupt_current:{session_id}");
    if mode == pontia_agent_control::InterruptMode::Safe {
        operation.push_str(":safe");
    }
    let outcome = idempotent(&state, &headers, operation, || async move {
        Ok(service
            .interrupt_current_turn_with_mode(&session_id, mode)
            .await?
            .data)
    })
    .await?;
    Ok((StatusCode::OK, ok(outcome.data)).into_response())
}

pub async fn exit_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
) -> Result<Response, ApiError> {
    let control = state.control();
    let operation = format!("exit_session:{session_id}");
    let outcome = idempotent(&state, &headers, operation, || async move {
        let session = control
            .session_commands()
            .with_origin(pontia_agent_control::CommandOrigin::ExternalApi)
            .terminate_session(&session_id)
            .await?;
        Ok(json!({"session": session}))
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
