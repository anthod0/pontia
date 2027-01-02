use std::time::Duration;

use axum::{
    Router,
    body::Body,
    extract::Request,
    http::{Method, StatusCode, header},
    routing::get,
};
use http_body_util::BodyExt;
use pontia_http::{local_router, serve_with_shutdown_timeout};
use tokio::{net::TcpListener, sync::oneshot};
use tower::ServiceExt;

use crate::common::{
    http::{with_default_loopback, with_peer},
    test_app::TestApp,
};

const BOT_TOOLS: &[&str] = &[
    "session-messages",
    "chat-history",
    "memory",
    "workspace",
    "update",
    "thread/attach",
    "todo",
    "send-to-user",
    "dreaming",
    "helper",
];

const SCHEDULE_ROUTES: &[(Method, &str)] = &[
    (Method::GET, ""),
    (Method::POST, ""),
    (Method::GET, "/missing"),
    (Method::PATCH, "/missing"),
    (Method::DELETE, "/missing"),
    (Method::POST, "/missing/enable"),
    (Method::POST, "/missing/disable"),
    (Method::POST, "/missing/run"),
    (Method::GET, "/missing/runs"),
];

pub(super) fn local_routes() -> Vec<(Method, String)> {
    let mut routes = vec![
        (Method::POST, "/local/shutdown".into()),
        (Method::POST, "/local/profiles".into()),
        (Method::GET, "/local/triggers".into()),
        (
            Method::POST,
            "/local/triggers/missing/webhook/rotate".into(),
        ),
        (Method::POST, "/local/triggers".into()),
        (Method::GET, "/local/triggers/system-load/snapshot".into()),
        (Method::GET, "/local/triggers/missing".into()),
        (Method::PATCH, "/local/triggers/missing".into()),
        (Method::DELETE, "/local/triggers/missing".into()),
        (Method::POST, "/local/triggers/missing/enable".into()),
        (Method::POST, "/local/triggers/missing/disable".into()),
        (Method::POST, "/local/triggers/missing/transfer".into()),
        (Method::POST, "/local/triggers/missing/test".into()),
        (Method::GET, "/local/triggers/missing/events".into()),
        (Method::GET, "/local/workflows".into()),
        (Method::POST, "/local/workflows".into()),
        (Method::GET, "/local/workflows/missing/context".into()),
        (Method::POST, "/local/workflows/missing/pause".into()),
        (Method::POST, "/local/workflows/missing/resume".into()),
        (Method::POST, "/local/workflows/missing/cancel".into()),
        (Method::PATCH, "/local/workflows/missing/definition".into()),
        (Method::POST, "/local/workflows/block".into()),
    ];
    routes.extend(
        BOT_TOOLS
            .iter()
            .map(|tool| (Method::POST, format!("/local/bot/{tool}"))),
    );
    routes.extend(
        SCHEDULE_ROUTES
            .iter()
            .map(|(method, suffix)| (method.clone(), format!("/local/schedules{suffix}"))),
    );
    routes
}

pub(super) fn removed_routes() -> Vec<(Method, String, StatusCode)> {
    let mut routes = vec![
        (
            Method::GET,
            "/api/v1/memory/user".into(),
            StatusCode::NOT_FOUND,
        ),
        (
            Method::PUT,
            "/api/v1/memory/user".into(),
            StatusCode::NOT_FOUND,
        ),
        (
            Method::POST,
            "/api/v1/shutdown".into(),
            StatusCode::NOT_FOUND,
        ),
        (
            Method::POST,
            "/api/v1/workflows".into(),
            StatusCode::METHOD_NOT_ALLOWED,
        ),
        (
            Method::PATCH,
            "/api/v1/workflows/missing/definition".into(),
            StatusCode::NOT_FOUND,
        ),
        (
            Method::POST,
            "/api/v1/workflow/block".into(),
            StatusCode::NOT_FOUND,
        ),
    ];
    routes.extend(BOT_TOOLS.iter().map(|tool| {
        (
            Method::POST,
            format!("/api/v1/bot/{tool}"),
            StatusCode::NOT_FOUND,
        )
    }));
    routes.extend(SCHEDULE_ROUTES.iter().map(|(method, suffix)| {
        (
            method.clone(),
            format!("/api/v1/local/schedules{suffix}"),
            StatusCode::NOT_FOUND,
        )
    }));
    routes
}

#[tokio::test]
async fn non_loopback_peer_is_forbidden_on_every_local_route() {
    let app = TestApp::new().await;
    let router = app.router();
    let peer = "192.0.2.1:1234".parse().unwrap();
    for (method, path) in local_routes().into_iter().chain([
        (Method::GET, "/api/v1/trigger-secrets".into()),
        (Method::GET, "/api/v1/trigger-secrets/gh".into()),
        (Method::DELETE, "/api/v1/trigger-secrets/gh".into()),
        (Method::POST, "/api/v1/trigger-secrets".into()),
    ]) {
        let request = Request::builder()
            .method(method.clone())
            .uri(&path)
            .body(Body::empty())
            .unwrap();
        let response = router
            .clone()
            .oneshot(with_peer(request, peer))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{method} {path}");
    }
}

#[tokio::test]
async fn former_local_routes_are_unavailable_over_loopback() {
    let app = TestApp::builder()
        .external_api_token(Some("local-secret".into()))
        .build()
        .await;
    let router = app.router();
    let mut routes = removed_routes();
    routes.push((
        Method::POST,
        "/local/bot/user".into(),
        StatusCode::NOT_FOUND,
    ));
    for (method, path, expected) in routes {
        let request = Request::builder()
            .method(method.clone())
            .uri(&path)
            .header(header::AUTHORIZATION, "Bearer local-secret")
            .body(Body::empty())
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), expected, "{method} {path}");
        let body = response.into_body().collect().await.unwrap().to_bytes();
        assert!(
            body.is_empty(),
            "unexpected handler response for {method} {path}"
        );
    }
}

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

#[tokio::test]
async fn remote_status_requires_loopback_and_an_admin_token() {
    let app = TestApp::builder()
        .external_api_token(Some("local-secret".into()))
        .build()
        .await;
    let router = crate::common::http::entrypoints(app.state.clone())
        .local_http()
        .merge(pontia_http::local_admin_router(
            app.state.clone(),
            Router::new().route("/remote/status", get(|| async { StatusCode::OK })),
        ));
    for (peer, token, status) in [
        ("192.0.2.1:1234", "local-secret", StatusCode::FORBIDDEN),
        ("127.0.0.1:1234", "wrong", StatusCode::UNAUTHORIZED),
        ("127.0.0.1:1234", "local-secret", StatusCode::OK),
    ] {
        let request = Request::get("/local/remote/status")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        let response = router
            .clone()
            .oneshot(with_peer(request, peer.parse().unwrap()))
            .await
            .unwrap();
        assert_eq!(response.status(), status);
    }
}
