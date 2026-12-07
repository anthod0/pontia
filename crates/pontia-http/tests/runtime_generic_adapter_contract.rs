use crate::common::http;
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use pontia_agent_control::client_contract::{AgentClientCapabilities, GenericTestClient};
use pontia_application::AppState;
use pontia_workflow::WorkflowControlService;
use pontia_workflow::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord};
use serde_json::{Value, json};
use tower::ServiceExt;

mod common;

use common::{generic_client::GenericClientTestScope, test_app::TestApp};

const TOKEN: &str = "test-token";

async fn test_state(name: &str) -> (AppState, tempfile::TempDir, tempfile::TempDir) {
    let (state, pontia_home) = TestApp::builder()
        .database_name(format!("{name}.db"))
        .external_api_token(Some(TOKEN.to_string()))
        .build_state()
        .await;
    let workspace = common::test_app::registered_workspace(&state).await;
    (state, workspace, pontia_home)
}

async fn post_json(
    state: AppState,
    uri: &str,
    token: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }

    let response = http::router(state)
        .oneshot(builder.body(Body::from(body.to_string())).expect("request"))
        .await
        .expect("response");
    response_json(response).await
}

async fn get_json(state: AppState, uri: &str) -> (StatusCode, Value) {
    let response = http::router(state)
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    response_json(response).await
}

async fn response_json(response: axum::response::Response) -> (StatusCode, Value) {
    let status = response.status();
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let json = serde_json::from_slice(&body).expect("json body");
    (status, json)
}

async fn create_session(state: AppState) -> String {
    let workspace_id = common::test_app::workspace_id(&state).await;
    let (status, body) = post_json(
        state,
        "/api/v1/sessions",
        Some(TOKEN),
        json!({"client_type":"generic","workspace_id":workspace_id}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    body["data"]["session"]["session_id"]
        .as_str()
        .expect("session id")
        .to_string()
}

async fn create_session_with_body(state: AppState, mut body: Value) -> Value {
    if body["workspace"].is_null() {
        body["workspace_id"] = json!(common::test_app::workspace_id(&state).await);
    }
    let (status, body) = post_json(state, "/api/v1/sessions", Some(TOKEN), body).await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    body
}

async fn submit_turn(state: AppState, session_id: &str, input: &str) -> (String, Value) {
    let (status, _body) = post_json(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}/messages"),
        Some(TOKEN),
        json!({"input":input}),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let turn_id = common::wait_for_turn_id(&state, session_id).await;
    let (turn_status, turn_body) = get_json(
        state,
        &format!("/api/v1/sessions/{session_id}/turns/{turn_id}"),
    )
    .await;
    assert_eq!(turn_status, StatusCode::OK);
    (
        turn_id,
        json!({ "data": { "turn": turn_body["data"]["turn"].clone() } }),
    )
}

async fn runtime_id(state: &AppState, session_id: &str) -> String {
    sqlx::query_scalar("SELECT runtime_id FROM session_runtimes WHERE session_id = ?")
        .bind(session_id)
        .fetch_one(&state.db())
        .await
        .expect("runtime instance id")
}

fn runtime_payload(runtime_id: &str, payload: Value) -> Value {
    let mut payload = payload.as_object().expect("payload object").clone();
    payload.insert("runtime_id".to_string(), json!(runtime_id));
    Value::Object(payload)
}

#[tokio::test]
async fn generic_test_client_can_expose_pi_like_capabilities_without_pi_runtime() {
    let _scope = GenericClientTestScope::new()
        .await
        .with_capabilities(pontia_client_pi::CAPABILITIES);
    let (state, _workspace, _pontia_home) =
        test_state("generic_contract_pi_like_capabilities").await;
    let session_id = create_session(state.clone()).await;

    let (status, body) = get_json(state.clone(), &format!("/api/v1/sessions/{session_id}")).await;

    assert_eq!(status, StatusCode::OK);
    let session = &body["data"]["session"];
    assert_eq!(session["client_type"], "generic");
    assert_eq!(session["capabilities"]["interrupt"], true);
    assert_eq!(session["capabilities"]["stream_output"], true);

    let runtime_kind: String =
        sqlx::query_scalar("SELECT role FROM session_runtimes WHERE session_id = ?")
            .bind(&session_id)
            .fetch_one(&state.db())
            .await
            .expect("runtime kind");
    assert_eq!(runtime_kind, "generic_control");
}

#[tokio::test]
async fn capability_model_declares_default_generic_adapter_capabilities() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state("generic_contract_capabilities").await;
    let session_id = create_session(state.clone()).await;

    let (status, body) = get_json(state, &format!("/api/v1/sessions/{session_id}")).await;

    assert_eq!(status, StatusCode::OK);
    let capabilities = &body["data"]["session"]["capabilities"];
    assert_eq!(capabilities["accept_task"], true);
    assert_eq!(capabilities["report_turn_started"], true);
    assert_eq!(capabilities["report_turn_finished"], true);
    assert_eq!(capabilities["interrupt"], false);
    assert_eq!(capabilities["stream_output"], false);
    assert_eq!(capabilities["heartbeat"], false);

    assert!(AgentClientCapabilities::generic_default().accept_task);
}

#[tokio::test]
async fn generic_initial_task_dispatches_in_process() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) =
        test_state("generic_contract_in_process_initial_task").await;

    let body = create_session_with_body(
        state.clone(),
        json!({"client_type":"generic","initial_task":{"input":"boot generic"}}),
    )
    .await;

    let session_id = body["data"]["session"]["session_id"].as_str().unwrap();
    let turn = &body["data"]["initial_turn"];
    let _turn_id = turn["turn_id"].as_str().unwrap();
    assert_eq!(body["data"]["session"]["state"], "idle");
    assert_eq!(turn["state"], "queued");

    for _ in 0..20 {
        if GenericTestClient::recorded_inputs().iter().any(|input| {
            input.session_id == session_id
                && input.dispatch_id.starts_with("dispatch_")
                && input.input == "boot generic"
        }) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("initial generic turn was not dispatched asynchronously");
}

#[tokio::test]
async fn turn_input_handoff_uses_control_plane_assigned_identity() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state("generic_contract_turn_input").await;
    let session_id = create_session(state.clone()).await;

    let (turn_id, body) = submit_turn(state, &session_id, "adapter contract task").await;

    assert_ne!(turn_id, "turn_client_must_be_ignored");
    assert!(turn_id.starts_with("turn_"));
    assert_eq!(body["data"]["turn"]["session_id"], session_id);

    let inputs = GenericTestClient::recorded_inputs();
    assert!(inputs.iter().any(|input| {
        input.session_id == session_id
            && input.dispatch_id.starts_with("dispatch_")
            && input.input == "adapter contract task"
    }));
}

#[tokio::test]
async fn event_source_returns_turn_facts_through_internal_event_api() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state("generic_contract_event_source").await;
    let session_id = create_session(state.clone()).await;
    let (turn_id, _) = submit_turn(state.clone(), &session_id, "run to completion").await;
    let runtime_id = runtime_id(&state, &session_id).await;

    for (_idx, event_type, payload) in [
        (1, "turn.started", json!({})),
        (2, "turn.output", json!({"output":{"summary":"working"}})),
        (3, "turn.completed", json!({"output":{"summary":"done"}})),
    ] {
        let (status, _body) = crate::common::reporting::report_fact(
            state.clone(),
            json!({
                "session_id": session_id,
                "turn_id": turn_id,
                "type": event_type,
                "data": runtime_payload(&runtime_id, payload)
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    let (turn_status, turn_body) = get_json(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}/turns/{turn_id}"),
    )
    .await;
    assert_eq!(turn_status, StatusCode::OK);
    assert_eq!(turn_body["data"]["turn"]["state"], "completed");
    assert_eq!(turn_body["data"]["turn"]["output"]["summary"], "working");

    let (events_status, events_body) = get_json(
        state,
        &format!("/api/v1/sessions/{session_id}/turns/{turn_id}/events"),
    )
    .await;
    assert_eq!(events_status, StatusCode::OK);
    let returned = events_body["data"]["events"].as_array().unwrap();
    assert!(
        returned
            .iter()
            .any(|event| event["source"] == "agent_adapter")
    );
    assert!(
        returned
            .iter()
            .all(|event| event["payload"].get("pi").is_none())
    );
    assert!(
        returned
            .iter()
            .all(|event| event["payload"].get("codex").is_none())
    );
}

#[tokio::test]
async fn workflow_resume_continues_an_interrupted_node_after_its_sibling_completed() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state("generic_contract_workflow_resume").await;
    let mut session_ids = Vec::new();
    for input in ["first workflow branch", "second workflow branch"] {
        let session_id = create_session(state.clone()).await;
        let (turn_id, _) = submit_turn(state.clone(), &session_id, input).await;
        let runtime_id = runtime_id(&state, &session_id).await;
        for event_type in ["turn.started", "turn.interrupted"] {
            let (status, body) = crate::common::reporting::report_fact(
                state.clone(),
                json!({
                    "session_id": session_id,
                    "turn_id": turn_id,
                    "type": event_type,
                    "data": { "runtime_id": runtime_id }
                }),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
        session_ids.push(session_id);
    }

    let repository = pontia_workflow::WorkflowState::new(state.db(), state.control())
        .await
        .unwrap();
    repository
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("origin".into()),
                workflow_id: "wf_generic_resume".to_string(),
                title: "Resume workflow".to_string(),
                cwd: "/workspace/project".to_string(),
                state: "paused".to_string(),
            },
            ["first", "second"]
                .into_iter()
                .enumerate()
                .map(|(index, key)| CreateWorkflowNodeRecord {
                    node_id: format!("node_{key}"),
                    workflow_id: "wf_generic_resume".to_string(),
                    node_key: key.to_string(),
                    depends_on: vec![],
                    step_index: index as i64,
                    phase: "Build".to_string(),
                    title: "Worker".to_string(),
                    instructions: "Continue work".to_string(),
                    execution_profile_id: None,
                })
                .collect(),
        )
        .await
        .expect("create paused workflow");
    for (node_id, session_id) in ["node_first", "node_second"].into_iter().zip(&session_ids) {
        repository
            .bind_node_session(node_id, session_id)
            .await
            .expect("bind interrupted session");
    }
    sqlx::query("UPDATE workflow_nodes SET completed_at=CURRENT_TIMESTAMP, final_reply='done' WHERE node_id='node_second'")
        .execute(&state.db())
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET state='idle' WHERE session_id=?")
        .bind(&session_ids[1])
        .execute(&state.db())
        .await
        .unwrap();

    let outcome = WorkflowControlService::new(repository, state.control())
        .resume("wf_generic_resume")
        .await
        .expect("resume workflow");
    assert!(outcome.continue_sent);
    assert_eq!(outcome.state, "running");

    for _ in 0..20 {
        let inputs = GenericTestClient::recorded_inputs();
        let continued_first = inputs
            .iter()
            .any(|input| input.session_id == session_ids[0] && input.input == "continue");
        let continued_completed = inputs
            .iter()
            .any(|input| input.session_id == session_ids[1] && input.input == "continue");
        if continued_first && !continued_completed {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("workflow resume did not continue only the unfinished interrupted node");
}

#[tokio::test]
async fn unsupported_capabilities_degrade_independently_without_forged_facts() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state("generic_contract_degradation").await;
    let session_id = create_session(state.clone()).await;
    let (turn_id, _) = submit_turn(state.clone(), &session_id, "cannot interrupt").await;
    let runtime_id = runtime_id(&state, &session_id).await;

    let (started_status, _) = crate::common::reporting::report_fact(
        state.clone(),
        json!({
            "session_id":session_id,
            "turn_id":turn_id,
            "type":"turn.started",
            "data":{"runtime_id":runtime_id}
        }),
    )
    .await;
    assert_eq!(started_status, StatusCode::OK);

    let (interrupt_status, interrupt_body) = post_json(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}/interrupt"),
        Some(TOKEN),
        json!({}),
    )
    .await;
    assert_eq!(interrupt_status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(interrupt_body["error"]["code"], "unsupported");

    let (events_status, events_body) = get_json(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}/turns/{turn_id}/events"),
    )
    .await;
    assert_eq!(events_status, StatusCode::OK);
    let event_types: Vec<&str> = events_body["data"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["type"].as_str().unwrap())
        .collect();
    assert!(!event_types.contains(&"turn.interrupt_requested"));
}

#[tokio::test]
async fn blocked_send_revives_an_exited_session_and_delivers_the_reply() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _home) = test_state("blocked_session_resume").await;
    let session_id = create_session(state.clone()).await;
    let runtime = runtime_id(&state, &session_id).await;
    let (status, body) = common::reporting::report_fact(
        state.clone(),
        json!({
            "session_id":session_id, "type":"session.exited", "data":{"runtime_id":runtime}
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let db = state.db();
    sqlx::query("INSERT INTO workflows(workflow_id,title,cwd,state,initiator_session_id) VALUES ('wf','Work','/work','blocked','origin')").execute(&db).await.unwrap();
    sqlx::query("INSERT INTO workflow_nodes(node_id,workflow_id,node_key,step_index,title,instructions,session_id,blocked_reason) VALUES ('node','wf','build',0,'Build','Build',?,'need input')").bind(&session_id).execute(&db).await.unwrap();
    let repository = pontia_workflow::WorkflowState::new(db, state.control())
        .await
        .unwrap();
    let outcome = WorkflowControlService::new(repository.clone(), state.control())
        .send_to_node("wf", "build", "use the new source")
        .await
        .unwrap();
    assert_eq!(outcome.session_id, session_id);
    assert!(
        GenericTestClient::recorded_inputs()
            .iter()
            .any(|input| input.session_id == session_id && input.input == "use the new source")
    );
    pontia_workflow::WorkflowRuntime::new(repository.clone(), state.control())
        .reconcile("wf")
        .await
        .unwrap();
    assert_eq!(
        repository.get_workflow("wf").await.unwrap().unwrap().state,
        "running"
    );
}
