use super::response::{ApiError, ok};
use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use pontia_agent_control::mcp::SaveMcpServer;
use pontia_application::AppState;
use serde::Deserialize;
use serde_json::json;

pub(crate) fn router(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/api/v1/mcp-servers", get(list).post(create))
        .route(
            "/api/v1/mcp-servers/{id}",
            get(detail).put(update).patch(set_enabled).delete(delete),
        )
        .route(
            "/api/v1/mcp-servers/{id}/oauth/device/start",
            post(device_start),
        )
        .route(
            "/api/v1/mcp-servers/{id}/oauth/device/poll",
            post(device_poll),
        )
        .route("/api/v1/mcp-servers/{id}/oauth/start", post(oauth_start))
        .route(
            "/api/v1/mcp-servers/{id}/oauth/callback",
            post(oauth_callback),
        )
        .route("/api/v1/mcp-servers/{id}/oauth/logout", post(oauth_logout))
        .route_layer(middleware::from_fn_with_state(state, super::authenticate))
        .route_layer(middleware::map_response(super::no_store))
}

type Body<T> = Result<Json<T>, JsonRejection>;

fn parse<T>(body: Body<T>) -> Result<T, ApiError> {
    body.map(|Json(input)| input)
        .map_err(|_| ApiError::invalid_request("Invalid MCP request"))
}

async fn list(State(app): State<AppState>) -> Result<Response, ApiError> {
    let servers = app.control().mcp_servers().list().await?;
    Ok(ok(json!({"mcp_servers":servers})).into_response())
}

async fn detail(State(app): State<AppState>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let server = app.control().mcp_servers().get(&id).await?;
    Ok(ok(json!({"mcp_server":server})).into_response())
}

async fn create(
    State(app): State<AppState>,
    body: Body<SaveMcpServer>,
) -> Result<Response, ApiError> {
    let server = app.control().mcp_servers().save(None, parse(body)?).await?;
    Ok((StatusCode::CREATED, ok(json!({"mcp_server":server}))).into_response())
}

async fn update(
    State(app): State<AppState>,
    Path(id): Path<String>,
    body: Body<SaveMcpServer>,
) -> Result<Response, ApiError> {
    let server = app
        .control()
        .mcp_servers()
        .save(Some(&id), parse(body)?)
        .await?;
    Ok(ok(json!({"mcp_server":server})).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Toggle {
    enabled: bool,
}

async fn set_enabled(
    State(app): State<AppState>,
    Path(id): Path<String>,
    body: Body<Toggle>,
) -> Result<Response, ApiError> {
    let server = app
        .control()
        .mcp_servers()
        .set_enabled(&id, parse(body)?.enabled)
        .await?;
    Ok(ok(json!({"mcp_server":server})).into_response())
}

async fn delete(State(app): State<AppState>, Path(id): Path<String>) -> Result<Response, ApiError> {
    app.control().mcp_servers().delete(&id).await?;
    Ok(ok(json!({"id":id})).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    redirect_uri: String,
}

async fn oauth_start(
    State(app): State<AppState>,
    Path(id): Path<String>,
    body: Body<Start>,
) -> Result<Response, ApiError> {
    let url = app
        .control()
        .mcp_servers()
        .oauth_start(&id, parse(body)?.redirect_uri)
        .await?;
    Ok(ok(json!({"authorization_url":url})).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Callback {
    state: String,
    code: String,
}

async fn oauth_callback(
    State(app): State<AppState>,
    Path(id): Path<String>,
    body: Body<Callback>,
) -> Result<Response, ApiError> {
    let input = parse(body)?;
    let server = app
        .control()
        .mcp_servers()
        .oauth_callback(&id, &input.state, &input.code)
        .await?;
    Ok(ok(json!({"mcp_server":server})).into_response())
}

async fn oauth_logout(
    State(app): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let server = app.control().mcp_servers().oauth_logout(&id).await?;
    Ok(ok(json!({"mcp_server":server})).into_response())
}

async fn device_start(
    State(app): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let login = app.control().mcp_servers().oauth_device_start(&id).await?;
    Ok(ok(json!(login)).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DevicePoll {
    state: String,
}

async fn device_poll(
    State(app): State<AppState>,
    Path(id): Path<String>,
    body: Body<DevicePoll>,
) -> Result<Response, ApiError> {
    let interval = app
        .control()
        .mcp_servers()
        .oauth_device_poll(&id, &parse(body)?.state)
        .await?;
    Ok(ok(json!({"interval":interval})).into_response())
}
