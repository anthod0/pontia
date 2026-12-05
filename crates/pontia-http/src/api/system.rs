use super::ApiError;
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use pontia_application::AppState;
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

#[derive(serde::Deserialize, serde::Serialize)]
pub struct Settings {
    cowork: Cowork,
}

#[derive(serde::Deserialize, serde::Serialize)]
struct Cowork {
    enabled: bool,
}

pub async fn system_settings(State(state): State<AppState>) -> Json<Settings> {
    let enabled = *state.settings().cowork_enabled().borrow();
    Json(Settings {
        cowork: Cowork { enabled },
    })
}

pub async fn patch_system_settings(
    State(state): State<AppState>,
    body: Result<Json<Settings>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<Settings>, ApiError> {
    let Json(settings) = body.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    state
        .settings()
        .set_cowork_enabled(settings.cowork.enabled)
        .await
        .map_err(internal)?;
    Ok(Json(settings))
}
