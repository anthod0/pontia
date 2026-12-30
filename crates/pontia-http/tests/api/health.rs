use crate::common::http;
use crate::common::test_app::TestApp;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use tower::ServiceExt;

use pontia_application::AppState;

async fn test_state() -> (AppState, tempfile::TempDir) {
    TestApp::builder()
        .database_name("health.db")
        .external_api_token(Some("test-token".into()))
        .build_state()
        .await
}

#[tokio::test]
async fn healthz_returns_ok_json() {
    let (state, _pontia_home) = test_state().await;
    let response = http::router(state)
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::OK);

    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json body");

    assert_eq!(json, serde_json::json!({ "status": "ok" }));
}

#[tokio::test]
async fn obsolete_http_endpoints_are_removed() {
    let app = TestApp::new().await;
    for (method, path) in [
        ("POST", "/internal/v1/events"),
        ("POST", "/internal/v1/workflows"),
        ("POST", "/internal/v1/workflow/submissions"),
        ("POST", "/internal/v1/workflow/patches/request"),
        ("POST", "/internal/v1/workflow/patches/apply"),
        ("POST", "/internal/v1/workflow/patches/block"),
        ("GET", "/external/v1/auth/validate"),
        ("GET", "/external/v1/sessions"),
        ("POST", "/external/v1/sessions"),
        ("GET", "/external/v1/workflows"),
        ("GET", "/external/v1/dashboard/events/stream"),
        ("GET", "/external/v1/sessions/session/live-output/stream"),
        ("POST", "/internal/v1/sessions/session/turn-start-failure"),
        (
            "GET",
            "/internal/v1/agent-bindings?client_type=pi&client_session_key=native",
        ),
        (
            "GET",
            "/internal/v1/agent-bindings/current-turn?client_type=pi&client_session_key=native",
        ),
    ] {
        let response = app
            .router()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("authorization", "Bearer test-token")
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{method} {path}");
    }
}

#[tokio::test]
async fn removed_bot_and_schedule_routes_return_not_found_without_authentication() {
    let app = TestApp::new().await;
    let router = app.router();
    for (method, path) in [
        ("POST", "/api/v1/bot/session-messages"),
        ("POST", "/api/v1/bot/chat-history"),
        ("POST", "/api/v1/bot/memory"),
        ("POST", "/api/v1/bot/user"),
        ("POST", "/api/v1/bot/profile"),
        ("POST", "/api/v1/bot/workspace"),
        ("POST", "/api/v1/bot/description"),
        ("POST", "/api/v1/bot/thread/attach"),
        ("POST", "/api/v1/bot/todo"),
        ("POST", "/api/v1/bot/send-to-user"),
        ("POST", "/api/v1/bot/dreaming"),
        ("POST", "/api/v1/bot/helper"),
        ("GET", "/api/v1/local/schedules"),
        ("GET", "/api/v1/local/schedules/id"),
        ("GET", "/api/v1/local/schedules/id/enable"),
        ("GET", "/api/v1/local/schedules/id/disable"),
        ("GET", "/api/v1/local/schedules/id/run"),
        ("GET", "/api/v1/local/schedules/id/runs"),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .body(Body::empty())
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{method} {path}");
    }
}
