use crate::api::{authenticate, schedules::*};
use axum::{
    Router, middleware,
    routing::{get, post},
};
use pontia_application::AppState;
use pontia_schedule::ScheduleService;

pub(crate) fn schedule_local_router(app: AppState, schedules: ScheduleService) -> Router {
    Router::new()
        .route("/api/v1/local/schedules", get(list).post(create))
        .route(
            "/api/v1/local/schedules/{id}",
            get(show).patch(update).delete(delete),
        )
        .route("/api/v1/local/schedules/{id}/enable", post(enable))
        .route("/api/v1/local/schedules/{id}/disable", post(disable))
        .route("/api/v1/local/schedules/{id}/run", post(run))
        .route("/api/v1/local/schedules/{id}/runs", get(runs))
        .route_layer(middleware::from_fn_with_state(app, authenticate))
        .with_state(schedules)
}
