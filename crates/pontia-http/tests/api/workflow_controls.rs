use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use pontia_workflow::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord, WorkflowState};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::common::test_app::TestApp;

async fn post(app: &TestApp, uri: &str, key: &str) -> (StatusCode, Value) {
    request(app, "POST", uri, key, Value::Null).await
}

async fn request(
    app: &TestApp,
    method: &str,
    uri: &str,
    key: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = app
        .router()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header(header::AUTHORIZATION, "Bearer test-token")
                .header("Idempotency-Key", key)
                .header(header::CONTENT_TYPE, "application/json")
                .body(if body.is_null() {
                    Body::empty()
                } else {
                    Body::from(body.to_string())
                })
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

async fn patch_definition(app: &TestApp, key: &str, body: Value) -> (StatusCode, Value) {
    request(
        app,
        "PATCH",
        "/local/workflows/wf_control/definition",
        key,
        body,
    )
    .await
}

async fn seed_running_workflow(app: &TestApp) -> WorkflowState {
    let repository = app.workflows.clone();
    repository
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("origin".into()),
                workflow_id: "wf_control".to_string(),
                title: "Controlled workflow".to_string(),
                cwd: app.workspace().path().display().to_string(),
                state: "running".to_string(),
            },
            vec![CreateWorkflowNodeRecord {
                node_id: "node_control".to_string(),
                workflow_id: "wf_control".to_string(),
                node_key: "control".to_string(),
                depends_on: vec![],
                step_index: 0,
                phase: "Build".to_string(),
                title: "Worker".to_string(),
                instructions: "Work".to_string(),
                execution_profile_id: Some("writer".to_string()),
            }],
        )
        .await
        .expect("seed workflow");
    repository
}

#[tokio::test]
async fn external_workflow_pause_and_resume_are_persisted_and_idempotent() {
    let app = TestApp::new().await;
    seed_running_workflow(&app).await;

    let (pause_status, pause) =
        post(&app, "/api/v1/workflows/wf_control/pause", "pause-once").await;
    assert_eq!(pause_status, StatusCode::OK, "{pause}");
    assert_eq!(pause["data"]["workflow"]["state"], "paused");
    assert_eq!(pause["data"]["control"]["interrupt_requested"], false);

    let (retry_status, retry) =
        post(&app, "/api/v1/workflows/wf_control/pause", "pause-once").await;
    assert_eq!(retry_status, StatusCode::OK, "{retry}");
    assert_eq!(retry["data"], pause["data"]);

    let (resume_status, resume) =
        post(&app, "/api/v1/workflows/wf_control/resume", "resume-once").await;
    assert_eq!(resume_status, StatusCode::OK, "{resume}");
    assert_eq!(resume["data"]["workflow"]["state"], "running");
    assert_eq!(resume["data"]["control"]["continue_sent"], false);
}

#[tokio::test]
async fn rapid_resume_delivers_continue_to_the_client_after_its_interrupt_fact() {
    let app = TestApp::new().await;
    let (peer, mut requests) = super::workflow_block::seed_running_workflow(&app).await;
    let client = tokio::spawn(async move {
        while let Some(request) = requests.recv().await {
            match request.method.as_str() {
                "history.read" => peer
                    .reply_error(request.id, -32601, "unsupported")
                    .await
                    .unwrap(),
                "interrupt" => peer
                    .reply(request.id, json!({"accepted": true}))
                    .await
                    .unwrap(),
                "submit" => {
                    peer.reply(request.id, json!({"accepted": true}))
                        .await
                        .unwrap();
                    return request.params["input"].clone();
                }
                method => panic!("unexpected Pi request {method}"),
            }
        }
        panic!("Pi disconnected before continuation")
    });
    let report = |kind: &str, turn: Option<String>| {
        crate::common::reporting::report_fact_result(
            app.state.clone(),
            json!({"session_id":"sess_http_node","turn_id":turn,"type":kind,
            "data":{"runtime_id":"rtinst_http_node"}}),
        )
    };
    let turn = report("turn.started", None).await.unwrap().turn_id.unwrap();
    let (status, pause) = post(&app, "/api/v1/workflows/wf_http_node/pause", "pause").await;
    assert_eq!(status, StatusCode::OK, "{pause}");
    assert_eq!(pause["data"]["control"]["interrupt_requested"], true);
    let (status, resume) = post(&app, "/api/v1/workflows/wf_http_node/resume", "resume").await;
    assert_eq!(status, StatusCode::OK, "{resume}");
    assert_eq!(resume["data"]["control"]["continue_sent"], false);
    report("turn.interrupted", Some(turn)).await.unwrap();
    pontia_workflow::WorkflowRuntime::new(app.workflows.clone(), app.state.control())
        .reconcile("wf_http_node")
        .await
        .unwrap();
    let input = tokio::time::timeout(std::time::Duration::from_secs(5), client)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(input, "continue");
}

#[tokio::test]
async fn external_workflow_controls_reject_invalid_source_states() {
    let app = TestApp::new().await;
    seed_running_workflow(&app).await;

    let (status, body) = post(
        &app,
        "/api/v1/workflows/wf_control/resume",
        "resume-running",
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "state_conflict");
}

#[tokio::test]
async fn external_workflow_cancel_is_persisted_and_idempotent() {
    let app = TestApp::new().await;
    seed_running_workflow(&app).await;

    let (status, body) = post(&app, "/api/v1/workflows/wf_control/cancel", "cancel-once").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["workflow"]["workflow_id"], "wf_control");
    assert_eq!(body["data"]["workflow"]["state"], "cancelled");
    assert_eq!(
        body["data"]["control"]["exit_requested_session_ids"],
        json!([])
    );

    let (retry_status, retry) =
        post(&app, "/api/v1/workflows/wf_control/cancel", "cancel-once").await;
    assert_eq!(retry_status, StatusCode::OK, "{retry}");
    assert_eq!(retry["data"], body["data"]);
    let state: String =
        sqlx::query_scalar("SELECT state FROM workflows WHERE workflow_id='wf_control'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(state, "cancelled");
}

#[tokio::test]
async fn external_workflow_cancel_rejects_a_completed_workflow() {
    let app = TestApp::new().await;
    seed_running_workflow(&app).await;
    sqlx::query("UPDATE workflows SET state='completed', completed_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE workflow_id='wf_control'")
        .execute(&app.db)
        .await
        .unwrap();

    let (status, body) = post(
        &app,
        "/api/v1/workflows/wf_control/cancel",
        "cancel-completed",
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "state_conflict");
}

#[tokio::test]
async fn external_workflow_definition_edit_applies_operations_and_is_idempotent() {
    let app = TestApp::new().await;
    let repository = seed_running_workflow(&app).await;
    repository.pause_workflow("wf_control").await.unwrap();
    let operations = json!({
        "expected_revision": 1,
        "update_nodes": [{
            "id": "control",
            "title": "Revised worker"
        }],
        "add_nodes": [{
            "id": "review",
            "phase": "Review",
            "title": "Review",
            "instructions": "Review the work.",
            "execution_profile_id": "reviewer",
            "depends_on": ["control"]
        }]
    });

    let (status, body) = patch_definition(&app, "edit-once", operations.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["workflow"]["state"], "paused");
    assert_eq!(body["data"]["workflow"]["definition_revision"], 2);
    assert_eq!(body["data"]["changes"]["updated"], json!(["control"]));
    assert_eq!(body["data"]["changes"]["added"], json!(["review"]));

    let (retry_status, retry) = patch_definition(&app, "edit-once", operations).await;
    assert_eq!(retry_status, StatusCode::OK, "{retry}");
    assert_eq!(retry["data"], body["data"]);
    let nodes = repository.list_nodes("wf_control").await.unwrap();
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0].title, "Revised worker");
    assert_eq!(nodes[1].node_key, "review");
}

#[tokio::test]
async fn external_workflow_definition_edit_maps_contract_errors() {
    let app = TestApp::new().await;
    let repository = seed_running_workflow(&app).await;

    let (status, body) = patch_definition(
        &app,
        "edit-running",
        json!({"expected_revision": 1, "remove_nodes": ["control"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "state_conflict");

    repository.pause_workflow("wf_control").await.unwrap();
    let (status, body) = patch_definition(
        &app,
        "edit-stale",
        json!({"expected_revision": 2, "remove_nodes": ["control"]}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "revision_conflict");
    assert_eq!(body["meta"]["current_revision"], 1);

    let (status, body) = patch_definition(
        &app,
        "edit-invalid",
        json!({"expected_revision": 1, "add_nodes": [{
            "id": "cycle",
            "phase": "Build",
            "title": "Cycle",
            "instructions": "Cycle.",
            "execution_profile_id": "writer",
            "depends_on": ["missing"]
        }]}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["code"], "invalid_request");

    let (status, body) = patch_definition(
        &app,
        "edit-missing",
        json!({"expected_revision": 1, "remove_nodes": ["missing"]}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], "not_found");
}

#[tokio::test]
async fn workflow_context_with_a_bound_session_can_be_read_while_a_writer_is_active() {
    let app = TestApp::new().await;
    let repo = seed_running_workflow(&app).await;
    sqlx::query(
        "INSERT INTO sessions(session_id,client_type,state) VALUES ('reader-session','pi','idle')",
    )
    .execute(&app.db)
    .await
    .unwrap();
    repo.bind_node_session("node_control", "reader-session")
        .await
        .unwrap();
    let writer = app.db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let response = app
        .router()
        .oneshot(
            Request::get("/api/v1/workflows/wf_control/context")
                .header(header::AUTHORIZATION, "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        body["data"]["context"]["workflow"]["nodes"][0]["session_state"],
        "idle"
    );
    writer.rollback().await.unwrap();
}

#[tokio::test]
async fn blocked_workflow_interrupts_its_sibling_and_continues_it_after_the_last_reply() {
    use pontia_workflow::{WorkflowControlService, WorkflowRuntime};
    let app = TestApp::new().await;
    let (peer, mut requests) = super::workflow_block::seed_running_workflow(&app).await;
    let client = tokio::spawn(async move {
        while let Some(request) = requests.recv().await {
            match request.method.as_str() {
                "history.read" => peer
                    .reply_error(request.id, -32601, "unsupported")
                    .await
                    .unwrap(),
                "interrupt" => peer
                    .reply(request.id, json!({"accepted":true}))
                    .await
                    .unwrap(),
                "submit" => {
                    peer.reply(request.id, json!({"accepted":true}))
                        .await
                        .unwrap();
                    return request.params["input"].clone();
                }
                method => panic!("unexpected Pi request {method}"),
            }
        }
        panic!("Pi disconnected before receiving the continuation")
    });
    let report = |kind: &str, turn: Option<String>| {
        crate::common::reporting::report_fact_result(
            app.state.clone(),
            json!({"session_id":"sess_http_node", "turn_id":turn, "type":kind, "data":{"runtime_id":"rtinst_http_node"}}),
        )
    };
    let turn = report("turn.started", None).await.unwrap().turn_id.unwrap();
    let workflow = "wf_http_node";
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state) VALUES ('one','pi','idle'),('two','pi','idle');
        INSERT INTO workflow_nodes(node_id, workflow_id, node_key, depends_on, step_index, phase, title, instructions, session_id, blocked_reason, activating) VALUES
        ('a','wf_http_node','a','[]',1,'Build','A','A','one','need A',0),
        ('b','wf_http_node','b','[]',2,'Build','B','B',NULL,NULL,1);
        INSERT INTO events(event_id,session_id,source,client_type,event_type,occurred_at) VALUES ('done','one','agent_client','pi','turn.completed','2026-01-01');")
        .execute(&app.db).await.unwrap();
    let runtime = WorkflowRuntime::new(app.workflows.clone(), app.state.control());
    let state = || async {
        app.workflows
            .get_workflow(workflow)
            .await
            .unwrap()
            .unwrap()
            .state
    };
    runtime.reconcile(workflow).await.unwrap();
    assert_eq!(state().await, "running");
    app.workflows
        .finish_node_activation("b", "two")
        .await
        .unwrap();
    sqlx::query("UPDATE workflow_nodes SET blocked_reason='need B' WHERE node_id='b'")
        .execute(&app.db)
        .await
        .unwrap();
    runtime.reconcile(workflow).await.unwrap();
    assert_eq!(state().await, "blocked");
    assert_eq!(
        app.workflows
            .get_node("node_http_node")
            .await
            .unwrap()
            .unwrap()
            .pause_turn_id,
        Some(turn.clone())
    );
    report("turn.interrupted", Some(turn)).await.unwrap();
    let service = WorkflowControlService::new(app.workflows.clone(), app.state.control());
    assert!(
        service
            .send_to_node(workflow, "current", "wrong node")
            .await
            .is_err()
    );
    service
        .send_to_node(workflow, "a", "answer A")
        .await
        .unwrap();
    assert_eq!(state().await, "blocked");
    assert!(service.resume(workflow).await.is_err());
    service
        .send_to_node(workflow, "b", "answer B")
        .await
        .unwrap();
    assert_eq!(state().await, "running");
    let continued = tokio::time::timeout(std::time::Duration::from_secs(5), client)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(continued, "continue");
}
