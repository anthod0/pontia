use crate::common::http;
use crate::common::test_app::TestApp;
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use pontia_application::AppState;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::common::generic_client::GenericClientTestScope;

const TOKEN: &str = "test-token";

async fn test_state() -> (AppState, tempfile::TempDir, tempfile::TempDir) {
    let (state, pontia_home) = TestApp::builder()
        .database_name("runtime_lifecycle.db")
        .external_api_token(Some(TOKEN.to_string()))
        .build_state()
        .await;
    let workspace = crate::common::test_app::registered_workspace(&state).await;
    (state, workspace, pontia_home)
}

async fn request(
    state: AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
    idempotency_key: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    if let Some(key) = idempotency_key {
        builder = builder.header("Idempotency-Key", key);
    }
    let body = if let Some(body) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        Body::from(body.to_string())
    } else {
        Body::empty()
    };

    let response = http::router(state)
        .oneshot(builder.body(body).expect("request"))
        .await
        .expect("response");

    let status = response.status();
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let json = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).expect("json body")
    };
    (status, json)
}

async fn create_session(state: AppState) -> String {
    let workspace_id = crate::common::test_app::workspace_id(&state).await;
    let (status, body) = request(
        state.clone(),
        "POST",
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        Some(json!({"client_type":"generic","workspace_id":workspace_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    body["data"]["session"]["session_id"]
        .as_str()
        .expect("session id")
        .to_string()
}

async fn report_session_exit(state: &AppState, session_id: &str) {
    pontia_agent_control::EventIngestService::for_projection_tests(state.db())
        .with_clients(crate::common::clients::clients())
        .ingest_reported_event(pontia_core::domain::ReportedEvent::new(
            pontia_core::ids::new_event_id().to_string(),
            session_id.to_string(),
            None,
            pontia_core::domain::EventSource::RuntimeManager,
            "generic".to_string(),
            pontia_core::domain::EventType::SessionExited,
            json!({}),
        ))
        .await
        .expect("report confirmed session exit");
}

async fn submit_turn(state: AppState, session_id: &str) -> String {
    let (status, _body) = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/messages"),
        Some(TOKEN),
        None,
        Some(json!({"input":"work"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    crate::common::wait_for_turn_id(&state, session_id).await
}

#[tokio::test]
async fn interrupt_current_turn_returns_unsupported_for_generic_runtime() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;
    let session_id = create_session(state.clone()).await;
    let turn_id = submit_turn(state.clone(), &session_id).await;

    let (status, body) = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/interrupt"),
        Some(TOKEN),
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "unsupported");

    let (events_status, events_body) = request(
        state,
        "GET",
        &format!("/api/v1/sessions/{session_id}/turns/{turn_id}/events"),
        Some(TOKEN),
        None,
        None,
    )
    .await;
    assert_eq!(events_status, StatusCode::OK);
    let types: Vec<&str> = events_body["data"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["type"].as_str().unwrap())
        .collect();
    assert_eq!(types, vec!["turn.created", "turn.queued"]);
}

#[tokio::test]
async fn interrupt_specified_turn_returns_unsupported_for_generic_runtime() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;
    let session_id = create_session(state.clone()).await;
    let turn_id = submit_turn(state.clone(), &session_id).await;

    let (status, body) = request(
        state,
        "POST",
        &format!("/api/v1/sessions/{session_id}/turns/{turn_id}/interrupt"),
        Some(TOKEN),
        Some("interrupt-once"),
        None,
    )
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "unsupported");
}

#[tokio::test]
async fn exit_session_requests_runtime_shutdown_without_fabricating_exit_and_is_idempotent() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;
    let session_id = create_session(state.clone()).await;

    let first = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/exit"),
        Some(TOKEN),
        Some("exit-once"),
        None,
    )
    .await;
    let second = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/exit"),
        Some(TOKEN),
        Some("exit-once"),
        None,
    )
    .await;
    let third = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/exit"),
        Some(TOKEN),
        None,
        None,
    )
    .await;
    let removed_delete_route = request(
        state.clone(),
        "DELETE",
        &format!("/api/v1/sessions/{session_id}"),
        Some(TOKEN),
        None,
        None,
    )
    .await;

    assert_eq!(first.0, StatusCode::OK);
    assert_eq!(second.0, StatusCode::OK);
    assert_eq!(third.0, StatusCode::OK);
    assert_eq!(removed_delete_route.0, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(second.1["data"], first.1["data"]);
    assert_eq!(first.1["data"]["session"]["state"], "idle");
    assert_eq!(third.1["data"]["session"]["state"], "idle");
    assert_eq!(first.1["data"]["session"]["current_turn_id"], Value::Null);

    let requests = state
        .control()
        .queries()
        .list_events_by_type(
            &session_id,
            pontia_core::domain::EventType::SessionExitRequested,
            None,
        )
        .await
        .unwrap();
    assert_eq!(requests.len(), 2);
    assert!(
        requests
            .iter()
            .all(|payload| payload["origin"] == "external_api")
    );

    let (events_status, events_body) = request(
        state,
        "GET",
        &format!("/api/v1/sessions/{session_id}/events"),
        Some(TOKEN),
        None,
        None,
    )
    .await;
    assert_eq!(events_status, StatusCode::OK);
    let exited_count = events_body["data"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["type"] == "session.exited")
        .count();
    assert_eq!(exited_count, 0);
}

#[tokio::test]
async fn restart_idle_session_with_a_sticky_branch_leaf_runs_a_new_start_cycle() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;
    let session_id = create_session(state.clone()).await;
    sqlx::query(
        r#"INSERT INTO turns (turn_id, session_id, state, metadata)
           VALUES ('turn_completed_leaf', ?, 'completed', '{}')"#,
    )
    .bind(&session_id)
    .execute(&state.db())
    .await
    .expect("insert completed branch leaf");
    sqlx::query("UPDATE sessions SET current_turn_id = 'turn_completed_leaf' WHERE session_id = ?")
        .bind(&session_id)
        .execute(&state.db())
        .await
        .expect("make completed Turn the current branch leaf");

    let first = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/restart"),
        Some(TOKEN),
        Some("restart-once"),
        None,
    )
    .await;
    let second = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/restart"),
        Some(TOKEN),
        Some("restart-once"),
        None,
    )
    .await;

    assert_eq!(first.0, StatusCode::OK);
    assert_eq!(second.0, StatusCode::OK);
    assert_eq!(second.1["data"], first.1["data"]);
    assert_eq!(first.1["data"]["session"]["state"], "idle");
    assert_eq!(
        first.1["data"]["session"]["current_turn_id"],
        "turn_completed_leaf"
    );
    assert_eq!(
        first.1["data"]["session"]["capabilities"]["interrupt"],
        false
    );

    let (events_status, events_body) = request(
        state,
        "GET",
        &format!("/api/v1/sessions/{session_id}/events"),
        Some(TOKEN),
        None,
        None,
    )
    .await;
    assert_eq!(events_status, StatusCode::OK);
    let types: Vec<&str> = events_body["data"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        types,
        vec![
            "session.created",
            "session.starting",
            "session.started",
            "session.ready",
            "session.starting",
            "session.started",
            "session.ready",
        ]
    );
}

#[tokio::test]
async fn restart_rejects_replacing_the_runtime_while_a_turn_is_active() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;
    let session_id = create_session(state.clone()).await;
    let turn_id = submit_turn(state.clone(), &session_id).await;
    let original_runtime_id: String =
        sqlx::query_scalar("SELECT runtime_id FROM session_runtimes WHERE session_id = ?")
            .bind(&session_id)
            .fetch_one(&state.db())
            .await
            .expect("runtime binding");

    let (status, body) = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/restart"),
        Some(TOKEN),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body:?}");
    assert_eq!(body["error"]["code"], "state_conflict");

    let persisted_runtime_id: String =
        sqlx::query_scalar("SELECT runtime_id FROM session_runtimes WHERE session_id = ?")
            .bind(&session_id)
            .fetch_one(&state.db())
            .await
            .expect("runtime binding");
    assert_eq!(persisted_runtime_id, original_runtime_id);
    let (turn_status, turn_body) = request(
        state,
        "GET",
        &format!("/api/v1/sessions/{session_id}/turns/{turn_id}"),
        Some(TOKEN),
        None,
        None,
    )
    .await;
    assert_eq!(turn_status, StatusCode::OK, "{turn_body:?}");
    assert_eq!(turn_body["data"]["turn"]["state"], "queued");
}

#[tokio::test]
async fn resume_exited_session_runs_resume_cycle_and_is_idempotent() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;
    let session_id = create_session(state.clone()).await;
    let terminate = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/exit"),
        Some(TOKEN),
        None,
        None,
    )
    .await;
    assert_eq!(terminate.0, StatusCode::OK);
    report_session_exit(&state, &session_id).await;

    let first = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/resume"),
        Some(TOKEN),
        Some("resume-once"),
        None,
    )
    .await;
    let second = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/resume"),
        Some(TOKEN),
        Some("resume-once"),
        None,
    )
    .await;

    assert_eq!(first.0, StatusCode::OK);
    assert_eq!(second.0, StatusCode::OK);
    assert_eq!(second.1["data"], first.1["data"]);
    assert_eq!(first.1["data"]["session"]["state"], "idle");

    let (events_status, events_body) = request(
        state,
        "GET",
        &format!("/api/v1/sessions/{session_id}/events"),
        Some(TOKEN),
        None,
        None,
    )
    .await;
    assert_eq!(events_status, StatusCode::OK);
    let types: Vec<&str> = events_body["data"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        types,
        vec![
            "session.created",
            "session.starting",
            "session.started",
            "session.ready",
            "session.exit_requested",
            "session.exited",
            "session.resuming",
            "session.started",
            "session.ready",
        ]
    );
}

#[tokio::test]
async fn resume_rejects_non_exited_session() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;
    let session_id = create_session(state.clone()).await;

    let (status, body) = request(
        state,
        "POST",
        &format!("/api/v1/sessions/{session_id}/resume"),
        Some(TOKEN),
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "state_conflict");
}

#[tokio::test]
async fn error_session_requires_an_agent_binding_to_resume() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;
    let session_id = create_session(state.clone()).await;
    pontia_agent_control::EventIngestService::for_projection_tests(state.db())
        .with_clients(crate::common::clients::clients())
        .ingest_reported_event(pontia_core::domain::ReportedEvent::new(
            pontia_core::ids::new_event_id().to_string(),
            session_id.clone(),
            None,
            pontia_core::domain::EventSource::RuntimeManager,
            "generic".to_string(),
            pontia_core::domain::EventType::SessionError,
            json!({ "error": { "message": "boom" } }),
        ))
        .await
        .expect("ingest session error");

    let (status, body) = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/resume"),
        Some(TOKEN),
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "state_conflict");
    sqlx::query("INSERT INTO agent_bindings(id, session_id, client_type, launch_cwd, client_session_key, metadata)
                 SELECT 'bound', session_id, client_type, workspace_ref, 'native', '{}' FROM sessions WHERE session_id=?")
        .bind(&session_id).execute(&state.db()).await.unwrap();
    let (status, body) = request(
        state,
        "POST",
        &format!("/api/v1/sessions/{session_id}/resume"),
        Some(TOKEN),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["session"]["state"], "idle");
    assert!(body["data"]["session"]["failure"].is_null());
}

#[tokio::test]
async fn restart_rejects_terminal_session() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;
    let session_id = create_session(state.clone()).await;
    let terminate = request(
        state.clone(),
        "POST",
        &format!("/api/v1/sessions/{session_id}/exit"),
        Some(TOKEN),
        None,
        None,
    )
    .await;
    assert_eq!(terminate.0, StatusCode::OK);
    report_session_exit(&state, &session_id).await;

    let (status, body) = request(
        state,
        "POST",
        &format!("/api/v1/sessions/{session_id}/restart"),
        Some(TOKEN),
        None,
        None,
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "state_conflict");
}

async fn exit_helper_without_runtime(
    state: &AppState,
    initial_state: &str,
) -> (StatusCode, Vec<(String, String)>) {
    let pool = state.db();
    sqlx::query(
        "INSERT INTO sessions(session_id, client_type, state, application_id, application_ref)
         VALUES ('helper', 'generic', ?, 'bot', 'helper:owner:00000000-0000-0000-0000-000000000001')",
    )
    .bind(initial_state)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO bots(bot_id,name,client_type,client_key,model)
         VALUES ('owner','Owner','generic','default','test');
         INSERT INTO bot_helpers(reference,bot_id,session_id)
         SELECT application_ref,'owner',session_id FROM sessions WHERE session_id='helper'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let events = pontia_bot::helpers::HelperService::new(
        state.control().clone(),
        http::conversations(state),
    )
    .register_events()
    .await
    .unwrap();
    let (status, _) = request(
        state.clone(),
        "POST",
        "/api/v1/sessions/helper/exit",
        Some(TOKEN),
        None,
        None,
    )
    .await;
    if status == StatusCode::SERVICE_UNAVAILABLE {
        report_session_exit(state, "helper").await;
    }
    events.catch_up().await.unwrap();
    let notices = sqlx::query_as(
        "SELECT n.content, e.occurred_at FROM bot_notifications n JOIN events e ON n.id = 'event:' || e.event_id WHERE n.source_session_id='helper' ORDER BY e.rowid",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    (status, notices)
}

#[tokio::test]
async fn user_exit_notifies_bot_with_request_and_reason() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _home) = test_state().await;
    let (status, notices) = exit_helper_without_runtime(&state, "error").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(notices.len(), 2);
    let (request, time) = &notices[0];
    assert_eq!(
        request,
        &format!(
            "User requested helper session exit.\nEvent: session.exit_requested\nOccurred at: {time}"
        )
    );
    let (notice, time) = &notices[1];
    assert_eq!(
        notice,
        &format!(
            "Helper session exited.\nEvent: session.exited\nOccurred at: {time}\nReason: management_exit"
        )
    );
}

#[tokio::test]
async fn failed_user_exit_does_not_mark_later_helper_exit() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _home) = test_state().await;
    let (status, notices) = exit_helper_without_runtime(&state, "idle").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(notices.len(), 1);
    let (notice, time) = &notices[0];
    assert_eq!(
        notice,
        &format!("Helper session exited.\nEvent: session.exited\nOccurred at: {time}")
    );
}

#[tokio::test]
async fn both_interrupt_routes_validate_optional_mode_before_dispatch() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _home) = test_state().await;
    let session = create_session(state.clone()).await;
    let turn = submit_turn(state.clone(), &session).await;
    for path in [
        format!("/api/v1/sessions/{session}/interrupt"),
        format!("/api/v1/sessions/{session}/turns/{turn}/interrupt"),
    ] {
        for body in [
            json!(null),
            json!({}),
            json!({"mode":"safe"}),
            json!({"mode":"force"}),
        ] {
            let (status, result) =
                request(state.clone(), "POST", &path, Some(TOKEN), None, Some(body)).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(result["error"]["code"], "unsupported");
        }
        for body in [
            json!({"mode":"later"}),
            json!({"extra":true}),
            json!({"mode":null}),
            json!([]),
        ] {
            let (status, result) =
                request(state.clone(), "POST", &path, Some(TOKEN), None, Some(body)).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(result["error"]["code"], "invalid_request");
        }
    }
}
