use crate::api::{authenticate, schedules::*};
use axum::{
    Router, middleware,
    routing::{get, post},
};
use pontia_application::AppState;
use pontia_schedule::ScheduleService;

pub(crate) fn schedule_local_router(
    app: AppState,
    schedules: ScheduleService,
    bots: pontia_bot::conversation::ConversationService,
) -> Router {
    Router::new()
        .route("/schedules", get(list).post(create))
        .route("/schedules/{id}", get(show).patch(update).delete(delete))
        .route("/schedules/{id}/enable", post(enable))
        .route("/schedules/{id}/disable", post(disable))
        .route("/schedules/{id}/run", post(run))
        .route("/schedules/{id}/runs", get(runs))
        .route_layer(middleware::from_fn_with_state(
            (app, bots, schedules.clone()),
            authenticate_schedule,
        ))
        .with_state(schedules)
}

pub fn dashboard_router(
    app: AppState,
    schedules: ScheduleService,
    workflows: pontia_workflow::WorkflowQueryService,
    bots: pontia_bot::conversation::ConversationService,
) -> Router {
    Router::new()
        .route("/api/v1/schedules", get(dashboard::list))
        .route("/api/v1/schedules/profiles", get(dashboard::profiles))
        .route(
            "/api/v1/schedules/{id}",
            get(dashboard::show)
                .patch(dashboard::update_prompts)
                .delete(delete),
        )
        .route("/api/v1/schedules/{id}/transfer", post(dashboard::transfer))
        .route("/api/v1/schedules/{id}/runs", get(dashboard::runs))
        .route("/api/v1/schedules/{id}/run", post(dashboard::run))
        .route("/api/v1/schedules/{id}/enable", post(enable))
        .route("/api/v1/schedules/{id}/disable", post(disable))
        .route_layer(middleware::from_fn_with_state(app.clone(), authenticate))
        .layer(axum::Extension(app))
        .layer(axum::Extension(bots))
        .layer(axum::Extension(workflows))
        .with_state(schedules)
}
