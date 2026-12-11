use super::{
    common::test_app::TestApp,
    support::http::{TOKEN, get_json, json_response, post_json},
};
use axum::{
    body::Body,
    http::{Method, Request, StatusCode},
};
use serde_json::json;
use tower::ServiceExt;

#[tokio::test]
async fn registered_bot_instructions_require_device_authentication() {
    let app = TestApp::new().await;
    let (_, body) = post_json(
        app.state.clone(),
        "/api/v1/bots",
        json!({"name":"Atlas","client_type":"pi","client_key":"default","model":"test"}),
    )
    .await;
    let bot_id = body["data"]["bot"]["bot_id"].as_str().unwrap();
    let path = format!("/api/v1/bots/{bot_id}/instructions");
    let router = crate::common::http::router(app.state.clone());
    for method in [Method::GET, Method::PUT] {
        let request = Request::builder()
            .method(method)
            .uri(&path)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            router.clone().oneshot(request).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }
    for (uri, payload, expected) in [
        (
            "/api/v1/bots/missing/instructions",
            json!({"content":"hello"}),
            StatusCode::NOT_FOUND,
        ),
        (
            &path,
            json!({"path":"other","content":"hello"}),
            StatusCode::BAD_REQUEST,
        ),
        (&path, json!({"content":"# 指令\n"}), StatusCode::OK),
    ] {
        let request = Request::put(uri)
            .header("Authorization", format!("Bearer {TOKEN}"))
            .header("Content-Type", "application/json")
            .body(Body::from(payload.to_string()))
            .unwrap();
        let (status, body) = json_response(router.clone().oneshot(request).await.unwrap()).await;
        assert_eq!(status, expected, "{body}");
    }
    let (status, body) = get_json(app.state.clone(), &path).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"], json!({"content":"# 指令\n"}));
}
