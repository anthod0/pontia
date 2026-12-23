mod github;
use super::{
    authentication::{Principal, authenticate, forbidden, principal},
    delivery_targets::{NotifyTarget, TargetOwner, bot_target, target_summary},
    response::{ApiError, ApiResponse, ok, ok_with_meta},
};
use axum::http::StatusCode;
use axum::{
    Extension, Json, Router,
    extract::{
        Path, Query, Request, State,
        rejection::{JsonRejection, QueryRejection},
    },
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
};
use pontia_application::AppState;
use pontia_bot::conversation::ConversationService;
use pontia_core::delivery::{DeliveryTarget, TargetDispatcher};
use pontia_trigger::FileSecrets;
use pontia_trigger::{
    ActionConfig, CreateTrigger, TransferTrigger, TriggerEvent, TriggerSecretStore, TriggerService,
    TriggerView, UpdateTrigger,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::num::NonZeroU32;

#[derive(Clone)]
struct Api {
    app: AppState,
    service: TriggerService,
    bots: ConversationService,
    dashboard: bool,
}

pub fn trigger_local_router(
    app: AppState,
    service: TriggerService,
    bots: ConversationService,
    dispatcher: impl TargetDispatcher + Clone,
) -> Router {
    let api = Api {
        app,
        service,
        bots,
        dashboard: false,
    };
    routes(dispatcher)
        .route("/triggers/catalog", get(catalog))
        .route(
            "/triggers/secrets",
            get(secret_names).with_state(api.app.clone()),
        )
        .route_layer(middleware::from_fn_with_state(api, authenticate_trigger))
}

pub fn trigger_dashboard_router(
    bound_port: u16,
    app: AppState,
    service: TriggerService,
    bots: ConversationService,
    dispatcher: impl TargetDispatcher + Clone,
) -> Router {
    Router::new()
        .merge(secret_routes(app.clone(), service.clone()))
        .nest(
            "/api/v1",
            routes(dispatcher)
                .merge(github::management(bound_port))
                .route("/triggers/webhook/readiness", get(webhook_readiness))
                .route_layer(middleware::from_fn_with_state(app.clone(), authenticate))
                .layer(Extension(Api {
                    app,
                    service,
                    bots,
                    dashboard: true,
                })),
        )
}

fn secret_routes(app: AppState, service: TriggerService) -> Router {
    Router::new()
        .route("/api/v1/trigger-secrets", get(secret_names))
        .route(
            "/api/v1/trigger-secrets/{name}",
            get(reveal_secret).delete(delete_secret),
        )
        .route_layer(middleware::from_fn_with_state(app.clone(), authenticate))
        .route("/api/v1/trigger-secrets", post(create_secret))
        .layer(Extension(service))
        .with_state(app)
        .route_layer(middleware::from_fn(require_loopback_or_e2e))
}

async fn require_loopback_or_e2e(request: Request, next: Next) -> Result<Response, ApiError> {
    if request
        .extensions()
        .get::<crate::e2e::AuthenticatedE2eRequest>()
        .is_some()
    {
        return Ok(next.run(request).await);
    }
    crate::local::require_loopback(request, next).await
}

async fn webhook_readiness(Extension(api): Extension<Api>) -> Reply {
    Ok(ok(json!({
        "remote_ready": api.service.remote_ready(),
        "edge_online": api.service.edge_online(),
    })))
}

async fn secret_names(State(app): State<AppState>) -> Reply {
    Ok(ok(json!(FileSecrets::new(app.pontia_home()).names()?)))
}

async fn delete_secret(
    Extension(service): Extension<TriggerService>,
    State(app): State<AppState>,
    Path(name): Path<String>,
) -> Reply {
    let store = FileSecrets::new(app.pontia_home());
    if !store.exists(&name)? {
        return Err(ApiError::not_found("trigger secret not found"));
    }
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM triggers
         WHERE json_extract(source_config, '$.secret_name') = ?1
            OR json_extract(source_config, '$.auth.secret_name') = ?1)",
    )
    .bind(&name)
    .fetch_one(&app.db())
    .await
    .map_err(pontia_core::Error::from)?;
    if used {
        return Err(pontia_core::Error::Conflict {
            code: "secret_in_use",
            message: "trigger secret is in use".into(),
        }
        .into());
    }
    store.remove(&name)?;
    service.x_stream_wakeup().notify_waiters();
    Ok(ok(json!({"name":name})))
}

async fn reveal_secret(
    State(app): State<AppState>,
    Path(name): Path<String>,
) -> Result<impl axum::response::IntoResponse, ApiError> {
    let bytes = match FileSecrets::new(app.pontia_home()).read_secret(&name) {
        Ok(bytes) => bytes,
        Err(pontia_core::Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ApiError::not_found("trigger secret not found"));
        }
        Err(e) => return Err(e.into()),
    };
    let value = String::from_utf8(bytes)
        .map_err(|_| pontia_core::Error::Domain("trigger secret is not UTF-8".into()))?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        ok(json!({"name":name,"value":value})),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Secret {
    name: String,
    generate: Option<bool>,
    value: Option<String>,
}

async fn create_secret(
    Extension(service): Extension<TriggerService>,
    State(app): State<AppState>,
    e2e: Option<Extension<crate::e2e::AuthenticatedE2eRequest>>,
    headers: axum::http::HeaderMap,
    input: Body<Secret>,
) -> Result<(StatusCode, Json<ApiResponse<Value>>), ApiError> {
    let caller = if e2e.is_some() {
        Principal::LocalAdmin
    } else {
        principal(&app, &headers).await?
    };
    let invalid =
        || ApiError::invalid_request("expected a name and either generate=true or a value");
    let Json(secret) = input.map_err(|_| invalid())?;
    let store = FileSecrets::new(app.pontia_home());
    match (secret.generate, secret.value) {
        (Some(true), None) if matches!(caller, Principal::Session(_)) => return Err(forbidden()),
        (Some(true), None) => store.generate(&secret.name)?,
        (None, Some(value)) => store.import(&secret.name, value.as_bytes())?,
        _ => return Err(invalid()),
    }
    service.x_stream_wakeup().notify_waiters();
    Ok((StatusCode::CREATED, ok(json!({"name":secret.name}))))
}

fn routes<D: TargetDispatcher + Clone>(dispatcher: D) -> Router {
    Router::new()
        .route("/triggers/github/apps", get(github::apps))
        .route("/triggers", get(list).post(create))
        .route("/triggers/system-load/snapshot", get(snapshot))
        .route("/triggers/{id}", get(show).patch(update).delete(delete))
        .route("/triggers/{id}/webhook/rotate", post(rotate))
        .route("/triggers/{id}/transfer", post(transfer))
        .route("/triggers/{id}/enable", post(enable))
        .route("/triggers/{id}/disable", post(disable))
        .route(
            "/triggers/{id}/test",
            post(test::<D>).layer(Extension(dispatcher)),
        )
        .route("/triggers/{id}/events", get(events))
}

async fn authenticate_trigger(
    State(mut api): State<Api>,
    Path(params): Path<std::collections::HashMap<String, String>>,
    mut req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if let Some(owner) = TargetOwner::resolve(&api.app, &api.bots, req.headers()).await? {
        if let Some(id) = params.get("id") {
            let row = api.service.get(id).await?;
            if !owner.owns(&row.delivery_target()) {
                return Err(ApiError::not_found(format!("trigger {id} not found")));
            }
            api.service = api.service.at_target(&row);
        }
        req.extensions_mut().insert(owner);
    }
    req.extensions_mut().insert(api);
    Ok(next.run(req).await)
}

type Reply = Result<Json<ApiResponse<Value>>, ApiError>;
type Owner = Option<Extension<TargetOwner>>;
type Body<T> = Result<Json<T>, JsonRejection>;

fn body<T>(input: Body<T>) -> Result<T, ApiError> {
    input
        .map(|Json(v)| v)
        .map_err(|e| ApiError::invalid_request(e.body_text()))
}

#[derive(Deserialize)]
struct Destination {
    delivery_target_kind: Option<String>,
    delivery_target_id: Option<String>,
    delivery_topic_id: Option<String>,
}

impl Destination {
    fn target(self, owner: &Owner) -> Result<Option<DeliveryTarget>, ApiError> {
        let target = match (
            self.delivery_target_kind.as_deref(),
            self.delivery_target_id,
            self.delivery_topic_id,
        ) {
            (None, None, None) => return Ok(None),
            (Some("bot"), Some(id), topic) if !id.contains(':') => {
                bot_target(&id, topic.as_deref())
            }
            (Some("session"), Some(session_id), None) => DeliveryTarget::Session { session_id },
            _ => return Err(ApiError::invalid_request("invalid delivery target")),
        };
        if owner.as_ref().is_some_and(|o| !o.owns(&target)) {
            return Err(forbidden());
        }
        Ok(Some(target))
    }

    fn required(self, owner: &Owner) -> Result<DeliveryTarget, ApiError> {
        self.target(owner)?
            .ok_or_else(|| ApiError::invalid_request("missing delivery target"))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    SystemLoad,
    PathWatch,
    Rss,
    Github,
    XStream,
    Webhook,
    Linear,
    Paddle,
    Sentry,
    Shopify,
    Stripe,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Notify,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    notify_target: Option<NotifyTarget>,
    name: String,
    #[serde(rename = "source_kind")]
    source: Option<Source>,
    source_config: Value,
    #[serde(rename = "action_kind")]
    _action: Option<Action>,
    #[serde(default)]
    action_config: ActionConfig,
    poll_interval_sec: Option<u32>,
    cooldown_sec: Option<u32>,
    #[serde(default)]
    disabled: bool,
    #[serde(flatten)]
    destination: Destination,
}

async fn create(Extension(api): Extension<Api>, owner: Owner, input: Body<Create>) -> Reply {
    let r = body(input)?;
    if r.notify_target.is_some() && !api.dashboard {
        return Err(forbidden());
    }
    let id = api
        .service
        .create_source(
            match r.source {
                Some(Source::Github) => "github",
                Some(Source::XStream) => "x_stream",
                Some(Source::Webhook) => "webhook",
                Some(Source::Stripe) => "stripe",
                Some(Source::Linear) => "linear",
                Some(Source::Sentry) => "sentry",
                Some(Source::Shopify) => "shopify",
                Some(Source::Paddle) => "paddle",
                Some(Source::PathWatch) => "path_watch",
                Some(Source::Rss) => "rss",
                Some(Source::SystemLoad) | None => "system_load",
            },
            CreateTrigger {
                name: r.name,
                source_config: r.source_config,
                action_config: r.action_config,
                target: r.destination.required(&owner)?,
                disabled: r.disabled,
                poll_interval_sec: r.poll_interval_sec,
                cooldown_sec: r.cooldown_sec,
            },
        )
        .await?;
    if let Some(origin) = r.notify_target {
        let bots = api.bots.clone();
        let message = format!("Trigger {id} created.");
        tokio::spawn(async move {
            if let Err(error) = bots
                .deliver_system_notification(origin.target(), &message)
                .await
            {
                tracing::warn!(%error, "Trigger creation notification failed");
            }
        });
    }
    api.saved(&id).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    name: Option<String>,
    source_config: Option<Value>,
    action_config: Option<ActionConfig>,
    poll_interval_sec: Option<u32>,
    cooldown_sec: Option<u32>,
    #[serde(flatten)]
    destination: Destination,
    enable: Option<bool>,
}

async fn update(
    Extension(api): Extension<Api>,
    Path(id): Path<String>,
    owner: Owner,
    input: Body<Patch>,
) -> Reply {
    let p = body(input)?;
    let target = p.destination.target(&owner)?;
    let transfer = if let Some(target) = target {
        let row = api.service.get(&id).await?;
        Some(TransferTrigger {
            target,
            enable: p.enable.unwrap_or(row.enabled),
        })
    } else {
        None
    };
    api.service
        .update_rule(
            &id,
            UpdateTrigger {
                name: p.name,
                source_config: p.source_config,
                action_config: p.action_config,
                poll_interval_sec: p.poll_interval_sec,
                cooldown_sec: p.cooldown_sec,
                transfer,
            },
            p.enable,
        )
        .await?;
    api.saved(&id).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Transfer {
    #[serde(flatten)]
    destination: Destination,
    enable: bool,
}

async fn transfer(
    Extension(api): Extension<Api>,
    Path(id): Path<String>,
    owner: Owner,
    input: Body<Transfer>,
) -> Reply {
    let r = body(input)?;
    api.service
        .transfer(
            &id,
            TransferTrigger {
                target: r.destination.required(&owner)?,
                enable: r.enable,
            },
        )
        .await?;
    api.saved(&id).await
}

async fn enable(Extension(api): Extension<Api>, Path(id): Path<String>) -> Reply {
    api.service.enable(&id).await?;
    api.saved(&id).await
}

async fn disable(Extension(api): Extension<Api>, Path(id): Path<String>) -> Reply {
    api.service.disable(&id).await?;
    api.saved(&id).await
}

async fn delete(Extension(api): Extension<Api>, Path(id): Path<String>) -> Reply {
    api.service.delete(&id).await?;
    Ok(ok(Value::Null))
}

#[derive(Deserialize)]
struct Filters {
    topic_id: Option<String>,
    source_kind: Option<String>,
    enabled: Option<bool>,
}

async fn catalog(Extension(api): Extension<Api>, owner: Owner) -> Reply {
    let rows = api.service.list().await?;
    let connected = api
        .service
        .github_apps()
        .await?
        .iter()
        .any(|app| app.installation_count() > 0);
    let entries = [
        "system_load",
        "path_watch",
        "rss",
        "webhook",
        "github",
        "stripe",
        "linear",
        "paddle",
        "sentry",
        "shopify",
        "x_stream",
    ]
    .map(|kind| {
        let count = rows
            .iter()
            .filter(|v| {
                v.row.source_kind == kind
                    && owner
                        .as_ref()
                        .is_none_or(|o| o.owns(&v.row.delivery_target()))
            })
            .count();
        let id = if kind == "system_load" { "load" } else { kind };
        let status = if kind == "github" && connected {
            format!("connected triggers={count}")
        } else if count == 0 {
            "available".into()
        } else {
            format!("triggers={count}")
        };
        (id, status)
    });
    Ok(ok(json!(entries)))
}

async fn list(Extension(api): Extension<Api>, owner: Owner, Query(q): Query<Filters>) -> Reply {
    let mut rows = vec![];
    for view in api.service.list().await? {
        let target = view.row.delivery_target();
        if owner.as_ref().is_some_and(|o| !o.owns(&target))
            || q.enabled.is_some_and(|e| e != view.row.enabled)
            || q.source_kind
                .as_ref()
                .is_some_and(|s| s != &view.row.source_kind)
            || q.topic_id
                .as_deref()
                .is_some_and(|t| target.as_bot_topic().map(|(_, topic)| topic) != Some(t))
        {
            continue;
        }
        rows.push(api.view(view, true).await?);
    }
    Ok(ok(Value::Array(rows)))
}

async fn rotate(Extension(api): Extension<Api>, Path(id): Path<String>) -> Reply {
    api.service.rotate_webhook(&id).await?;
    show(Extension(api), Path(id)).await
}

async fn show(Extension(api): Extension<Api>, Path(id): Path<String>) -> Reply {
    Ok(ok(api
        .view(api.service.describe(&id).await?, false)
        .await?))
}

#[derive(Deserialize)]
struct SnapshotQuery {
    disk_path: Option<String>,
}

async fn snapshot(Query(q): Query<SnapshotQuery>) -> Reply {
    Ok(ok(json!(
        pontia_trigger::sampler::snapshot(q.disk_path.as_deref()).await?
    )))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Test {
    dry_run: Option<bool>,
    sample: Option<Sample>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    #[serde(default)]
    headers: std::collections::HashMap<String, String>,
    #[serde(default)]
    body: Value,
}

async fn test<D: TargetDispatcher + Clone>(
    Extension(api): Extension<Api>,
    Path(id): Path<String>,
    Extension(dispatcher): Extension<D>,
    input: Body<Test>,
) -> Reply {
    let test = body(input)?;
    let sample = test.sample.map(|s| json!(s));
    if test.dry_run.unwrap_or(true) {
        let preview = api.service.dry_run_sample(&id, sample).await?;
        Ok(ok(json!({"dry_run":true,"preview":preview})))
    } else {
        let event = api
            .service
            .test_fire_sample(&id, &dispatcher, sample)
            .await?;
        Ok(ok(json!({"dry_run":false,"event":event_view(event)})))
    }
}

#[derive(Deserialize)]
struct Events {
    limit: Option<NonZeroU32>,
    before: Option<String>,
}

async fn events(
    Extension(api): Extension<Api>,
    Path(id): Path<String>,
    query: Result<Query<Events>, QueryRejection>,
) -> Reply {
    let Query(q) = query.map_err(|e| ApiError::invalid_request(e.body_text()))?;
    api.service.get(&id).await?;
    let limit = q.limit.map_or(20, NonZeroU32::get);
    let mut rows = api
        .service
        .events(&id, limit.saturating_add(1), q.before.as_deref())
        .await?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let cursor = more.then(|| rows.last().unwrap().event_id.clone());
    let data = Value::Array(rows.into_iter().map(event_view).collect());
    Ok(ok_with_meta(
        data,
        json!({"has_more":more,"next_before":cursor}),
    ))
}

fn destination<'a>(
    application: Option<&str>,
    id: &'a str,
) -> (&'static str, &'a str, Option<&'a str>) {
    match application {
        None => ("session", id, None),
        Some("bot_topic") => {
            let (bot, topic) = id.split_once(':').expect("validated Bot Topic");
            ("bot", bot, Some(topic))
        }
        Some(_) => ("bot", id, None),
    }
}

fn event_view(e: TriggerEvent) -> Value {
    let (kind, id, topic) = destination(e.target_application_id.as_deref(), &e.target_id);
    json!({
        "event_id": e.event_id,
        "trigger_id": e.trigger_id,
        "event_kind": e.event_kind,
        "summary": e.summary,
        "payload": e.payload,
        "action_kind": e.action_kind,
        "delivery_target_kind": kind,
        "delivery_target_id": id,
        "delivery_topic_id": topic,
        "delivery_status": e.delivery_status,
        "delivery_error": e.delivery_error,
        "occurrence_count": e.occurrence_count,
        "occurred_at": e.occurred_at,
        "delivered_at": e.delivered_at,
    })
}

impl Api {
    async fn saved(&self, id: &str) -> Reply {
        if self.dashboard {
            Ok(ok(self
                .view(self.service.describe(id).await?, false)
                .await?))
        } else {
            Ok(ok(json!(id)))
        }
    }

    async fn view(&self, view: TriggerView, summary: bool) -> Result<Value, ApiError> {
        let r = view.row;
        let (kind, id, topic) = destination(r.target_application_id.as_deref(), &r.target_id);
        let webhook = if matches!(
            r.source_kind.as_str(),
            "webhook" | "paddle" | "stripe" | "linear" | "shopify" | "sentry"
        ) {
            let route = self.service.webhook_route(&r.trigger_id).await?;
            let mut info = json!({
                "hook_id":route.hook_id,
                "last_received_at":route.last_received_at, "last_ping_at":route.last_ping_at,
                "last_auth_error":route.last_auth_error, "last_auth_error_at":route.last_auth_error_at,
                "auth_failure_count":route.auth_failure_count,
            });
            if summary {
                let base = route.hook_url.rsplit_once('/').map_or("", |(base, _)| base);
                info["masked_url"] = json!(format!("{base}/***"));
            } else {
                info["hook_url"] = json!(route.hook_url);
            }
            info
        } else {
            Value::Null
        };
        let load = view.load.as_ref();
        let mut result = json!({
            "webhook":webhook,
            "trigger_id": r.trigger_id,
            "name": r.name,
            "source_kind": r.source_kind,
            "source_config": r.source_config,
            "action_kind": r.action_kind,
            "action_config": r.action_config,
            "poll_interval_sec": r.poll_interval_sec,
            "cooldown_sec": r.cooldown_sec,
            "enabled": r.enabled,
            "disabled_reason": r.disabled_reason,
            "phase": load.map(|state| &state.phase),
            "breach_since": load.map(|state| &state.breach_since),
            "alerted_at": load.map(|state| &state.alerted_at),
            "cooldown_until": r.cooldown_until,
            "last_checked_at": r.last_checked_at,
            "last_triggered_at": r.last_triggered_at,
            "last_sample": load.map(|state| &state.last_sample),
            "last_error": r.last_error,
            "consecutive_errors": r.consecutive_errors,
            "delivery_target_kind": kind,
            "delivery_target_id": id,
            "delivery_topic_id": topic,
            "last_event": view.latest_event.map(event_view),
            "created_at": r.created_at,
            "updated_at": r.updated_at,
        });
        if self.dashboard {
            let summary = target_summary(&self.app, &self.bots, &r.delivery_target()).await?;
            result["target_name"] = json!(summary.target_name);
            result["target_state"] = json!(summary.target_state);
            result["topic_title"] = json!(summary.topic_title);
            result["topic_status"] = json!(summary.topic_status);
        }
        Ok(result)
    }
}
