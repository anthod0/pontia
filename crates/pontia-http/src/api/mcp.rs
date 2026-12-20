mod catalog;
use super::authentication::{Principal, forbidden};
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
use pontia_agent_control::mcp::{McpSecrets, McpServer};
use pontia_application::AppState;
use pontia_bot::conversation::ConversationService;
use pontia_core::delivery::DeliveryTarget;
use serde::Deserialize;
use serde_json::json;

pub(crate) fn router(state: AppState) -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/mcp-servers/{id}/secrets",
            axum::routing::patch(fill_secrets),
        )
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

pub(crate) fn local_router(state: AppState) -> Router<AppState> {
    Router::new()
        .route("/mcp/servers", get(list).post(local_create))
        .route(
            "/mcp/servers/{id}",
            get(detail).put(local_update).delete(local_delete),
        )
        .route_layer(middleware::from_fn(local_access))
        .route_layer(middleware::from_fn_with_state(
            state,
            super::authentication::authenticate_local,
        ))
        .route_layer(middleware::map_response(super::no_store))
}

async fn local_access(
    Extension(principal): Extension<Principal>,
    Extension(bots): Extension<ConversationService>,
    request: axum::extract::Request,
    next: middleware::Next,
) -> Result<Response, ApiError> {
    if let Principal::Session(id) = principal {
        bots.require_conversation_session(&id)
            .await
            .map_err(super::bots::bot_tool_error)?;
    }
    Ok(next.run(request).await)
}

fn local_error(error: pontia_core::Error) -> ApiError {
    match error {
        pontia_core::Error::Conflict {
            code: "mcp_not_draft",
            ..
        } => forbidden(),
        other => other.into(),
    }
}

async fn local_create(
    Extension(principal): Extension<Principal>,
    State(app): State<AppState>,
    body: Body<SaveMcpServer>,
) -> Result<Response, ApiError> {
    let service = app.control().mcp_servers();
    let server = if matches!(principal, Principal::Session(_)) {
        service.save_draft(None, parse(body)?).await?
    } else {
        service.save(None, parse(body)?).await?
    };
    Ok((StatusCode::CREATED, ok(json!({"mcp_server":server}))).into_response())
}

async fn local_update(
    Extension(principal): Extension<Principal>,
    State(app): State<AppState>,
    Path(id): Path<String>,
    body: Body<SaveMcpServer>,
) -> Result<Response, ApiError> {
    if !matches!(principal, Principal::Session(_)) {
        return update(State(app), Path(id), body).await;
    }
    let server = app
        .control()
        .mcp_servers()
        .save_draft(Some(&id), parse(body)?)
        .await
        .map_err(local_error)?;
    Ok(ok(json!({"mcp_server":server})).into_response())
}

async fn local_delete(
    Extension(principal): Extension<Principal>,
    State(app): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let service = app.control().mcp_servers();
    if matches!(principal, Principal::Session(_)) {
        service.delete_draft(&id).await.map_err(local_error)?;
    } else {
        service.delete(&id).await?;
    }
    Ok(ok(json!({"id":id})).into_response())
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

fn notify_server(bots: ConversationService, target: Option<DeliveryTarget>, server: &McpServer) {
    if !server.enabled || !server.secrets_ready() || !server.is_connected() {
        return;
    }
    let label = match &server.preset_id {
        Some(id) => format!("mcp:{id}"),
        None => format!("mcp-server:{} ({})", server.id, server.name),
    };
    notify(bots, target, label);
}

fn notify(bots: ConversationService, target: Option<DeliveryTarget>, label: String) {
    let Some(target) = target else { return };

    tokio::spawn(async move {
        if let Err(error) = bots.notify_mcp_connected(target, &label).await {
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
    notify_server(bots, input.notify_target.map(NotifyTarget::target), &server);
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
    expected_updated_at: Option<String>,
    enabled: bool,
    notify_target: Option<NotifyTarget>,
}

#[derive(Deserialize)]
struct Fill {
    expected_updated_at: Option<String>,
    enable: Option<bool>,
    notify_target: Option<NotifyTarget>,
    #[serde(flatten)]
    secrets: McpSecrets,
}

async fn fill_secrets(
    Extension(bots): Extension<ConversationService>,
    State(app): State<AppState>,
    Path(id): Path<String>,
    body: Body<Fill>,
) -> Result<Response, ApiError> {
    let input = parse(body)?;
    let server = app
        .control()
        .mcp_servers()
        .patch(
            &id,
            input.enable,
            Some(input.secrets),
            input.expected_updated_at.as_deref(),
        )
        .await?;
    notify_server(bots, input.notify_target.map(NotifyTarget::target), &server);
    Ok(ok(json!({"mcp_server":server})).into_response())
}

async fn set_enabled(
    Extension(bots): Extension<ConversationService>,
    State(app): State<AppState>,
    Path(id): Path<String>,
    body: Body<Toggle>,
) -> Result<Response, ApiError> {
    let input = parse(body)?;
    let server = app
        .control()
        .mcp_servers()
        .patch(
            &id,
            Some(input.enabled),
            None,
            input.expected_updated_at.as_deref(),
        )
        .await?;
    notify_server(bots, input.notify_target.map(NotifyTarget::target), &server);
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
        #[serde(default)]
        enable: bool,
        expected_updated_at: Option<String>,
        notify_target: Option<NotifyTarget>,
        redirect_uri: String,
    },
    Loopback {
        callback_mode: CallbackMode,
        #[serde(default)]
        enable: bool,
        expected_updated_at: Option<String>,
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
    let (redirect, enable, target, expected) = match parse(body)? {
        Start::Dashboard {
            redirect_uri,
            enable,
            notify_target,
            expected_updated_at,
        } => (
            Some(redirect_uri),
            enable,
            notify_target.map(NotifyTarget::target),
            expected_updated_at,
        ),
        Start::Loopback {
            callback_mode: CallbackMode::Loopback,
            enable,
            notify_target,
            expected_updated_at,
        } => (
            None,
            enable,
            notify_target.map(NotifyTarget::target),
            expected_updated_at,
        ),
    };
    let url = app
        .control()
        .mcp_servers()
        .oauth_start(&id, redirect, enable, target, expected.as_deref())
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
    notify_server(bots, target, &server);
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
            server,
            notify_target,
        } => {
            notify_server(bots, notify_target, &server);
            None
        }
    };
    Ok(ok(json!({"interval":interval})).into_response())
}
