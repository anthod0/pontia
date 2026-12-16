use std::net::SocketAddr;

use axum::{
    Router,
    extract::{ConnectInfo, Request},
    http::StatusCode,
    middleware::{self, Next},
    response::Response,
};

use crate::api::ApiError;

pub(crate) async fn require_loopback(request: Request, next: Next) -> Result<Response, ApiError> {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .copied();
    if peer.is_some_and(|ConnectInfo(peer)| peer.ip().to_canonical().is_loopback()) {
        Ok(next.run(request).await)
    } else {
        Err(ApiError::custom(
            StatusCode::FORBIDDEN,
            "forbidden",
            "This endpoint is only accessible from loopback",
        ))
    }
}

pub fn local_router(routes: Router) -> Router {
    Router::new().nest(
        "/local",
        routes.layer(middleware::from_fn(require_loopback)),
    )
}
