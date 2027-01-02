use std::{
    future::{Future, IntoFuture},
    net::SocketAddr,
    time::Duration,
};

use axum::{
    Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{get, post, put},
};
use tokio::sync::oneshot;
use tracing::warn;

use pontia_core::error::Result;

use pontia_application::AppState;

mod bot;
pub use bot::{BotState, bot_local_router, bot_router};
pub use state::HttpState;
mod local;
pub use local::local_router;

mod schedule;
pub use api::triggers::{trigger_dashboard_router, trigger_local_router};
pub use schedule::dashboard_router as schedule_dashboard_router;
mod workflow;
pub use workflow::{workflow_dashboard_router, workflow_local_router};

pub mod api;
pub mod dashboard;
pub mod e2e;
pub mod health;
pub mod state;

pub(crate) const EXTERNAL_API_REQUEST_BODY_LIMIT: usize = 2 * 1024 * 1024;

pub fn local_admin_router(state: AppState, routes: Router) -> Router {
    local_router(routes.route_layer(middleware::from_fn_with_state(
        state,
        api::authentication::authenticate_admin,
    )))
}

pub async fn serve_with_shutdown_timeout<F>(
    listener: tokio::net::TcpListener,
    router: Router,
    shutdown: F,
    shutdown_timeout: Duration,
) -> Result<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    let (shutdown_started_tx, shutdown_started_rx) = oneshot::channel::<()>();
    let server = axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown.await;
        let _ = shutdown_started_tx.send(());
    })
    .into_future();
    tokio::pin!(server);

    tokio::select! {
        result = &mut server => {
            result?;
        }
        _ = shutdown_started_rx => {
            match tokio::time::timeout(shutdown_timeout, &mut server).await {
                Ok(result) => {
                    result?;
                }
                Err(_) => {
                    warn!(timeout_ms = shutdown_timeout.as_millis(), "graceful shutdown timed out; forcing server stop");
                }
            }
        }
    }

    Ok(())
}

#[derive(Clone)]
pub struct HttpEntrypoints {
    external_api: Router,
    local_http: Router,
}

impl HttpEntrypoints {
    pub fn new(
        state: HttpState,
        external_api: Router,
        local_api: Router,
        schedules: pontia_schedule::ScheduleService,
        bots: pontia_bot::conversation::ConversationService,
    ) -> Self {
        let external_api = external_api
            .merge(
                api::mcp::router(state.app().clone())
                    .with_state(state.app().clone())
                    .layer(axum::Extension(bots.clone())),
            )
            .layer(DefaultBodyLimit::max(EXTERNAL_API_REQUEST_BODY_LIMIT));
        let local_api = local_api
            .merge(
                api::mcp::local_router(state.app().clone())
                    .with_state(state.app().clone())
                    .layer(axum::Extension(bots.clone())),
            )
            .merge(
                Router::new()
                    .route(
                        "/profiles",
                        post(api::profile_command).with_state(bots.clone()),
                    )
                    .route(
                        "/mcp/catalog",
                        get(api::mcp::catalog).with_state(state.app().clone()),
                    )
                    .route_layer(middleware::from_fn_with_state(
                        state.app().clone(),
                        api::authentication::authenticate_local,
                    ))
                    .route(
                        "/shutdown",
                        post(api::shutdown_agents).route_layer(middleware::from_fn_with_state(
                            state.app().clone(),
                            api::authentication::authenticate_admin,
                        )),
                    )
                    .with_state(state.clone()),
            )
            .merge(schedule::schedule_local_router(
                state.app().clone(),
                schedules,
                bots,
            ));
        let local_http = Router::new()
            .route("/dashboard", get(dashboard::dashboard))
            .route("/dashboard/", get(dashboard::dashboard))
            .route("/dashboard/assets/{*path}", get(dashboard::dashboard_asset))
            .route("/dashboard/{*path}", get(dashboard::dashboard_path))
            .route_layer(middleware::map_response(dashboard::security_headers))
            .route("/healthz", get(health::healthz))
            .with_state(state)
            .merge(external_api.clone())
            .merge(local_router(local_api));

        Self {
            external_api,
            local_http,
        }
    }

    pub fn local_http(&self) -> Router {
        self.local_http.clone()
    }

    pub fn e2e_tunnel(&self, sessions: pontia_e2e::DeviceSessions) -> e2e::E2eIngress {
        e2e::E2eIngress::new(sessions, self.external_api.clone())
    }
}

fn client_auth_router() -> Router<AppState> {
    const CLIENT: &str = "/api/v1/agent-clients/{client_type}/{client_key}/auth";
    const SESSION: &str =
        "/api/v1/agent-clients/{client_type}/{client_key}/auth/sessions/{session_id}";
    Router::new()
        .route(
            "/api/v1/agent-clients/auth-probe",
            get(api::probe_client_auth),
        )
        .route(CLIENT, get(api::get_client_auth))
        .route(
            &format!("{CLIENT}/sessions"),
            post(api::start_client_auth_session),
        )
        .route(&format!("{CLIENT}/logout"), post(api::logout_client_auth))
        .route(SESSION, get(api::get_client_auth_session))
        .route(
            &format!("{SESSION}/stream"),
            get(api::stream_client_auth_session),
        )
        .route(
            &format!("{SESSION}/input"),
            post(api::submit_client_auth_input),
        )
        .route(
            &format!("{SESSION}/cancel"),
            post(api::cancel_client_auth_session),
        )
        .route_layer(middleware::map_response(api::no_store))
}

pub fn core_router(state: AppState) -> Router {
    Router::new()
        .route(
            "/api/v1/sessions/messages/read",
            post(api::read_session_messages),
        )
        .route(
            "/api/v1/secrets",
            get(api::secrets::list).layer(middleware::map_response(api::no_store)),
        )
        .route(
            "/api/v1/secrets/{name}",
            put(api::secrets::save)
                .delete(api::secrets::delete)
                .layer(middleware::map_response(api::no_store)),
        )
        .route(
            "/api/v1/secrets/{name}/value",
            get(api::secrets::value).layer(middleware::map_response(api::no_store)),
        )
        .route("/api/v1/uploads", post(api::create_upload))
        .route("/api/v1/uploads/{upload_id}/image", get(api::upload_image))
        .route(
            "/api/v1/uploads/{upload_id}",
            get(api::get_upload).patch(api::append_upload),
        )
        .route(
            "/api/v1/uploads/{upload_id}/complete",
            post(api::complete_upload),
        )
        .route(
            "/api/v1/agent-client-operations/latest",
            get(api::latest_agent_client_operation),
        )
        .route(
            "/api/v1/agent-client-operations/{operation_id}",
            get(api::get_agent_client_operation),
        )
        .route(
            "/api/v1/agent-client-operations/{operation_id}/stream",
            get(api::stream_agent_client_operation),
        )
        .route(
            "/api/v1/agent-client-operations/{operation_id}/cancel",
            post(api::cancel_agent_client_operation),
        )
        .route(
            "/api/v1/agent-clients/{client_type}/{client_key}/setup",
            post(api::setup_agent_client),
        )
        .route(
            "/api/v1/agent-clients/{client_type}/{client_key}/install",
            post(api::install_agent_client),
        )
        .route(
            "/api/v1/agent-clients/{client_type}/{client_key}/quota",
            get(api::get_agent_client_quota).layer(middleware::map_response(api::no_store)),
        )
        .route(
            "/api/v1/agent-clients/check-updates",
            post(api::check_updates),
        )
        .route(
            "/api/v1/agent-clients/{client_type}/{client_key}/refresh",
            post(api::refresh_agent_client),
        )
        .route(
            "/api/v1/agent-clients/{client_type}/{client_key}/upgrade",
            post(api::upgrade_agent_client),
        )
        .route(
            "/api/v1/agent-clients/{client_type}/{client_key}/default-model",
            axum::routing::put(api::set_agent_client_default_model),
        )
        .route("/api/v1/agent-clients", get(api::list_agent_clients))
        .route(
            "/api/v1/agent-clients/{client_type}/{client_key}/models",
            get(api::list_agent_client_models),
        )
        .route(
            "/api/v1/agent-clients/{client_type}/{client_key}",
            get(api::get_agent_client)
                .patch(api::patch_agent_client)
                .delete(api::delete_agent_client),
        )
        .route("/api/v1/system/update", post(api::start_update))
        .route("/api/v1/system/update/{operation_id}", get(api::get_update))
        .route(
            "/api/v1/system/settings",
            get(api::system_settings).patch(api::patch_system_settings),
        )
        .route(
            "/api/v1/memories/semantic/status",
            get(api::semantic_status),
        )
        .route(
            "/api/v1/memories/semantic/backfill",
            post(api::semantic_backfill),
        )
        .route("/api/v1/memories/semantic/purge", post(api::semantic_purge))
        .route("/api/v1/system/version", get(api::system_version))
        .route("/api/v1/auth/validate", get(api::validate_auth))
        .route("/api/v1/sessions", post(api::create_session))
        .route(
            "/api/v1/agent-profiles",
            get(api::list_agent_profiles).post(api::create_agent_profile),
        )
        .route(
            "/api/v1/agent-profiles/{profile_id}",
            get(api::get_agent_profile)
                .put(api::update_agent_profile)
                .delete(api::delete_agent_profile),
        )
        .route(
            "/api/v1/workspaces",
            get(api::list_workspaces).post(api::register_workspace),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git-status",
            get(api::get_workspace_git_status),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git/stage",
            post(api::git_write::stage),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git/unstage",
            post(api::git_write::unstage),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git/discard",
            post(api::git_write::discard),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git/commit",
            post(api::git_write::commit),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git/pull",
            post(api::git_write::pull),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git/push",
            post(api::git_write::push),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git/changes",
            get(api::get_workspace_git_changes),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git/diff",
            get(api::get_workspace_git_diff),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git/branches",
            get(api::get_workspace_git_branches),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git/commits",
            get(api::get_workspace_git_commits),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git/commits/{sha}",
            get(api::get_workspace_git_commit),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git/commits/{sha}/diff",
            get(api::get_workspace_git_commit_diff),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/file-picker",
            get(api::pick_workspace_files),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}/git-status/refresh",
            post(api::refresh_workspace_git_status),
        )
        .route(
            "/api/v1/workspaces/{workspace_id}",
            get(api::get_workspace)
                .patch(api::rename_workspace)
                .delete(api::delete_workspace),
        )
        .route("/api/v1/workspace-roots", get(api::list_workspace_roots))
        .route(
            "/api/v1/workspace-roots/{root_id}/entries",
            get(api::list_workspace_root_entries),
        )
        .route(
            "/api/v1/session-creation-options",
            get(api::session_creation_options),
        )
        .route("/api/v1/sessions/overview", get(api::session_overview))
        .route(
            "/api/v1/sessions/{session_id}",
            get(api::get_session).patch(api::update_session),
        )
        .route(
            "/api/v1/sessions/{session_id}/exit",
            post(api::exit_session),
        )
        .route(
            "/api/v1/sessions/{session_id}/fork",
            post(api::fork_session),
        )
        .route("/api/v1/sessions/{session_id}/pin", post(api::pin_session))
        .route(
            "/api/v1/sessions/{session_id}/unpin",
            post(api::unpin_session),
        )
        .route(
            "/api/v1/sessions/{session_id}/archive",
            post(api::archive_session),
        )
        .route(
            "/api/v1/sessions/{session_id}/unarchive",
            post(api::unarchive_session),
        )
        .route(
            "/api/v1/sessions/{session_id}/compact",
            post(api::compact_session),
        )
        .route(
            "/api/v1/sessions/{session_id}/reasoning-effort",
            axum::routing::patch(api::set_session_reasoning_effort),
        )
        .route(
            "/api/v1/sessions/{session_id}/interrupt",
            post(api::interrupt_session),
        )
        .route(
            "/api/v1/sessions/{session_id}/restart",
            post(api::restart_session),
        )
        .route(
            "/api/v1/sessions/{session_id}/resume",
            post(api::resume_session),
        )
        // Read-only turn history. Direct turn dispatch via POST is intentionally not exposed:
        // Web input is submitted through the inbox API, and reported Agent facts own turn lifecycle.
        .route(
            "/api/v1/sessions/{session_id}/interactions",
            get(api::list_interactions),
        )
        .route(
            "/api/v1/sessions/{session_id}/interactions/{interaction_id}",
            get(api::get_interaction),
        )
        .route(
            "/api/v1/sessions/{session_id}/interactions/{interaction_id}/response",
            put(api::respond_interaction),
        )
        .route(
            "/api/v1/sessions/{session_id}/files/markdown-image",
            get(api::markdown_image),
        )
        .route(
            "/api/v1/sessions/{session_id}/files/inspect",
            get(api::inspect_path),
        )
        .route(
            "/api/v1/sessions/{session_id}/files/content",
            get(api::path_file_content).put(api::write_file_content),
        )
        .route("/api/v1/sessions/{session_id}/turns", get(api::list_turns))
        .route(
            "/api/v1/sessions/{session_id}/turns/timeline",
            get(api::get_turn_timeline),
        )
        .route(
            "/api/v1/sessions/{session_id}/live-output/stream",
            get(api::stream_live_output),
        )
        .route(
            "/api/v1/sessions/{session_id}/turns/tree/history",
            get(api::get_turn_tree_history),
        )
        .route(
            "/api/v1/sessions/{session_id}/turns/tree/updates",
            get(api::get_turn_tree_updates),
        )
        .route(
            "/api/v1/sessions/{session_id}/messages",
            post(api::send_message),
        )
        .route("/api/v1/sessions/{session_id}/queue", get(api::list_queue))
        .route(
            "/api/v1/sessions/{session_id}/branch-replay",
            post(api::submit_branch_replay),
        )
        .route(
            "/api/v1/sessions/{session_id}/queue/{message_id}",
            axum::routing::delete(api::cancel_queued_message),
        )
        .route(
            "/api/v1/sessions/{session_id}/turns/{turn_id}",
            get(api::get_turn),
        )
        .route(
            "/api/v1/sessions/{session_id}/turns/{turn_id}/interrupt",
            post(api::interrupt_turn),
        )
        .route(
            "/api/v1/sessions/{session_id}/events/stream",
            get(api::stream_session_events),
        )
        .route(
            "/api/v1/sessions/{session_id}/events",
            get(api::list_session_events),
        )
        .route(
            "/api/v1/sessions/{session_id}/turns/{turn_id}/events/stream",
            get(api::stream_turn_events),
        )
        .route(
            "/api/v1/sessions/{session_id}/turns/{turn_id}/events",
            get(api::list_turn_events),
        )
        .merge(client_auth_router())
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            api::authenticate,
        ))
        .with_state(state)
}

pub fn dashboard_events_router(
    state: AppState,
    workflows: pontia_workflow::WorkflowState,
) -> Router {
    Router::new()
        .route(
            "/api/v1/dashboard/events/stream",
            get(api::stream_dashboard_events),
        )
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            api::authenticate,
        ))
        .with_state((state, workflows))
}
