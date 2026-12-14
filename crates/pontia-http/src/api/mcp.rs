use super::response::{ApiError, ok};
use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    middleware,
    response::{IntoResponse, Response},
    routing::get,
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
