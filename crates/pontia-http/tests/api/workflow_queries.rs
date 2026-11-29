use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use pontia_workflow::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord};
use serde_json::Value;
use tower::ServiceExt;

use crate::common::test_app::TestApp;

fn node(id: &str, step_index: i64, phase: &str, title: &str) -> CreateWorkflowNodeRecord {
    CreateWorkflowNodeRecord {
        node_id: id.to_string(),
        workflow_id: "wf_observe".to_string(),
        node_key: id.to_string(),
        depends_on: if step_index > 0 {
            vec!["node_a".to_string()]
        } else {
            vec![]
        },
        step_index,
        phase: phase.to_string(),
        title: title.to_string(),
        instructions: "Observe it".to_string(),
        execution_profile_id: None,
    }
}

async fn get(app: &TestApp, uri: &str) -> (StatusCode, Value) {
    let response = app
        .router()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(header::AUTHORIZATION, "Bearer test-token")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).expect("JSON response"),
    )
}

#[tokio::test]
async fn external_workflow_context_returns_active_node_details() {
    let app = TestApp::new().await;
    let mut current = node("node_context", 0, "Build", "Implement");
    current.instructions = "Implement the requested change.".to_string();
    current.execution_profile_id = Some("writer".to_string());
    app.workflows
        .clone()
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: "origin".into(),
                workflow_id: "wf_observe".to_string(),
                title: "Context workflow".to_string(),
                cwd: app.workspace().path().display().to_string(),
                state: "running".to_string(),
            },
            vec![current],
        )
        .await
        .expect("create workflow");
    app.workflows
        .bind_node_session("node_context", "session_context")
        .await
        .expect("bind node session");
    let (status, body) = get(&app, "/api/v1/workflows/wf_observe/context").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let context = &body["data"]["context"];
    assert_eq!(context["workflow"]["workflow_id"], "wf_observe");
    assert_eq!(context["workflow"]["initiator_session_id"], "origin");
    assert_eq!(
        context["active_nodes"][0]["instructions"],
        "Implement the requested change."
    );
    assert_eq!(context["active_nodes"][0]["id"], "node_context");
    assert_eq!(context["active_nodes"][0]["node_id"], "node_context");
    assert_eq!(context["workflow"]["active_node_ids"][0], "node_context");
    assert_eq!(context["workflow"]["nodes"][0]["id"], "node_context");
    assert_eq!(
        context["workflow"]["nodes"][0]["instructions"],
        "Implement the requested change."
    );
    assert_eq!(
        context["workflow"]["nodes"][0]["execution_profile_id"],
        "writer"
    );
    assert_eq!(
        context["workflow"]["nodes"][0]["depends_on"],
        serde_json::json!([])
    );
}

#[tokio::test]
async fn failed_workflow_context_identifies_the_failed_and_cancelled_nodes() {
    let app = TestApp::new().await;
    let mut second = node("node_b", 1, "Build", "Second branch");
    second.depends_on.clear();
    app.workflows
        .clone()
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: "origin".into(),
                workflow_id: "wf_observe".into(),
                title: "Failed workflow".into(),
                cwd: app.workspace().path().display().to_string(),
                state: "running".into(),
            },
            vec![node("node_a", 0, "Build", "First branch"), second],
        )
        .await
        .expect("create workflow");
    sqlx::query(
        "INSERT INTO sessions(session_id, client_type, state, application_id) VALUES
         ('session_a', 'generic', 'busy', 'workflow'),
         ('session_b', 'generic', 'busy', 'workflow')",
    )
    .execute(&app.db)
    .await
    .expect("create sessions");
    app.workflows
        .bind_node_session("node_a", "session_a")
        .await
        .expect("bind first node");
    app.workflows
        .bind_node_session("node_b", "session_b")
        .await
        .expect("bind second node");
    app.workflows
        .fail_unfinished_workflow_node("wf_observe", "node_a", "first branch failed")
        .await
        .expect("fail workflow");

    let (status, body) = get(&app, "/api/v1/workflows/wf_observe/context").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let context = &body["data"]["context"];
    assert_eq!(
        context["workflow"]["active_node_ids"],
        serde_json::json!(["node_a"])
    );
    assert_eq!(context["active_nodes"][0]["id"], "node_a");
    assert_eq!(context["active_nodes"][0]["status"], "failed");
    assert_eq!(context["workflow"]["nodes"][0]["status"], "failed");
    assert_eq!(
        context["workflow"]["nodes"][0]["failure_message"],
        "first branch failed"
    );
    assert_eq!(context["workflow"]["nodes"][1]["status"], "cancelled");
}

#[tokio::test]
async fn invalid_legacy_phase_returns_a_context_conflict() {
    let app = TestApp::new().await;
    app.workflows
        .clone()
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: "origin".into(),
                workflow_id: "wf_observe".to_string(),
                title: "Legacy workflow".to_string(),
                cwd: app.workspace().path().display().to_string(),
                state: "pending".to_string(),
            },
            vec![node("node_a", 0, "", "Legacy")],
        )
        .await
        .expect("create legacy workflow");

    let (status, body) = get(&app, "/api/v1/workflows/wf_observe/context").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "state_conflict");
}
