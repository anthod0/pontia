use axum::Router;
use pontia_application::AppState;
use pontia_bot::conversation::ConversationService;
use pontia_http::{BotState, HttpEntrypoints, HttpState, bot_router, core_router};

pub(crate) fn conversations(app: &AppState) -> ConversationService {
    ConversationService::new(
        app.control().clone(),
        Some(app.pontia_home().to_owned()),
        app.workspace_browser().roots,
    )
}

pub(crate) fn entrypoints(state: impl Into<HttpState>) -> HttpEntrypoints {
    entrypoints_with_routes(state.into(), Router::new())
}

pub(crate) fn entrypoints_with_routes(state: HttpState, routes: Router) -> HttpEntrypoints {
    let app = state.app();
    let bots = conversations(app);
    let bot = BotState::new(app.clone(), bots.clone());
    let external_api = core_router(app.clone())
        .merge(bot_router(bot))
        .merge(routes);
    let schedules = pontia_schedule::ScheduleService::new(app.control().clone());
    HttpEntrypoints::new(state, external_api, schedules, bots)
}

pub(crate) fn router(state: impl Into<HttpState>) -> Router {
    entrypoints(state).local_http()
}
