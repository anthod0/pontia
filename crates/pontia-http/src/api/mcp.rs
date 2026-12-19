mod catalog;
use super::delivery_targets::NotifyTarget;
use super::response::{ApiError, ok};
use axum::Extension;
use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
};
pub(crate) use catalog::catalog;
use pontia_agent_control::mcp::{AuthMode, DevicePollResult, OAuthCallback, SaveMcpServer};
use pontia_application::AppState;
use pontia_bot::conversation::ConversationService;
use pontia_core::delivery::DeliveryTarget;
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

fn notify(
    bots: ConversationService,
    target: Option<DeliveryTarget>,
    preset_id: Option<&'static str>,
) {
    let Some(target) = target else { return };
    let Some(id) = preset_id else {
        return;
    };
    tokio::spawn(async move {
        if let Err(error) = bots.notify_mcp_connected(target, id).await {
            tracing::warn!(%error,"MCP connection notification failed");
        }
    });
}

#[derive(Deserialize)]
struct Create {
    notify_target: Option<NotifyTarget>,
    #[serde(flatten)]
    server: SaveMcpServer,
}

async fn create(
    Extension(bots): Extension<ConversationService>,
    State(app): State<AppState>,
    body: Body<Create>,
) -> Result<Response, ApiError> {
    let input = parse(body)?;
    let server = app.control().mcp_servers().save(None, input.server).await?;
    if server.auth_mode == AuthMode::None {
        notify(
            bots,
            input.notify_target.map(NotifyTarget::target),
            catalog::preset_id(&server),
        );
    }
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
#[serde(untagged, deny_unknown_fields)]
enum Start {
    Dashboard {
        notify_target: Option<NotifyTarget>,
        redirect_uri: String,
    },
    Loopback {
        callback_mode: CallbackMode,
        notify_target: Option<NotifyTarget>,
    },
}
#[derive(Deserialize)]
enum CallbackMode {
    #[serde(rename = "loopback")]
    Loopback,
}

async fn oauth_start(
    State(app): State<AppState>,
    Path(id): Path<String>,
    body: Body<Start>,
) -> Result<Response, ApiError> {
    let (redirect, target) = match parse(body)? {
        Start::Dashboard {
            redirect_uri,
            notify_target,
        } => (Some(redirect_uri), notify_target.map(NotifyTarget::target)),
        Start::Loopback {
            callback_mode: CallbackMode::Loopback,
            notify_target,
        } => (None, notify_target.map(NotifyTarget::target)),
    };
    let url = app
        .control()
        .mcp_servers()
        .oauth_start(&id, redirect, target)
        .await?;
    Ok(ok(json!({"authorization_url":url})).into_response())
}

async fn oauth_callback(
    Extension(bots): Extension<ConversationService>,
    State(app): State<AppState>,
    Path(id): Path<String>,
    body: Body<OAuthCallback>,
) -> Result<Response, ApiError> {
    let input = parse(body)?;
    let (server, target) = app
        .control()
        .mcp_servers()
        .oauth_callback(&id, input)
        .await?;
    notify(bots, target, catalog::preset_id(&server));
    Ok(ok(json!({"mcp_server":server})).into_response())
}

async fn oauth_logout(
    State(app): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let server = app.control().mcp_servers().oauth_logout(&id).await?;
    Ok(ok(json!({"mcp_server":server})).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeviceStart {
    notify_target: Option<NotifyTarget>,
}

async fn device_start(
    State(app): State<AppState>,
    Path(id): Path<String>,
    body: Result<Option<Json<DeviceStart>>, JsonRejection>,
) -> Result<Response, ApiError> {
    let target = body
        .map_err(|_| ApiError::invalid_request("Invalid MCP request"))?
        .and_then(|Json(b)| b.notify_target)
        .map(NotifyTarget::target);
    let login = app
        .control()
        .mcp_servers()
        .oauth_device_start(&id, target)
        .await?;
    Ok(ok(json!(login)).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DevicePoll {
    state: String,
}

async fn device_poll(
    Extension(bots): Extension<ConversationService>,
    State(app): State<AppState>,
    Path(id): Path<String>,
    body: Body<DevicePoll>,
) -> Result<Response, ApiError> {
    let result = app
        .control()
        .mcp_servers()
        .oauth_device_poll(&id, &parse(body)?.state)
        .await?;
    let interval = match result {
        DevicePollResult::Pending(delay) => Some(delay),
        DevicePollResult::Connected {
            preset_id,
            notify_target,
        } => {
            notify(bots, notify_target, Some(preset_id));
            None
        }
    };
    Ok(ok(json!({"interval":interval})).into_response())
}
