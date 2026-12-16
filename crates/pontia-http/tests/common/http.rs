use std::net::{Ipv4Addr, SocketAddr};

use axum::{
    Router,
    extract::{ConnectInfo, Request},
    middleware,
};
use pontia_application::AppState;
use pontia_bot::conversation::ConversationService;
use pontia_http::{
    BotState, HttpEntrypoints, HttpState, bot_local_router, bot_router, core_router,
};

pub(crate) fn conversations(app: &AppState) -> ConversationService {
    ConversationService::new(
        app.control().clone(),
        Some(app.pontia_home().to_owned()),
        app.workspace_browser().roots,
    )
    .with_target_invalidation(|db, bot, topic| {
        Box::pin(async move {
            pontia_schedule::ScheduleService::disable_for_bot(db, bot, topic).await?;
            pontia_trigger::TriggerService::disable_for_bot(db, bot, topic).await
        })
    })
}

#[derive(Clone)]
pub(crate) struct TestDispatcher;

impl pontia_core::delivery::TargetDispatcher for TestDispatcher {
    async fn dispatch(
        &self,
        _: &pontia_core::delivery::DeliveryTarget,
        input: &str,
    ) -> pontia_core::delivery::DeliveryOutcome {
        assert!(input.starts_with(r#"<source type="trigger""#));
        if input.contains(r#"source="system_load""#) {
            assert!(input.contains("\n\n[TEST FIRE"));
            assert!(!input.contains("UNTRUSTED MESSAGE"));
        } else {
            assert!(input.contains("\n\nEvent: issues\n-----BEGIN UNTRUSTED MESSAGE-----\n"));
            assert!(input.ends_with("\n-----END UNTRUSTED MESSAGE-----"));
        }
        pontia_core::delivery::DeliveryOutcome::Delivered
    }
}

pub(crate) fn entrypoints(state: impl Into<HttpState>) -> HttpEntrypoints {
    entrypoints_with_workflows(state.into(), None)
}

pub(crate) fn entrypoints_with_workflows(
    state: HttpState,
    workflows: Option<pontia_workflow::WorkflowState>,
) -> HttpEntrypoints {
    let app = state.app();
    let bots = conversations(app);
    let bot = BotState::new(app.clone(), bots.clone());
    let triggers = pontia_trigger::TriggerService::new(app.control().clone()).with_webhooks(
        std::sync::Arc::new(pontia_trigger::source::webhook::FileSecrets::new(
            app.pontia_home(),
        )),
        std::sync::Arc::new(TestSigner),
        tokio::sync::watch::channel(None).1,
    );
    let mut local_api = bot_local_router(bot.clone()).merge(pontia_http::trigger_local_router(
        app.clone(),
        triggers.clone(),
        bots.clone(),
        TestDispatcher,
    ));
    let mut external_api = core_router(app.clone())
        .merge(bot_router(bot.clone()))
        .merge(pontia_http::trigger_dashboard_router(
            1234,
            app.clone(),
            triggers,
            bots.clone(),
            TestDispatcher,
        ));
    let mut schedules = pontia_schedule::ScheduleService::new(app.control().clone());
    if let Some(workflows) = workflows {
        schedules = schedules.with_workflows(workflows.clone());
        local_api = local_api.merge(pontia_http::workflow_local_router(bot, workflows.clone()));
        external_api = external_api
            .merge(pontia_http::schedule_dashboard_router(
                app.clone(),
                schedules.clone(),
                pontia_workflow::WorkflowQueryService::new(workflows.clone()),
                bots.clone(),
            ))
            .merge(pontia_http::dashboard_events_router(
                app.clone(),
                workflows.clone(),
            ))
            .merge(pontia_http::workflow_dashboard_router(
                app.clone(),
                workflows,
                bots.clone(),
            ));
    }
    HttpEntrypoints::new(state, external_api, local_api, schedules, bots)
}

pub(crate) fn router(state: impl Into<HttpState>) -> Router {
    with_default_loopback(entrypoints(state).local_http())
}

pub(crate) fn with_default_loopback(router: Router) -> Router {
    router.layer(middleware::map_request(async |mut request: Request| {
        request
            .extensions_mut()
            .get_or_insert(ConnectInfo(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))));
        request
    }))
}

pub(crate) fn with_peer(mut request: Request, peer: SocketAddr) -> Request {
    request.extensions_mut().insert(ConnectInfo(peer));
    request
}

pub(crate) struct TestSigner;
impl pontia_trigger::WebhookTokenSigner for TestSigner {
    fn sign_webhook_token(
        &self,
        _: uuid::Uuid,
        _: u64,
    ) -> pontia_trigger::sampler::Task<'_, pontia_trigger::SignedWebhookRoute> {
        Box::pin(async {
            let token = format!("route-{}", uuid::Uuid::now_v7());
            Ok(pontia_trigger::SignedWebhookRoute {
                hook_url: format!("https://edge.test/hooks/{token}"),
                bearer_url: "https://edge.test/hooks".into(),
                token,
                edge_id: uuid::Uuid::nil(),
                edge_origin: "https://edge.test".into(),
                expires_at: "2099-01-01T00:00:00Z".into(),
            })
        })
    }
}
