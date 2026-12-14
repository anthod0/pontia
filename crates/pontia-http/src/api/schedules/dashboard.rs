use super::{Reply, RunQuery, TriggerQuery, ok};
use crate::api::response::ApiError;
use axum::{
    Extension, Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
};
use jiff::Timestamp;
use pontia_application::AppState;
use pontia_bot::conversation::{ConversationService, WorkStatus};
use pontia_core::Error;
use pontia_schedule::cron::device_timezone;
use pontia_schedule::{
    BotDestination, DeliveryTargetKind, OverlapPolicy, ScheduleKind, ScheduleRunRow,
    ScheduleService, ScheduleView, UpdateSchedule,
};
use pontia_workflow::{WorkflowNodeDefinition, WorkflowQueryService};
use serde::Serialize;
use serde_json::json;

#[derive(Serialize)]
struct DashboardSchedule {
    schedule_id: String,
    kind: ScheduleKind,
    overlap_policy: OverlapPolicy,
    prompt: Option<String>,
    profile_id: Option<String>,
    workspace_id: String,
    cron_expr: String,
    enabled: bool,
    delivery_target_id: String,
    delivery_target_kind: DeliveryTargetKind,
    delivery_topic_id: Option<String>,
    topic_title: Option<String>,
    topic_status: Option<String>,
    created_at: String,
    updated_at: String,
    workflow: Option<DashboardWorkflow>,
    target_name: Option<String>,
    target_state: TargetState,
    profile_name: Option<String>,
    workspace_name: Option<String>,
    device_timezone: String,
    next_run_at: Option<String>,
    last_run: Option<DashboardRun>,
}

#[derive(Serialize)]
struct DashboardWorkflow {
    title: String,
    nodes: Vec<DashboardNode>,
}

#[derive(Serialize)]
struct DashboardNode {
    #[serde(flatten)]
    definition: WorkflowNodeDefinition,
    execution_profile_name: Option<String>,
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
    workflow_bot_destination: Option<BotDestination>,
    status: String,
    duration_ms: Option<i64>,
    failure: Option<pontia_core::domain::FailureInfo>,
}

fn timestamp(value: &str) -> pontia_core::Result<Timestamp> {
    value
        .parse::<Timestamp>()
        .map_err(|err| Error::Domain(err.to_string()))
}

async fn run_view(
    app: &AppState,
    workflows: &WorkflowQueryService,
    run: ScheduleRunRow,
) -> Result<DashboardRun, ApiError> {
    let queries = app.control().queries();
    let session = match &run.session_id {
        Some(id) => queries.session_outcome(id).await?,
        None => None,
    };
    let (session_state, mut failure) = session.map_or((None, None), |s| (Some(s.state), s.failure));
    let workflow = match &run.workflow_id {
        Some(id) => workflows
            .get_workflow(id)
            .await
            .map_err(crate::api::workflows::map_workflow_error)?,
        None => None,
    };
    let mut duration_ms = workflow
        .as_ref()
        .and_then(|w| w.started_at.as_ref().map(|_| w.elapsed_ms as i64));
    let workflow_bot_destination = if let Some(view) = &workflow {
        use pontia_core::delivery::DeliveryTarget;
        match workflows
            .delivery_target(&view.workflow_id)
            .await
            .map_err(crate::api::workflows::map_workflow_error)?
        {
            Some(DeliveryTarget::Application {
                application_id,
                target_id,
            }) if application_id == "bot" => Some(BotDestination {
                bot_id: target_id,
                topic_id: None,
            }),
            Some(target) => target.as_bot_topic().map(|(bot, topic)| BotDestination {
                bot_id: bot.into(),
                topic_id: Some(topic.into()),
            }),
            None => None,
        }
    } else {
        None
    };
    if let Some(view) = &workflow {
        failure = view.failure.clone();
    }
    let workflow_progress = workflow.map(|w| pontia_schedule::WorkflowProgress {
        state: w.state,
        completed: w.agent_completed_count,
        total: w.agent_total_count,
    });
    let mut status = if run.skip_reason.is_some() {
        "skipped"
    } else if let Some(progress) = &workflow_progress {
        &progress.state
    } else if run.workflow_id.is_some() {
        "workflow_unavailable"
    } else {
        session_state.as_deref().unwrap_or("session_unavailable")
    }
    .to_owned();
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
            if failure.is_none() {
                failure = turn.failure.clone();
                status = match turn.state.as_str() {
                    "queued" | "running" => "running".to_owned(),
                    _ => turn.state.clone(),
                };
            }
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
        workflow_bot_destination,
        status,
        duration_ms,
        failure,
    })
}

async fn schedule_view(
    app: &AppState,
    bots: &ConversationService,
    workflows: &WorkflowQueryService,
    view: ScheduleView,
) -> Result<DashboardSchedule, ApiError> {
    let ScheduleView {
        schedule,
        next_run_at,
        last_run,
    } = view;
    let id = &schedule.delivery_target_id;
    let topic: Option<(String, String)> = if let Some(topic) = &schedule.delivery_topic_id {
        sqlx::query_as("SELECT title,status FROM bot_topics WHERE id=? AND bot_id=?")
            .bind(topic)
            .bind(id)
            .fetch_optional(&app.control().db())
            .await
            .map_err(Error::from)?
    } else {
        None
    };
    let (topic_title, topic_status) = topic.unzip();
    let (target_name, target_state) = match schedule.delivery_target_kind {
        DeliveryTargetKind::Bot => match bots.records().get(id).await {
            Ok(bot) => {
                let state = bots.status(&bot).await?;
                (Some(bot.name), TargetState::Bot(state))
            }
            Err(Error::NotFound(_)) => (None, TargetState::Deleted),
            Err(err) => return Err(err.into()),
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
        .workspace_metadata(&schedule.workspace_id)
        .await?
        .map(|w| w.name.unwrap_or(w.display_path));
    let last_run = match last_run {
        Some(run) => Some(run_view(app, workflows, run).await?),
        None => None,
    };
    let device_timezone = device_timezone(
        next_run_at
            .as_deref()
            .map(timestamp)
            .transpose()?
            .unwrap_or_else(Timestamp::now),
    );
    let workflow = if let Some(spec) = schedule.workflow_spec {
        let mut nodes = Vec::with_capacity(spec.nodes.len());
        for definition in spec.nodes {
            let execution_profile_name = app
                .control()
                .agent_profiles()
                .resolve(&definition.execution_profile_id)
                .await?
                .map(|p| p.name);
            nodes.push(DashboardNode {
                definition,
                execution_profile_name,
            });
        }
        Some(DashboardWorkflow {
            title: spec.title,
            nodes,
        })
    } else {
        None
    };
    Ok(DashboardSchedule {
        workflow,
        schedule_id: schedule.schedule_id,
        kind: schedule.kind,
        overlap_policy: schedule.overlap_policy,
        prompt: schedule.prompt,
        profile_id: schedule.profile_id,
        workspace_id: schedule.workspace_id,
        cron_expr: schedule.cron_expr,
        enabled: schedule.enabled,
        delivery_target_id: schedule.delivery_target_id,
        delivery_target_kind: schedule.delivery_target_kind,
        delivery_topic_id: schedule.delivery_topic_id,
        topic_title,
        topic_status,
        created_at: schedule.created_at,
        updated_at: schedule.updated_at,

        target_name,
        target_state,
        profile_name,
        workspace_name,
        device_timezone,
        next_run_at,
        last_run,
    })
}

pub(crate) async fn profiles(Extension(app): Extension<AppState>) -> Reply {
    let profiles = app.control().agent_profiles();
    let mut options = Vec::new();
    for profile in profiles.list_resolved().await? {
        let (Some(client), Some(key)) = (profile.client_type, profile.client_key) else {
            continue;
        };
        if profiles
            .launch_client_unavailable_reason(&client, &key, true)
            .await?
            .is_none()
        {
            options.push(json!({
                "profile_id": profile.profile_id,
                "name": profile.name,
                "client_type": client,
                "client_key": key,
                "model": profile.model,
            }));
        }
    }
    Ok(ok(json!(options)))
}

pub(crate) async fn list(
    State(service): State<ScheduleService>,
    Extension(workflows): Extension<WorkflowQueryService>,
    Extension(app): Extension<AppState>,
    Extension(bots): Extension<ConversationService>,
) -> Reply {
    let mut schedules = Vec::new();
    for schedule in service.list().await? {
        schedules
            .push(schedule_view(&app, &bots, &workflows, service.describe(schedule).await?).await?);
    }
    Ok(ok(json!(schedules)))
}

pub(crate) async fn show(
    State(service): State<ScheduleService>,
    Extension(workflows): Extension<WorkflowQueryService>,
    Extension(app): Extension<AppState>,
    Extension(bots): Extension<ConversationService>,
    Path(id): Path<String>,
) -> Reply {
    Ok(ok(json!(
        schedule_view(&app, &bots, &workflows, service.show(&id).await?).await?
    )))
}

pub(crate) async fn runs(
    State(service): State<ScheduleService>,
    Extension(workflows): Extension<WorkflowQueryService>,
    Extension(app): Extension<AppState>,
    Path(id): Path<String>,
    query: std::result::Result<Query<RunQuery>, QueryRejection>,
) -> Reply {
    let Query(query) = query.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    let mut runs = Vec::new();
    for row in service.run_history(&id, query.limit()).await? {
        runs.push(run_view(&app, &workflows, row).await?);
    }
    Ok(ok(json!(runs)))
}

pub(crate) async fn update_prompts(
    State(service): State<ScheduleService>,
    Path(id): Path<String>,
    body: Result<Json<pontia_schedule::SchedulePromptPatch>, JsonRejection>,
) -> Reply {
    let Json(patch) = body.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    service.update_prompts(&id, patch).await?;
    Ok(ok(json!(id)))
}

pub(crate) async fn transfer(
    State(service): State<ScheduleService>,
    Path(id): Path<String>,
    body: Result<Json<BotDestination>, JsonRejection>,
) -> Reply {
    let Json(destination) = body.map_err(|err| ApiError::invalid_request(err.body_text()))?;
    service
        .update(
            &id,
            UpdateSchedule {
                destination: Some(destination),
                ..Default::default()
            },
        )
        .await?;
    Ok(ok(json!(id)))
}

pub(crate) async fn run(
    State(service): State<ScheduleService>,
    Extension(workflows): Extension<WorkflowQueryService>,
    Extension(app): Extension<AppState>,
    Path(id): Path<String>,
    Query(query): Query<TriggerQuery>,
) -> Reply {
    Ok(ok(json!(
        run_view(
            &app,
            &workflows,
            service.trigger_now(&id, query.force).await?
        )
        .await?
    )))
}
