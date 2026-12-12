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

async fn run<T: Send + 'static>(
    app: AppState,
    operation: impl FnOnce(&std::path::Path) -> pontia_core::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    let dir = app.pontia_home().join("secrets");
    tokio::task::spawn_blocking(move || operation(&dir))
        .await
        .map_err(|err| pontia_core::Error::Io(std::io::Error::other(err)))?
        .map_err(Into::into)
}

pub async fn list(State(app): State<AppState>) -> Result<Response, ApiError> {
    Ok(ok(json!(run(app, secrets::list).await?)).into_response())
}

pub async fn value(
    State(app): State<AppState>,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    let value = run(app, move |dir| secrets::read_value(dir, &name)).await?;
    Ok(value.into_response())
}

pub async fn save(
    State(app): State<AppState>,
    Path(name): Path<String>,
    Query(options): Query<SaveOptions>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let secret = run(app, move |dir| {
        secrets::save(dir, &name, &body, options.overwrite)
    })
    .await?;
    Ok(ok(json!(secret)).into_response())
}

pub async fn delete(
    State(app): State<AppState>,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    run(app, move |dir| secrets::delete(dir, &name)).await?;
    Ok(ok(json!({})).into_response())
}
