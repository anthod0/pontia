use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use pontia_application::AppState;
use serde_json::json;
use tower::ServiceExt;

#[tokio::test]
async fn transient_changes_use_the_dashboard_stream_without_persisting_execution_facts() {
    let root = tempfile::tempdir().unwrap();
    let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
        .await
        .unwrap();
    pontia_storage_sqlite::run_migrations(&pool).await.unwrap();
    let app = AppState::builder(
        pontia_agent_control::AgentControl::builder(pool, root.path().into()).build(),
    )
    .external_api_token(Some("test".into()))
    .build();
    let workflows = pontia_workflow::WorkflowState::new(app.db(), app.control())
        .await
        .unwrap();
    let response = pontia_http::dashboard_events_router(app.clone(), workflows)
        .oneshot(
            Request::builder()
                .uri("/api/v1/dashboard/events/stream")
                .header("authorization", "Bearer test")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    app.control()
        .event_ingest_service()
        .history_changed("session");
    let broker = app.control().agent_events();
    check_frame(
        &mut body,
        json!({"kind":"history_changed","session_id":"session"}),
    )
    .await;
    broker.session_state_changed("session", pontia_agent_control::SessionStateScope::Queue);
    check_frame(
        &mut body,
        json!({"kind":"session_state_changed","session_id":"session","scope":"queue"}),
    )
    .await;
    broker.client_health_changed("opencode");
    check_frame(
        &mut body,
        json!({"kind":"client_health_changed","client_type":"opencode"}),
    )
    .await;
    for _ in 0..2048 {
        broker.client_health_changed("opencode");
    }
    check_frame(&mut body, json!({"kind":"session_state_resync"})).await;
    let events: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM events")
        .fetch_one(&app.db())
        .await
        .unwrap();
    assert_eq!(events, 0);
}

async fn check_frame(body: &mut Body, expected: serde_json::Value) {
    let frame = tokio::time::timeout(std::time::Duration::from_secs(3), body.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    let frame = std::str::from_utf8(&frame).unwrap();
    let data = frame
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(data).unwrap(),
        expected
    );
    assert!(!frame.lines().any(|line| line.starts_with("id:")));
}
