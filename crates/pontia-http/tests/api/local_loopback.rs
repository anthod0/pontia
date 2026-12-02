use std::time::Duration;

use axum::{Router, body::Body, extract::Request, http::StatusCode, routing::get};
use pontia_http::{local_router, serve_with_shutdown_timeout};
use tokio::{net::TcpListener, sync::oneshot};
use tower::ServiceExt;

use crate::common::http::{with_default_loopback, with_peer};

fn router() -> Router {
    local_router(Router::new().route("/probe", get(|| async { StatusCode::NO_CONTENT })))
}

fn request() -> Request {
    Request::get("/local/probe")
        .header("forwarded", "for=127.0.0.1")
        .header("x-forwarded-for", "::1")
        .header("x-real-ip", "127.0.0.1")
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn missing_peer_is_forbidden() {
    let response = router().oneshot(request()).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn only_loopback_peers_are_allowed_regardless_of_forwarding_headers() {
    let router = with_default_loopback(router());
    for (peer, expected) in [
        ("192.168.1.1:0", StatusCode::FORBIDDEN),
        ("[2001:db8::1]:0", StatusCode::FORBIDDEN),
        ("[::ffff:192.168.1.1]:0", StatusCode::FORBIDDEN),
        ("127.0.0.1:0", StatusCode::NO_CONTENT),
        ("[::1]:0", StatusCode::NO_CONTENT),
        ("[::ffff:127.0.0.1]:0", StatusCode::NO_CONTENT),
    ] {
        let response = router
            .clone()
            .oneshot(with_peer(request(), peer.parse().unwrap()))
            .await
            .unwrap();
        assert_eq!(response.status(), expected, "{peer}");
    }
}

#[tokio::test]
async fn tcp_server_supplies_loopback_peer() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel();
    let server = tokio::spawn(serve_with_shutdown_timeout(
        listener,
        router(),
        async {
            stopped.await.unwrap();
        },
        Duration::from_secs(1),
    ));

    let response = reqwest::get(format!("http://{addr}/local/probe"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    stop.send(()).unwrap();
    server.await.unwrap().unwrap();
}
