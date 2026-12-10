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

#[derive(Clone)]
pub(crate) struct ScheduleOwner(pontia_schedule::DeliveryTargetKind, String, Option<String>);

impl ScheduleOwner {
    fn owns(
        &self,
        kind: pontia_schedule::DeliveryTargetKind,
        id: &str,
        topic: Option<&str>,
    ) -> bool {
        kind == self.0 && id == self.1 && self.2.as_deref().is_none_or(|own| Some(own) == topic)
    }
}

pub(crate) async fn authenticate_schedule(
    State((app, bots, schedules)): State<(
        pontia_application::AppState,
        pontia_bot::conversation::ConversationService,
        ScheduleService,
    )>,
    Path(params): Path<std::collections::HashMap<String, String>>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, ApiError> {
    if let super::authentication::Principal::Session(id) =
        super::authentication::principal(&app, request.headers()).await?
    {
        let owner = if app
            .control()
            .queries()
            .session_ownership(&id)
            .await?
            .is_none()
        {
            ScheduleOwner(pontia_schedule::DeliveryTargetKind::Session, id, None)
        } else {
            let (bot, topic) = bots
                .require_conversation_session(&id)
                .await
                .map_err(super::bots::bot_tool_error)?;
            ScheduleOwner(pontia_schedule::DeliveryTargetKind::Bot, bot, topic)
        };
        if let Some(id) = params.get("id") {
            let row = schedules.show(id).await?.schedule;
            if !owner.owns(
                row.delivery_target_kind,
                &row.delivery_target_id,
                row.delivery_topic_id.as_deref(),
            ) {
                return Err(ApiError::not_found(format!("schedule {id} not found")));
            }
        }
        request.extensions_mut().insert(owner);
    }
    Ok(next.run(request).await)
}

type Reply = Result<Json<ApiResponse<Value>>, ApiError>;

pub(crate) async fn create(
    owner: Option<axum::Extension<ScheduleOwner>>,
    State(service): State<ScheduleService>,
    body: Result<Json<CreateSchedule>, JsonRejection>,
) -> Reply {
    let Json(request) = body.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    if owner.is_some_and(|owner| {
        !owner.owns(
            request.delivery_target_kind,
            &request.delivery_target_id,
            request.delivery_topic_id.as_deref(),
        )
    }) {
        return Err(super::authentication::forbidden());
    }
    Ok(ok(json!(service.create(request).await?)))
}

#[derive(Deserialize)]
pub(crate) struct ListQuery {
    topic_id: Option<String>,
}

pub(crate) async fn list(
    Query(query): Query<ListQuery>,
    State(service): State<ScheduleService>,
    owner: Option<axum::Extension<ScheduleOwner>>,
) -> Reply {
    let mut rows = service.list().await?;
    if let Some(owner) = owner {
        rows.retain(|row| {
            owner.owns(
                row.delivery_target_kind,
                &row.delivery_target_id,
                row.delivery_topic_id.as_deref(),
            )
        });
    }
    if let Some(topic) = query.topic_id {
        rows.retain(|row| row.delivery_topic_id.as_ref() == Some(&topic));
    }
    Ok(ok(json!(rows)))
}

pub(crate) async fn show(State(service): State<ScheduleService>, Path(id): Path<String>) -> Reply {
    Ok(ok(json!(service.show(&id).await?)))
}

pub(crate) async fn update(
    owner: Option<axum::Extension<ScheduleOwner>>,
    State(service): State<ScheduleService>,
    Path(id): Path<String>,
    body: Result<Json<UpdateSchedule>, JsonRejection>,
) -> Reply {
    let Json(patch) = body.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    if let (Some(owner), Some(destination)) = (owner, &patch.destination)
        && !owner.owns(
            pontia_schedule::DeliveryTargetKind::Bot,
            &destination.bot_id,
            destination.topic_id.as_deref(),
        )
    {
        return Err(super::authentication::forbidden());
    }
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
