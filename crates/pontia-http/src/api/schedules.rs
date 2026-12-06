use super::response::{ApiError, ApiResponse, ok};
use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
};
use pontia_schedule::{CreateSchedule, ScheduleService, UpdateSchedule};
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) mod dashboard;

type Reply = Result<Json<ApiResponse<Value>>, ApiError>;

pub(crate) async fn create(
    State(service): State<ScheduleService>,
    body: Result<Json<CreateSchedule>, JsonRejection>,
) -> Reply {
    let Json(request) = body.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    Ok(ok(json!(service.create(request).await?)))
}

pub(crate) async fn list(State(service): State<ScheduleService>) -> Reply {
    Ok(ok(json!(service.list().await?)))
}

pub(crate) async fn show(State(service): State<ScheduleService>, Path(id): Path<String>) -> Reply {
    Ok(ok(json!(service.show(&id).await?)))
}

pub(crate) async fn update(
    State(service): State<ScheduleService>,
    Path(id): Path<String>,
    body: Result<Json<UpdateSchedule>, JsonRejection>,
) -> Reply {
    let Json(patch) = body.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    service.update(&id, patch).await?;
    Ok(ok(json!(id)))
}

pub(crate) async fn enable(
    State(service): State<ScheduleService>,
    Path(id): Path<String>,
) -> Reply {
    service.enable(&id).await?;
    Ok(ok(json!(id)))
}

pub(crate) async fn disable(
    State(service): State<ScheduleService>,
    Path(id): Path<String>,
) -> Reply {
    service.disable(&id).await?;
    Ok(ok(json!(id)))
}

pub(crate) async fn delete(
    State(service): State<ScheduleService>,
    Path(id): Path<String>,
) -> Reply {
    service.delete(&id).await?;
    Ok(ok(json!(null)))
}

#[derive(Default, Deserialize)]
pub(crate) struct TriggerQuery {
    #[serde(default)]
    force: bool,
}

pub(crate) async fn run(
    State(service): State<ScheduleService>,
    Path(id): Path<String>,
    Query(query): Query<TriggerQuery>,
) -> Reply {
    Ok(ok(json!(service.trigger_now(&id, query.force).await?)))
}

#[derive(Deserialize)]
pub(crate) struct RunQuery {
    limit: Option<std::num::NonZeroU32>,
}

impl RunQuery {
    fn limit(&self) -> u32 {
        self.limit.map_or(20, |n| n.get())
    }
}

pub(crate) async fn runs(
    State(service): State<ScheduleService>,
    Path(id): Path<String>,
    query: Result<Query<RunQuery>, QueryRejection>,
) -> Reply {
    let Query(query) = query.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    Ok(ok(json!(service.list_runs(&id, query.limit()).await?)))
}
