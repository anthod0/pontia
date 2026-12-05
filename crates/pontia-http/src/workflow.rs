use crate::api;
use axum::{
    Router, middleware,
    routing::{get, patch, post},
};

pub fn workflow_dashboard_router(
    state: pontia_application::AppState,
    workflows: pontia_workflow::WorkflowState,
    bots: pontia_bot::conversation::ConversationService,
) -> Router {
    Router::new()
        .route("/api/v1/workflows", get(api::list_workflows))
        .route(
            "/api/v1/sessions/{session_id}/workflow",
            get(api::get_session_workflow),
        )
        .route(
            "/api/v1/workflows/{workflow_id}/context",
            get(api::get_workflow_context),
        )
        .route(
            "/api/v1/workflows/{workflow_id}/pause",
            post(api::pause_workflow),
        )
        .route(
            "/api/v1/workflows/{workflow_id}/resume",
            post(api::resume_workflow),
        )
        .route(
            "/api/v1/workflows/{workflow_id}/cancel",
            post(api::cancel_workflow),
        )
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            api::authenticate,
        ))
        .layer(axum::Extension(bots))
        .with_state((state, workflows))
}

pub fn workflow_local_router(
    bot: crate::BotState,
    workflows: pontia_workflow::WorkflowState,
) -> Router {
    let state = bot.app().clone();
    Router::new()
        .route(
            "/workflows",
            get(api::list_workflows).post(api::run_workflow),
        )
        .route(
            "/workflows/{workflow_id}/context",
            get(api::get_workflow_context),
        )
        .route(
            "/workflows/{workflow_id}/nodes/{node_id}/messages",
            post(api::workflows::send_workflow_message),
        )
        .route("/workflows/{workflow_id}/pause", post(api::pause_workflow))
        .route(
            "/workflows/{workflow_id}/resume",
            post(api::resume_workflow),
        )
        .route(
            "/workflows/{workflow_id}/cancel",
            post(api::cancel_workflow),
        )
        .route(
            "/workflows/{workflow_id}/definition",
            patch(api::edit_workflow_definition),
        )
        .route_layer(middleware::from_fn_with_state(
            (bot, workflows.clone()),
            api::workflows::authenticate_workflow,
        ))
        .merge(
            Router::new()
                .route("/workflows/block", post(api::block_workflow_node))
                .route_layer(middleware::from_fn_with_state(
                    state.clone(),
                    api::authenticate,
                )),
        )
        .with_state((state, workflows))
}
