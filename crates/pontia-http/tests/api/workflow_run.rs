use std::fs;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::common::test_app::TestApp;

async fn post_run(app: &TestApp, body: Value) -> (StatusCode, Value) {
    let response = app
        .router()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/workflows")
                .header(header::AUTHORIZATION, "Bearer test-token")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .expect("request"),
        )
        .await
        .expect("response");
    let status = response.status();
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (
        status,
        serde_json::from_slice(&body).expect("JSON response"),
    )
}

#[tokio::test]
async fn workflow_run_rejects_unsupported_node_types_before_creation() {
    let app = TestApp::new().await;

    let (status, body) = post_run(
        &app,
        json!({
            "session_id":"sess_http_submit", "runtime_id":"rtinst_http_submit", "workflow_id": "wf_unsupported_type",
            "title": "Unsupported node",
            "cwd": app.workspace().path().display().to_string(),
            "nodes": [{
                "type": "control",
                "phase": "Control",
                "title": "Sequence",
                "instructions": "Run children.",
                "inputs": [],
                "output": "result.md",
                "execution_profile_id": "writer"
            }]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_request");
    assert!(
        body["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("unknown field"))
    );
    assert!(
        app.workflows
            .clone()
            .get_workflow("wf_unsupported_type")
            .await
            .expect("load workflow")
            .is_none()
    );
}

#[tokio::test]
async fn workflow_run_rejects_duplicate_output_owners_with_an_actionable_error() {
    let app = TestApp::new().await;

    let (status, body) = post_run(
        &app,
        json!({
            "session_id":"sess_http_submit", "runtime_id":"rtinst_http_submit", "workflow_id": "wf_duplicate_outputs",
            "title": "Duplicate outputs",
            "cwd": app.workspace().path().display().to_string(),
            "nodes": [
                {
                    "phase": "Build",
                    "title": "First writer",
                    "instructions": "Write the first result.",
                    "inputs": [],
                    "output": "result.md",
                    "execution_profile_id": "writer"
                },
                {
                    "phase": "Review",
                    "title": "Second writer",
                    "instructions": "Write the second result.",
                    "inputs": ["result.md"],
                    "output": "result.md",
                    "execution_profile_id": "writer"
                }
            ]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let message = body["error"]["message"].as_str().expect("error message");
    assert!(
        message.contains("Second writer output result.md"),
        "{message}"
    );
    assert!(message.contains("First writer"), "{message}");
    assert!(message.contains("unique output name"), "{message}");
}

#[tokio::test]
async fn workflow_run_creates_and_starts_a_linear_agent_workflow() {
    let app = TestApp::new().await;
    let _peer = super::workflow_submission::seed_running_workflow(&app).await;
    app.state
        .control()
        .agent_profiles()
        .create(
            serde_json::from_value(json!({"profile_id": "writer", "name": "Writer",
            "client_type": "codex", "client_key": "default", "model": "writer-model"}))
            .unwrap(),
            None,
        )
        .await
        .unwrap();
    let cwd = app.workspace().path().display().to_string();

    let (status, body) = post_run(
        &app,
        json!({
            "session_id":"sess_http_submit", "runtime_id":"rtinst_http_submit", "workflow_id": "wf_http_run",
            "title": "HTTP Workflow run",
            "cwd": cwd,
            "handoffs": [{"name": "requirements.md", "content": "Build it.\n"}],
            "nodes": [
                {
                    "phase": "  Discovery  ",
                    "title": "Research",
                    "instructions": "Research the implementation.",
                    "inputs": ["requirements.md"],
                    "output": "research.md",
                    "execution_profile_id": "writer",
                },
                {
                    "phase": "Delivery",
                    "title": "Implement",
                    "instructions": "Implement the feature.",
                    "inputs": ["research.md"],
                    "output": "result.md",
                    "execution_profile_id": "writer",
                },
                {
                    "phase": "Discovery",
                    "title": "Review",
                    "instructions": "Review the result.",
                    "inputs": ["result.md"],
                    "output": "review.md",
                    "execution_profile_id": "writer",
                }
            ]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["workflow_id"], "wf_http_run");
    assert_eq!(body["meta"], json!({}));
    assert_eq!(body["error"], Value::Null);
    assert!(body["data"]["node_id"].as_str().is_some());
    assert!(body["data"]["session_id"].as_str().is_some());

    let repository = app.workflows.clone();
    let workflow = repository
        .get_workflow("wf_http_run")
        .await
        .expect("load workflow")
        .expect("workflow exists");
    assert_eq!(workflow.state, "running");
    let nodes = repository
        .list_nodes("wf_http_run")
        .await
        .expect("list nodes");
    assert_eq!(nodes.len(), 3);
    assert_eq!(nodes[0].step_index, 0);
    assert_eq!(nodes[0].phase, "Discovery");
    assert_eq!(nodes[1].phase, "Delivery");
    assert_eq!(nodes[2].phase, "Discovery");
    assert_eq!(nodes[1].step_index, 1);
    assert_eq!(nodes[2].step_index, 2);
    assert_eq!(
        nodes[0].session_id.as_deref(),
        body["data"]["session_id"].as_str()
    );
    let workflow_dir = app.pontia_home().path().join("workflows/wf_http_run");
    assert_eq!(
        fs::read_to_string(workflow_dir.join("handoff/requirements.md"))
            .expect("read initial handoff"),
        "Build it.\n"
    );
    assert_eq!(workflow.initiator_session_id, "sess_http_submit");
}

#[tokio::test]
async fn workflow_run_requires_a_valid_phase() {
    for (workflow_id, phase, expected_message) in [
        ("wf_empty_phase", "", "Agent Node phase must not be empty"),
        (
            "wf_blank_phase",
            "   ",
            "Agent Node phase must not be empty",
        ),
        (
            "wf_long_phase",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "Agent Node phase must be at most 80 characters",
        ),
    ] {
        let app = TestApp::new().await;
        let (status, body) = post_run(
            &app,
            json!({
                "session_id":"sess_http_submit", "runtime_id":"rtinst_http_submit", "workflow_id": workflow_id,
                "title": "Invalid phase",
                "cwd": app.workspace().path().display().to_string(),
                "nodes": [{
                    "phase": phase,
                    "title": "Worker",
                    "instructions": "Do the work.",
                    "inputs": [],
                    "output": "result.md",
                    "execution_profile_id": "writer",
                }]
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(
            body["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains(expected_message)),
            "{body}"
        );
    }
}

#[tokio::test]
async fn workflow_run_rejects_a_missing_phase_during_json_decoding() {
    let app = TestApp::new().await;
    let (status, body) = post_run(
        &app,
        json!({
            "session_id":"sess_http_submit", "runtime_id":"rtinst_http_submit", "workflow_id": "wf_missing_phase",
            "title": "Missing phase",
            "cwd": app.workspace().path().display().to_string(),
            "nodes": [{
                "title": "Worker",
                "instructions": "Do the work.",
                "inputs": [],
                "output": "result.md",
                "execution_profile_id": "writer",
            }]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("missing field `phase`")),
        "{body}"
    );
}

#[tokio::test]
async fn workflow_resolves_profile_launch_settings_and_pins_instructions() {
    use pontia_agent_control::SessionInstructionsService;
    use pontia_workflow::SessionCreator;
    let app = TestApp::new().await;
    let profiles = app.state.control().agent_profiles();
    profiles
        .create(
            serde_json::from_value(json!({
                "profile_id":"reviewer", "name":"Reviewer",
                "client_type":"codex", "client_key":"default",
                "model":"review-model", "system_prompt":"Review carefully"
            }))
            .unwrap(),
            None,
        )
        .await
        .unwrap();
    let launch = app
        .state
        .control()
        .resolve_profile("reviewer")
        .await
        .unwrap();
    assert_eq!(launch.client_type, "codex");
    assert_eq!(launch.model.as_deref(), Some("review-model"));
    assert_eq!(launch.metadata, json!({}));
    let _origin = super::workflow_submission::seed_running_workflow(&app).await;
    let (status, body) = post_run(&app, json!({
        "session_id":"sess_http_submit", "runtime_id":"rtinst_http_submit", "workflow_id":"wf_profile", "title":"Review", "cwd":app.workspace().path(),
        "nodes":[{ "phase":"Review", "title":"Reviewer", "instructions":"Review the files",
            "inputs":[], "output":"review.md", "execution_profile_id":"reviewer"}]
    })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let repository = app.workflows.clone();
    let nodes = repository.list_nodes("wf_profile").await.unwrap();
    let session = nodes[0].session_id.as_deref().unwrap();
    let snapshot = SessionInstructionsService::new(app.db.clone())
        .session_instructions(session)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(snapshot["system_prompt"], "Review carefully");
    assert_eq!(
        app.state
            .control()
            .queries()
            .get_session(session)
            .await
            .unwrap()
            .unwrap()
            .client_type,
        "codex"
    );
    profiles.delete("reviewer", None).await.unwrap();
    assert_eq!(
        SessionInstructionsService::new(app.db.clone())
            .session_instructions(session)
            .await
            .unwrap()
            .unwrap(),
        snapshot
    );
    assert!(
        app.state
            .control()
            .resolve_profile("reviewer")
            .await
            .is_err()
    );
    assert!(
        app.state
            .control()
            .resolve_profile("missing")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn workflow_rejects_profiles_without_a_client() {
    use pontia_workflow::SessionCreator;
    let app = TestApp::new().await;
    app.state
        .control()
        .agent_profiles()
        .create(
            serde_json::from_value(json!({
                "profile_id":"instructions-only", "name":"Instructions only",
                "system_prompt":"Keep context"
            }))
            .unwrap(),
            None,
        )
        .await
        .unwrap();
    assert!(matches!(
        app.state
            .control()
            .resolve_profile("instructions-only")
            .await,
        Err(pontia_workflow::Error::InvalidDefinition(_))
    ));
}

#[tokio::test]
async fn workflow_missing_profile_fails_node_activation_with_configuration_error() {
    let app = TestApp::new().await;
    let _origin = super::workflow_submission::seed_running_workflow(&app).await;
    let (status, body) = post_run(&app, json!({
        "session_id":"sess_http_submit", "runtime_id":"rtinst_http_submit", "workflow_id":"wf_missing_profile", "title":"Missing Profile", "cwd":app.workspace().path(),
        "nodes":[{ "phase":"Review", "title":"Reviewer", "instructions":"Review the files",
            "inputs":[], "output":"review.md", "execution_profile_id":"missing"}]
    })).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("agent profile missing not found"),
        "{body}"
    );
    let workflow = pontia_workflow::WorkflowQueryService::new(app.workflows.clone())
        .get_workflow("wf_missing_profile")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(workflow.state, "failed");
    assert_eq!(workflow.nodes.len(), 1);
    let node = &workflow.nodes[0];
    assert_eq!(node.status, pontia_workflow::WorkflowAgentStatus::Failed);
    assert_eq!(node.session_id, None);
    let message = workflow.failure_message.unwrap();
    assert!(
        message.contains(&format!(
            "Session configuration failed for Workflow Agent Node {}:",
            node.node_id
        )),
        "{message}"
    );
    assert!(
        message.contains("agent profile missing not found"),
        "{message}"
    );
}

#[tokio::test]
async fn workflow_rejects_removed_profile_version_field() {
    let app = TestApp::new().await;
    let (status, _) = post_run(&app, json!({
        "workflow_id":"wf_old_profile", "title":"Review", "cwd":app.workspace().path(),
        "nodes":[{ "phase":"Review", "title":"Reviewer", "instructions":"Review",
            "inputs":[], "output":"review.md", "execution_profile_id":"reviewer", "execution_profile_version":"1"}]
    })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn workflow_run_requires_the_current_session_runtime() {
    let app = TestApp::new().await;
    let _origin = super::workflow_submission::seed_running_workflow(&app).await;
    let mut request = json!({"workflow_id":"wf_denied","title":"Denied","cwd":app.workspace().path(),
        "nodes":[{"phase":"Build","title":"Build","instructions":"Work","output":"out.md","execution_profile_id":"writer"}]});
    assert_eq!(
        post_run(&app, request.clone()).await.0,
        StatusCode::BAD_REQUEST
    );
    request["session_id"] = json!("sess_http_submit");
    request["runtime_id"] = json!("stale");
    assert!(post_run(&app, request).await.0.is_client_error());
    assert!(
        !app.pontia_home()
            .path()
            .join("workflows/wf_denied")
            .exists()
    );
}

#[tokio::test]
async fn codex_session_without_a_runtime_id_starts_a_workflow() {
    let mut clients = crate::common::clients::clients();
    let mut codex = pontia_client_codex::registration();
    codex.session = pontia_agent_control::client_contract::test_registration().session;
    clients.register(codex);
    let mut worker = pontia_agent_control::client_contract::test_registration();
    worker.configuration = pontia_client_codex::registration().configuration;
    clients.register(worker);
    let app = TestApp::builder().clients(clients).build().await;
    sqlx::query("INSERT INTO sessions(session_id, client_type, state) VALUES ('codex-origin','codex','busy')")
        .execute(&app.db).await.unwrap();
    app.state.control().agent_profiles().create(serde_json::from_value(json!({
        "profile_id":"writer", "name":"Writer", "client_type":"generic", "client_key":"default","model":"writer-model"
    })).unwrap(), None).await.unwrap();
    let (status, data) = post_run(&app, json!({"session_id":"codex-origin","workflow_id":"wf_codex","title":"Build","cwd":app.workspace().path(),
        "nodes":[{"phase":"Build","title":"Build","instructions":"Work","output":"out.md","execution_profile_id":"writer"}]})).await;
    assert_eq!(status, StatusCode::OK, "{data}");
    let row = app
        .workflows
        .get_workflow("wf_codex")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.initiator_session_id, "codex-origin");
    assert_eq!(row.state, "running");
}
