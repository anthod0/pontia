use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use pontia_workflow::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::common::test_app::TestApp;

async fn next_event(body: &mut axum::body::Body) -> Value {
    let frame = tokio::time::timeout(std::time::Duration::from_secs(3), body.frame())
        .await
        .expect("dashboard event timeout")
        .expect("dashboard stream ended")
        .expect("dashboard frame")
        .into_data()
        .expect("dashboard data frame");
    let frame = std::str::from_utf8(&frame).expect("UTF-8 event");
    let data = frame
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .expect("event data");
    serde_json::from_str(data).expect("JSON event")
}

#[tokio::test]
async fn dashboard_stream_notifies_workflow_and_node_changes() {
    let app = TestApp::new().await;
    let response = pontia_http::dashboard_events_router(app.state.clone(), app.workflows.clone())
        .oneshot(
            Request::get("/api/v1/dashboard/events/stream")
                .header("authorization", "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let mut body = response.into_body();

    app.workflows
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("origin".into()),
                workflow_id: "wf_stream".into(),
                title: "Stream workflow".into(),
                cwd: app.workspace().path().display().to_string(),
                state: "running".into(),
            },
            vec![CreateWorkflowNodeRecord {
                node_id: "node_stream".into(),
                workflow_id: "wf_stream".into(),
                node_key: "build".into(),
                depends_on: vec![],
                step_index: 0,
                phase: "Build".into(),
                title: "Build".into(),
                instructions: "Build it".into(),
                execution_profile_id: None,
            }],
        )
        .await
        .expect("create workflow");
    assert_eq!(
        next_event(&mut body).await,
        json!({"kind":"workflow_changed", "workflow_id":"wf_stream"})
    );

    app.workflows
        .bind_node_session("node_stream", "agent_session")
        .await
        .expect("bind Agent Node Session");
    assert_eq!(
        next_event(&mut body).await,
        json!({"kind":"workflow_changed", "workflow_id":"wf_stream"})
    );

    app.workflows
        .pause_workflow("wf_stream")
        .await
        .expect("pause workflow");
    assert_eq!(
        next_event(&mut body).await,
        json!({"kind":"workflow_changed", "workflow_id":"wf_stream"})
    );
}
