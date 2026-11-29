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
        step_index,
        phase: phase.to_string(),
        title: title.to_string(),
        instructions: "Observe it".to_string(),
        inputs: "[]".to_string(),
        output: format!("{id}.md"),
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
async fn external_workflow_context_returns_current_node_instructions_and_handoffs() {
    let app = TestApp::new().await;
    let mut current = node("node_context", 0, "Build", "Implement");
    current.instructions = "Implement the requested change.".to_string();
    current.inputs = r#"["requirements.md"]"#.to_string();
    current.output = "result.md".to_string();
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
    let handoff_dir = app
        .pontia_home()
        .path()
        .join("workflows/wf_observe/handoff");
    std::fs::create_dir_all(&handoff_dir).expect("create handoff directory");
    std::fs::write(handoff_dir.join("requirements.md"), "Build it compactly.\n")
        .expect("write handoff");

    let (status, body) = get(&app, "/api/v1/workflows/wf_observe/context").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let context = &body["data"]["context"];
    assert_eq!(context["workflow"]["workflow_id"], "wf_observe");
    assert_eq!(context["workflow"]["initiator_session_id"], "origin");
    assert_eq!(
        context["current_node"]["instructions"],
        "Implement the requested change."
    );
    assert_eq!(context["current_node"]["output"], "result.md");
    assert_eq!(
        context["current_node"]["inputs"][0],
        serde_json::json!({
            "name": "requirements.md",
            "content": "Build it compactly.\n"
        })
    );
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
