use super::{ApiError, response::ok};
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
};
use pontia_application::{AppState, secrets};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct SaveOptions {
    #[serde(default)]
    overwrite: bool,
}

pub async fn list(State(app): State<AppState>) -> Result<Response, ApiError> {
    Ok(ok(json!(
        secrets::list(&app.db(), &app.pontia_home().join("secrets")).await?
    ))
    .into_response())
}

pub async fn value(
    State(app): State<AppState>,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    let value = secrets::read_value(&app.db(), &app.pontia_home().join("secrets"), &name).await?;
    Ok(value.into_response())
}

pub async fn save(
    State(app): State<AppState>,
    Path(name): Path<String>,
    Query(options): Query<SaveOptions>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let secret = secrets::save(
        &app.db(),
        &app.pontia_home().join("secrets"),
        &name,
        &body,
        options.overwrite,
    )
    .await?;
    Ok(ok(json!(secret)).into_response())
}

pub async fn delete(
    State(app): State<AppState>,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    secrets::delete(&app.db(), &app.pontia_home().join("secrets"), &name).await?;
    Ok(ok(json!({})).into_response())
}
