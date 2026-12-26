use super::ApiError;
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use pontia_application::AppState;
use pontia_memory_index::semantic::{BackfillAction, BackfillError};
use pontia_runtime::self_update;
use serde_json::{Value, json};
use std::io;
use uuid::Uuid;

fn internal(error: impl ToString) -> ApiError {
    ApiError::custom(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal_error",
        error.to_string(),
    )
}

pub async fn system_version(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let home = state.pontia_home().to_owned();
    let latest = tokio::task::spawn_blocking(move || self_update::latest(&home))
        .await
        .map_err(internal)?
        .map_err(internal)?;
    let mut body = json!({"version": pontia_version::version(), "can_self_update": pontia_update::can_self_update()});
    if let Some(operation) = latest {
        body["update_operation"] = json!(operation);
    }
    Ok(Json(body))
}

pub async fn start_update(
    State(state): State<AppState>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    if !pontia_update::can_self_update() {
        return Err(ApiError::custom(
            StatusCode::UNPROCESSABLE_ENTITY,
            "self_update_unsupported",
            "Self-update requires a managed service built with a release verification key",
        ));
    }
    let home = state.pontia_home().to_owned();
    let operation = tokio::task::spawn_blocking(move || {
        let cli = std::env::current_exe()?.with_file_name("pontia");
        self_update::start(&home, &cli, pontia_version::version())
    })
    .await
    .map_err(internal)?
    .map_err(|error| match error.kind() {
        io::ErrorKind::WouldBlock => ApiError::custom(
            StatusCode::CONFLICT,
            "update_in_progress",
            error.to_string(),
        ),
        _ => internal(error),
    })?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "operation": operation })),
    ))
}

pub async fn get_update(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let home = state.pontia_home().to_owned();
    let operation = tokio::task::spawn_blocking(move || self_update::state(&home, id))
        .await
        .map_err(internal)?
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => ApiError::not_found("Update operation not found"),
            _ => internal(error),
        })?;
    Ok(Json(json!({ "operation": operation })))
}

#[derive(serde::Deserialize)]
pub struct SettingsPatch {
    cowork: Option<Toggle>,
    semantic_search: Option<Toggle>,
}

#[derive(serde::Deserialize)]
struct Toggle {
    enabled: bool,
}

pub async fn system_settings(State(state): State<AppState>) -> Json<Value> {
    let settings = state.settings();
    Json(json!({
        "cowork":{"enabled":*settings.cowork_enabled().borrow()},
        "semantic_search":{"enabled":*settings.semantic_enabled().borrow()}
    }))
}

pub async fn patch_system_settings(
    State(state): State<AppState>,
    body: Result<Json<SettingsPatch>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let Json(settings) = body.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    if settings.cowork.is_none() && settings.semantic_search.is_none() {
        return Err(ApiError::invalid_request("Provide a setting to update"));
    }
    state
        .settings()
        .update(
            settings.cowork.map(|v| v.enabled),
            settings.semantic_search.map(|v| v.enabled),
        )
        .await
        .map_err(internal)?;
    Ok(system_settings(State(state)).await)
}

pub async fn semantic_status(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let settings = state.settings();
    let status = settings.index().status().await.map_err(internal)?;
    let asset_bytes = settings.asset_bytes().await.map_err(internal)?;
    let assets = settings.assets().borrow().clone();
    Ok(Json(json!({
        "enabled":*settings.semantic_enabled().borrow(),
        "assets":assets,
        "asset_bytes":asset_bytes,
        "vector_bytes":status.vector_bytes,
        "worker_resident":status.worker_resident,
        "indexed":status.indexed,
        "unindexed":status.unindexed,
        "backfill":{"status":status.backfill_status,"processed":status.backfill_processed,"total":status.backfill_total},
        "last_error":assets.error.or(status.last_error)
    })))
}

#[derive(serde::Deserialize)]
pub struct Backfill {
    action: BackfillAction,
}

pub async fn semantic_backfill(
    State(state): State<AppState>,
    body: Result<Json<Backfill>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let Json(request) = body.map_err(|e| ApiError::invalid_request(e.body_text()))?;
    state
        .settings()
        .backfill(request.action)
        .await
        .map_err(|error| match error {
            BackfillError::InvalidInput(message) => ApiError::invalid_request(message),
            BackfillError::Storage(error) => internal(error),
        })?;
    semantic_status(State(state)).await
}

pub async fn semantic_purge(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    state.settings().purge_semantic().await.map_err(internal)?;
    semantic_status(State(state)).await
}
