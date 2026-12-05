use crate::{
    common::test_app::TestApp,
    support::http::{get_json, json_response},
};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

#[tokio::test]
async fn authenticated_changes_persist_and_notify_the_dashboard() {
    let app = TestApp::new().await;
    let router = pontia_http::core_router(app.state.clone());
    let path = "/api/v1/system/settings";
    let patch = |body: Value| {
        Request::patch(path)
            .header("authorization", "Bearer test-token")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let response = router
        .clone()
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        get_json(app.state.clone(), path).await,
        (StatusCode::OK, json!({"cowork":{"enabled":true}}))
    );
    for empty in [json!({}), json!({"cowork":{}})] {
        assert_eq!(
            router.clone().oneshot(patch(empty)).await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
    }
    let stream = pontia_http::dashboard_events_router(app.state.clone(), app.workflows.clone())
        .oneshot(
            Request::get("/api/v1/dashboard/events/stream")
                .header("authorization", "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let mut stream = stream.into_body();
    let disabled = json!({"cowork":{"enabled":false}});
    let response = router
        .clone()
        .oneshot(patch(disabled.clone()))
        .await
        .unwrap();
    assert_eq!(
        json_response(response).await,
        (StatusCode::OK, disabled.clone())
    );
    let frame = tokio::time::timeout(std::time::Duration::from_secs(3), stream.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    let data = std::str::from_utf8(&frame)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(data).unwrap(),
        json!({"kind":"system_settings_changed"})
    );
    let vars = std::collections::HashMap::from([(
        "PONTIA_HOME".into(),
        app.pontia_home().path().display().to_string(),
    )]);
    assert!(
        !pontia_config::AppConfig::from_vars(&vars)
            .unwrap()
            .cowork
            .enabled
    );
    std::fs::write(app.pontia_home().path().join("config.toml"), "[").unwrap();
    assert_eq!(
        router
            .clone()
            .oneshot(patch(json!({"cowork":{"enabled":true}})))
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        get_json(app.state.clone(), path).await,
        (StatusCode::OK, disabled)
    );
}
