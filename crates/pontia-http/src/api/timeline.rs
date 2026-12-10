use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde_json::{Value, json};
use std::collections::HashMap;

use pontia_agent_control::{TurnTimelineDirection, TurnTimelineService, TurnTimelineServiceError};
use pontia_application::AppState;

use super::response::{ApiError, ApiResponse, ok};

pub async fn get_turn_timeline(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let direction = match query.get("direction").map(String::as_str) {
        Some("forward") => TurnTimelineDirection::Forward,
        Some("backward") => TurnTimelineDirection::Backward,
        _ => {
            return Err(invalid_timeline_query(
                "direction must be forward or backward",
            ));
        }
    };
    let limit = query
        .get("limit")
        .map(|value| value.parse::<usize>())
        .transpose()
        .map_err(|_| invalid_timeline_query("limit must be an integer from 1 through 100"))?
        .unwrap_or(100);
    if !(1..=100).contains(&limit) {
        return Err(invalid_timeline_query(
            "limit must be an integer from 1 through 100",
        ));
    }
    let history_source = query
        .get("history_source")
        .map(|source| match source.as_str() {
            "native" => {
                Ok(pontia_agent_control::client_contract::native_history::HistorySource::Native)
            }
            "file" => {
                Ok(pontia_agent_control::client_contract::native_history::HistorySource::File)
            }
            _ => Err(invalid_timeline_query(
                "history_source must be native or file",
            )),
        })
        .transpose()?;
    let page = TurnTimelineService::new(state.control().event_ingest_service())
        .with_history_source(history_source)
        .page(session_id, direction, query.get("turn_id").cloned(), limit)
        .await
        .map_err(turn_timeline_service_error)?;
    Ok(ok(
        serde_json::to_value(page).map_err(pontia_core::Error::from)?
    ))
}

pub async fn get_turn_tree_history(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let limit = query
        .get("limit")
        .map(|value| value.parse::<usize>())
        .transpose()
        .map_err(|_| invalid_timeline_query("limit must be an integer from 1 through 100"))?
        .unwrap_or(100);
    if !(1..=100).contains(&limit) {
        return Err(invalid_timeline_query(
            "limit must be an integer from 1 through 100",
        ));
    }
    let page = TurnTimelineService::new(state.control().event_ingest_service())
        .tree_history(session_id, query.get("from_turn_id").cloned(), limit)
        .await
        .map_err(turn_timeline_service_error)?;
    Ok(ok(json!(page)))
}

pub async fn get_turn_tree_updates(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let page = TurnTimelineService::new(state.control().event_ingest_service())
        .tree_updates(session_id, query.get("from_turn_id").cloned())
        .await
        .map_err(turn_timeline_service_error)?;
    Ok(ok(json!(page)))
}

fn invalid_timeline_query(message: impl Into<String>) -> ApiError {
    ApiError::custom(StatusCode::BAD_REQUEST, "invalid_timeline_query", message)
}

pub(super) fn turn_timeline_service_error(error: TurnTimelineServiceError) -> ApiError {
    match error {
        TurnTimelineServiceError::InvalidQuery(message) => invalid_timeline_query(message),
        TurnTimelineServiceError::SessionNotFound => ApiError::custom(
            StatusCode::NOT_FOUND,
            "session_not_found",
            "session not found",
        ),
        TurnTimelineServiceError::ItemNotFound => ApiError::custom(
            StatusCode::NOT_FOUND,
            "item_not_found",
            "Session message item not found",
        ),
        TurnTimelineServiceError::TurnNotFound => ApiError::custom(
            StatusCode::NOT_FOUND,
            "turn_not_found",
            "timeline anchor Turn not found in Session",
        ),
        TurnTimelineServiceError::CapabilityUnavailable => ApiError::custom(
            StatusCode::UNPROCESSABLE_ENTITY,
            "timeline_capability_unavailable",
            "Turn timeline capability is unavailable",
        ),
        TurnTimelineServiceError::TurnUnavailable { turn_id } => ApiError::custom(
            StatusCode::CONFLICT,
            "turn_timeline_unavailable",
            format!("Turn {turn_id} has no available timeline range"),
        ),
        TurnTimelineServiceError::NativeAssociationUnavailable { turn_id } => ApiError::custom(
            StatusCode::CONFLICT,
            "timeline_native_association_unavailable",
            format!(
                "Turn {turn_id} has no stored native Turn association; its history cannot be recovered."
            ),
        ),
        TurnTimelineServiceError::TimelineInvalid { turn_id } => ApiError::custom(
            StatusCode::CONFLICT,
            "turn_timeline_invalid",
            format!("Turn {turn_id} has an invalid timeline range"),
        ),
        TurnTimelineServiceError::TopologyUnknown { turn_id } => ApiError::custom(
            StatusCode::CONFLICT,
            "turn_topology_unknown",
            format!("Turn {turn_id} has unresolved topology"),
        ),
        TurnTimelineServiceError::TopologyInvalid { turn_id } => ApiError::custom(
            StatusCode::CONFLICT,
            "turn_topology_invalid",
            format!("Turn {turn_id} has invalid topology"),
        ),
        TurnTimelineServiceError::SourceUnavailable => ApiError::custom(
            StatusCode::SERVICE_UNAVAILABLE,
            "timeline_source_unavailable",
            "timeline source is unavailable",
        ),
        TurnTimelineServiceError::Pending(reason) => {
            ApiError::custom(StatusCode::SERVICE_UNAVAILABLE, "timeline_pending", reason)
        }
        TurnTimelineServiceError::SourceIdentityMismatch => ApiError::custom(
            StatusCode::CONFLICT,
            "timeline_source_identity_mismatch",
            "Native history belongs to a different session.",
        ),
        TurnTimelineServiceError::Inner(error) => ApiError::from(error),
    }
}

pub async fn read_session_messages(
    State(state): State<AppState>,
    request: Result<
        Json<pontia_agent_control::SessionMessagesRead>,
        axum::extract::rejection::JsonRejection,
    >,
) -> Result<Json<ApiResponse<Value>>, ApiError> {
    let Json(query) = request.map_err(|error| invalid_timeline_query(error.body_text()))?;
    let page = TurnTimelineService::new(state.control().event_ingest_service())
        .read_messages(query)
        .await
        .map_err(turn_timeline_service_error)?;
    Ok(ok(json!(page)))
}
