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
}

pub(crate) fn entrypoints(state: impl Into<HttpState>) -> HttpEntrypoints {
    entrypoints_with_routes(state.into(), Router::new())
}

pub(crate) fn entrypoints_with_routes(state: HttpState, routes: Router) -> HttpEntrypoints {
    let app = state.app();
    let bots = conversations(app);
    let bot = BotState::new(app.clone(), bots.clone());
    let local_api = bot_local_router(bot.clone());
    let external_api = core_router(app.clone())
        .merge(bot_router(bot))
        .merge(routes);
    let schedules = pontia_schedule::ScheduleService::new(app.control().clone());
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
