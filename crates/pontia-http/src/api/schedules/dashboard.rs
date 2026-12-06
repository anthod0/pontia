use super::{Reply, RunQuery, TriggerQuery, ok};
use crate::api::response::ApiError;
use axum::{
    Extension,
    extract::{Path, Query, State, rejection::QueryRejection},
};
use jiff::Timestamp;
use pontia_application::AppState;
use pontia_bot::conversation::{ConversationService, WorkStatus};
use pontia_core::{Error, Result};
use pontia_schedule::cron::device_timezone;
use pontia_schedule::{
    DeliveryTargetKind, ScheduleRow, ScheduleRunRow, ScheduleService, ScheduleView,
};
use serde::Serialize;
use serde_json::json;

#[derive(Serialize)]
struct DashboardSchedule {
    #[serde(flatten)]
    schedule: ScheduleRow,
    target_name: Option<String>,
    target_state: TargetState,
    profile_name: Option<String>,
    workspace_name: Option<String>,
    device_timezone: String,
    next_run_at: Option<String>,
    last_run: Option<DashboardRun>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum TargetState {
    Bot(WorkStatus),
    Session(String),
    Deleted,
}

#[derive(Serialize)]
struct DashboardRun {
    #[serde(flatten)]
    run: ScheduleRunRow,
    device_timezone: String,
    session_state: Option<String>,
    workflow_progress: Option<pontia_schedule::WorkflowProgress>,
    status: String,
    duration_ms: Option<i64>,
}

fn timestamp(value: &str) -> Result<Timestamp> {
    value
        .parse::<Timestamp>()
        .map_err(|err| Error::Domain(err.to_string()))
}

async fn run_view(
    app: &AppState,
    service: &ScheduleService,
    run: ScheduleRunRow,
) -> Result<DashboardRun> {
    let queries = app.control().queries();
    let session_state = match &run.session_id {
        Some(id) => queries.session_state(id).await?.map(|s| s.to_string()),
        None => None,
    };
    let workflow_progress = match &run.workflow_id {
        Some(id) => service.workflow_progress(id).await?,
        None => None,
    };
    let mut status = if run.skip_reason.is_some() {
        "skipped"
    } else if let Some(progress) = &workflow_progress {
        &progress.state
    } else {
        session_state.as_deref().unwrap_or("session_unavailable")
    }
    .to_owned();
    let mut duration_ms = None;
    if let Some(id) = &run.session_id
        && session_state.is_some()
    {
        let turns = queries.list_turns(id).await?;
        let turn = turns.iter().max_by_key(|turn| {
            (
                matches!(turn.state.as_str(), "queued" | "running"),
                &turn.created_at,
                &turn.turn_id,
            )
        });
        if let Some(turn) = turn {
            status = match turn.state.as_str() {
                "queued" | "running" => "running".to_owned(),
                _ => turn.state.clone(),
            };
            if let (Some(start), Some(end)) = (&turn.started_at, &turn.completed_at) {
                duration_ms =
                    Some(timestamp(end)?.as_millisecond() - timestamp(start)?.as_millisecond());
            }
        }
    }
    Ok(DashboardRun {
        device_timezone: device_timezone(timestamp(&run.scheduled_for)?),
        run,
        session_state,
        workflow_progress,
        status,
        duration_ms,
    })
}

async fn schedule_view(
    app: &AppState,
    bots: &ConversationService,
    service: &ScheduleService,
    view: ScheduleView,
) -> Result<DashboardSchedule> {
    let ScheduleView {
        schedule,
        next_run_at,
        last_run,
    } = view;
    let id = &schedule.delivery_target_id;
    let (target_name, target_state) = match schedule.delivery_target_kind {
        DeliveryTargetKind::Bot => match bots.records().get(id).await {
            Ok(bot) => {
                let state = bots.status(&bot).await?;
                (Some(bot.name), TargetState::Bot(state))
            }
            Err(Error::NotFound(_)) => (None, TargetState::Deleted),
            Err(err) => return Err(err),
        },
        DeliveryTargetKind::Session => match app.control().queries().get_session(id).await? {
            Some(session) => (session.title, TargetState::Session(session.state)),
            None => (None, TargetState::Deleted),
        },
    };
    let profile_name = match &schedule.profile_id {
        Some(id) => app
            .control()
            .agent_profiles()
            .resolve(id)
            .await?
            .map(|p| p.name),
        None => None,
    };
    let workspace_name = app
        .control()
        .queries()
        .get_workspace(&schedule.workspace_id)
        .await?
        .map(|w| w.name.unwrap_or(w.display_path));
    let last_run = match last_run {
        Some(run) => Some(run_view(app, service, run).await?),
        None => None,
    };
    let device_timezone = device_timezone(
        next_run_at
            .as_deref()
            .map(timestamp)
            .transpose()?
            .unwrap_or_else(Timestamp::now),
    );
    Ok(DashboardSchedule {
        schedule,
        target_name,
        target_state,
        profile_name,
        workspace_name,
        device_timezone,
        next_run_at,
        last_run,
    })
}

pub(crate) async fn list(
    State(service): State<ScheduleService>,
    Extension(app): Extension<AppState>,
    Extension(bots): Extension<ConversationService>,
) -> Reply {
    let mut schedules = Vec::new();
    for schedule in service.list().await? {
        schedules
            .push(schedule_view(&app, &bots, &service, service.describe(schedule).await?).await?);
    }
    Ok(ok(json!(schedules)))
}

pub(crate) async fn show(
    State(service): State<ScheduleService>,
    Extension(app): Extension<AppState>,
    Extension(bots): Extension<ConversationService>,
    Path(id): Path<String>,
) -> Reply {
    Ok(ok(json!(
        schedule_view(&app, &bots, &service, service.show(&id).await?).await?
    )))
}

pub(crate) async fn runs(
    State(service): State<ScheduleService>,
    Extension(app): Extension<AppState>,
    Path(id): Path<String>,
    query: std::result::Result<Query<RunQuery>, QueryRejection>,
) -> Reply {
    let Query(query) = query.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    let mut runs = Vec::new();
    for row in service.run_history(&id, query.limit()).await? {
        runs.push(run_view(&app, &service, row).await?);
    }
    Ok(ok(json!(runs)))
}

pub(crate) async fn run(
    State(service): State<ScheduleService>,
    Extension(app): Extension<AppState>,
    Path(id): Path<String>,
    Query(query): Query<TriggerQuery>,
) -> Reply {
    Ok(ok(json!(
        run_view(&app, &service, service.trigger_now(&id, query.force).await?).await?
    )))
}
