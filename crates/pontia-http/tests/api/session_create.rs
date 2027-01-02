use crate::common::http;
use crate::common::{generic_client::GenericClientTestScope, test_app::TestApp};
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use pontia_agent_control::EventIngestService;
use pontia_application::AppState;
use pontia_core::domain::{EventSource, EventType, ReportedEvent};
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "test-token";

async fn test_state() -> (AppState, tempfile::TempDir, tempfile::TempDir) {
    let (state, pontia_home) = TestApp::builder()
        .database_name("session_create.db")
        .external_api_token(Some(TOKEN.to_string()))
        .build_state()
        .await;
    let workspace = crate::common::test_app::registered_workspace(&state).await;
    (state, workspace, pontia_home)
}

async fn post_json(
    state: AppState,
    uri: &str,
    token: Option<&str>,
    idempotency_key: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    if let Some(key) = idempotency_key {
        builder = builder.header("Idempotency-Key", key);
    }

    let response = http::router(state)
        .oneshot(builder.body(Body::from(body.to_string())).expect("request"))
        .await
        .expect("response");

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

async fn get(state: AppState, uri: &str) -> (StatusCode, Value) {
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

async fn patch_json(state: AppState, uri: &str, body: Value) -> (StatusCode, Value) {
    let response = http::router(state)
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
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
    let json = serde_json::from_slice(&body).expect("json body");
    (status, json)
}

#[tokio::test]
async fn create_session_rejects_unauthenticated_requests() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;

    let (status, body) = post_json(
        state,
        "/api/v1/sessions",
        None,
        None,
        json!({"client_type":"generic"}),
    )
    .await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["data"], Value::Null);
    assert_eq!(body["error"]["code"], "authentication_failed");
}

#[tokio::test]
async fn create_session_rejects_unsupported_client_type() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;

    let (status, body) = post_json(
        state,
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({"client_type":"unsupported"}),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "invalid_request");
}

#[tokio::test]
async fn create_session_rejects_empty_and_unsupported_startup_efforts() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;
    for (effort, expected) in [("  ", "invalid_request"), ("high", "unsupported")] {
        let (status, body) = post_json(
            state.clone(),
            "/api/v1/sessions",
            Some(TOKEN),
            None,
            json!({"client_type":"generic", "reasoning_effort":effort}),
        )
        .await;
        assert!(status.is_client_error());
        assert_eq!(body["error"]["code"], expected);
    }
}

#[tokio::test]
async fn create_session_emits_lifecycle_events_and_returns_idle_session_with_capabilities() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;

    let (status, body) = post_json(
        state.clone(),
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({
            "client_type":"generic",
            "workspace":_workspace.path(),
            "metadata":{"purpose":"session_create"}
        }),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["error"], Value::Null);
    let session = &body["data"]["session"];
    let session_id = session["session_id"].as_str().expect("session id");
    assert!(session_id.starts_with("sess_"));
    assert_eq!(session["client_type"], "generic");
    assert_eq!(session["handle"], Value::Null);
    assert_eq!(session["state"], "idle");
    assert_eq!(session["workspace"], _workspace.path().to_str().unwrap());
    assert!(session.get("execution_profile_id").is_none());
    assert!(session.get("execution_profile_version").is_none());
    assert_eq!(session["metadata"], json!({"purpose":"session_create"}));
    assert!(session["metadata"].get("profile_id").is_none());
    assert!(session["metadata"].get("profile_version").is_none());
    assert_eq!(session["capabilities"]["accept_task"], true);
    assert_eq!(session["capabilities"]["interrupt"], false);
    assert_eq!(
        body["data"],
        json!({"session": session, "initial_turn": null})
    );

    let (events_status, events_body) = get(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}/events"),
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
            "session.ready"
        ]
    );
    let sources: Vec<&str> = events_body["data"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["source"].as_str().unwrap())
        .collect();
    assert_eq!(
        sources,
        vec![
            "external_api",
            "external_api",
            "runtime_manager",
            "agent_client"
        ]
    );

    let (get_status, get_body) = get(state, &format!("/api/v1/sessions/{session_id}")).await;
    assert_eq!(get_status, StatusCode::OK);
    assert_eq!(get_body["data"]["session"]["state"], "idle");
    assert_eq!(
        get_body["data"]["session"]["capabilities"]["accept_task"],
        true
    );
}

#[tokio::test]
async fn create_session_accepts_handle_and_exposes_it_on_session_views() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;

    let (status, body) = post_json(
        state.clone(),
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({
            "client_type":"generic",
            "workspace":_workspace.path(),
            "handle":"@reviewer"
        }),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    let session = &body["data"]["session"];
    let session_id = session["session_id"].as_str().expect("session id");
    assert_eq!(session["handle"], "@reviewer");

    let (get_status, get_body) = get(state, &format!("/api/v1/sessions/{session_id}")).await;
    assert_eq!(get_status, StatusCode::OK);
    assert_eq!(get_body["data"]["session"]["handle"], "@reviewer");
}

#[tokio::test]
async fn create_session_accepts_title_and_exposes_it_on_session_views() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;

    let (status, body) = post_json(
        state.clone(),
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({
            "client_type":"generic",
            "workspace":_workspace.path(),
            "title":"Inspect dashboard session titles"
        }),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    let session = &body["data"]["session"];
    let session_id = session["session_id"].as_str().expect("session id");
    assert_eq!(session["title"], "Inspect dashboard session titles");

    let (get_status, get_body) = get(state, &format!("/api/v1/sessions/{session_id}")).await;
    assert_eq!(get_status, StatusCode::OK);
    assert_eq!(
        get_body["data"]["session"]["title"],
        "Inspect dashboard session titles"
    );
}

#[tokio::test]
async fn session_management_pin_archive_and_unarchive_update_session_views_and_list_filters() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;
    let workspace = crate::common::test_app::registered_workspace(&state).await;
    let workspace_path = workspace.path().to_string_lossy();

    let (create_status, create_body) = post_json(
        state.clone(),
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({"client_type":"generic", "workspace":_workspace.path(), "title":"managed session", "workspace": workspace_path}),
    )
    .await;
    assert_eq!(create_status, StatusCode::CREATED);
    let session_id = create_body["data"]["session"]["session_id"]
        .as_str()
        .expect("session id");
    assert_eq!(create_body["data"]["session"]["pinned_at"], Value::Null);
    assert_eq!(create_body["data"]["session"]["archived_at"], Value::Null);

    let mut changes = state.control().agent_events().subscribe_state();
    let (pin_status, pin_body) = post_json(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}/pin"),
        Some(TOKEN),
        None,
        json!({}),
    )
    .await;
    assert_eq!(pin_status, StatusCode::OK);
    assert!(pin_body["data"]["session"]["pinned_at"].is_string());
    assert_eq!(pin_body["data"]["session"]["archived_at"], Value::Null);

    let (archive_status, archive_body) = post_json(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}/archive"),
        Some(TOKEN),
        None,
        json!({}),
    )
    .await;
    assert_eq!(archive_status, StatusCode::OK);
    assert_eq!(archive_body["data"]["session"]["pinned_at"], Value::Null);
    assert!(archive_body["data"]["session"]["archived_at"].is_string());

    let (overview_status, overview_body) = get(
        state.clone(),
        "/api/v1/sessions/overview?sections=list,archived",
    )
    .await;
    assert_eq!(overview_status, StatusCode::OK);
    assert!(
        overview_body["groups"]["list"]["sessions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let archived_sessions = overview_body["groups"]["archived"]["sessions"]
        .as_array()
        .unwrap();
    assert_eq!(archived_sessions.len(), 1);
    assert_eq!(archived_sessions[0]["session_id"], session_id);
    assert!(archived_sessions[0]["archived_at"].is_string());

    let (unarchive_status, unarchive_body) = post_json(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}/unarchive"),
        Some(TOKEN),
        None,
        json!({}),
    )
    .await;
    assert_eq!(unarchive_status, StatusCode::OK);
    assert_eq!(
        unarchive_body["data"]["session"]["archived_at"],
        Value::Null
    );

    let (repin_status, repin_body) = post_json(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}/pin"),
        Some(TOKEN),
        None,
        json!({}),
    )
    .await;
    assert_eq!(repin_status, StatusCode::OK);
    assert!(repin_body["data"]["session"]["pinned_at"].is_string());

    let (unpin_status, unpin_body) = post_json(
        state,
        &format!("/api/v1/sessions/{session_id}/unpin"),
        Some(TOKEN),
        None,
        json!({}),
    )
    .await;
    assert_eq!(unpin_status, StatusCode::OK);
    assert_eq!(unpin_body["data"]["session"]["pinned_at"], Value::Null);
    for _ in 0..5 {
        assert_eq!(
            changes.try_recv().unwrap(),
            pontia_agent_control::StateChange::SessionStateChange {
                session_id: session_id.into(),
                scope: pontia_agent_control::SessionStateScope::Management
            }
        );
    }
}

#[tokio::test]
async fn patch_session_updates_title_through_session_events() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;

    let (_, create_body) = post_json(
        state.clone(),
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({
            "client_type":"generic",
            "workspace":_workspace.path(),
            "title":"Original title"
        }),
    )
    .await;
    let session_id = create_body["data"]["session"]["session_id"]
        .as_str()
        .unwrap();

    let (patch_status, patch_body) = patch_json(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}"),
        json!({"title":"Renamed from dashboard"}),
    )
    .await;

    assert_eq!(patch_status, StatusCode::OK);
    assert_eq!(
        patch_body["data"]["session"]["title"],
        "Renamed from dashboard"
    );

    let (events_status, events_body) = get(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}/events"),
    )
    .await;
    assert_eq!(events_status, StatusCode::OK);
    assert_eq!(
        events_body["data"]["events"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["type"],
        "session.title_updated"
    );

    let (get_status, get_body) = get(state, &format!("/api/v1/sessions/{session_id}")).await;
    assert_eq!(get_status, StatusCode::OK);
    assert_eq!(
        get_body["data"]["session"]["title"],
        "Renamed from dashboard"
    );
}

#[tokio::test]
async fn create_session_exposes_description_on_session_views() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;

    let (status, body) = post_json(
        state.clone(),
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({
            "client_type":"generic",
            "workspace":_workspace.path(),
            "handle":"@reviewer",
            "description":"Reviews Rust backend changes for event projection correctness."
        }),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    let session = &body["data"]["session"];
    let session_id = session["session_id"].as_str().expect("session id");
    assert_eq!(
        session["description"],
        "Reviews Rust backend changes for event projection correctness."
    );

    let (get_status, get_body) = get(state, &format!("/api/v1/sessions/{session_id}")).await;
    assert_eq!(get_status, StatusCode::OK);
    assert_eq!(
        get_body["data"]["session"]["description"],
        "Reviews Rust backend changes for event projection correctness."
    );
}

#[tokio::test]
async fn create_session_rejects_duplicate_handle_in_same_workspace_with_agent_friendly_error() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;

    let first = post_json(
        state.clone(),
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({
            "client_type":"generic",
            "workspace":_workspace.path(),
            "handle":"@reviewer"
        }),
    )
    .await;
    assert_eq!(first.0, StatusCode::CREATED);
    assert!(first.1["data"]["session"]["session_id"].as_str().is_some());

    let duplicate = post_json(
        state,
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({
            "client_type":"generic",
            "workspace":_workspace.path(),
            "handle":"@reviewer"
        }),
    )
    .await;

    assert_eq!(duplicate.0, StatusCode::CONFLICT);
    assert_eq!(duplicate.1["data"], Value::Null);
    assert_eq!(duplicate.1["error"]["code"], "session_handle_conflict");
    assert_eq!(
        duplicate.1["error"]["message"],
        "Cannot create session because @reviewer is already used, please try a different handle."
    );
}

#[tokio::test]
async fn create_session_allows_reusing_handle_after_previous_session_exited() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;

    let first = post_json(
        state.clone(),
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({
            "client_type":"generic",
            "workspace":_workspace.path(),
            "handle":"@reviewer"
        }),
    )
    .await;
    assert_eq!(first.0, StatusCode::CREATED);
    let first_session_id = first.1["data"]["session"]["session_id"].as_str().unwrap();

    EventIngestService::for_projection_tests(state.db())
        .with_clients(crate::common::clients::clients())
        .ingest_reported_event(ReportedEvent::new(
            "evt_session_exited_for_handle_reuse".to_string(),
            first_session_id.to_string(),
            None,
            EventSource::RuntimeManager,
            "generic".to_string(),
            EventType::SessionExited,
            json!({}),
        ))
        .await
        .expect("ingest session exited");

    let second = post_json(
        state,
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({
            "client_type":"generic",
            "workspace":_workspace.path(),
            "handle":"@reviewer"
        }),
    )
    .await;

    assert_eq!(second.0, StatusCode::CREATED);
    assert!(second.1["data"]["session"]["session_id"].as_str().is_some());
    assert_eq!(second.1["data"]["session"]["handle"], "@reviewer");
    assert_ne!(
        second.1["data"]["session"]["session_id"],
        first.1["data"]["session"]["session_id"]
    );
}

#[tokio::test]
async fn create_session_rejects_handle_without_workspace() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;

    let (status, body) = post_json(
        state,
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({
            "client_type":"generic",
            "handle":"@reviewer"
        }),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["data"], Value::Null);
    assert_eq!(body["error"]["code"], "invalid_request");
    assert_eq!(
        body["error"]["message"],
        "Cannot create session with handle @reviewer because workspace is required."
    );
}

#[tokio::test]
async fn create_session_rejects_invalid_handle_format() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;

    let (status, body) = post_json(
        state,
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({
            "client_type":"generic",
            "workspace":_workspace.path(),
            "handle":"reviewer"
        }),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["data"], Value::Null);
    assert_eq!(body["error"]["code"], "invalid_request");
    assert_eq!(
        body["error"]["message"],
        "Invalid session handle reviewer. Handle must match @[a-z][a-z0-9_-]{1,31}."
    );
}

#[tokio::test]
async fn create_session_with_initial_task_creates_queued_initial_turn() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;

    let (status, body) = post_json(
        state.clone(),
        "/api/v1/sessions",
        Some(TOKEN),
        None,
        json!({
            "client_type":"generic",
            "workspace":_workspace.path(),
            "initial_task":{"input":"do the first thing","metadata":{"priority":"high"}}
        }),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    let session_id = body["data"]["session"]["session_id"].as_str().unwrap();
    let initial_turn = &body["data"]["initial_turn"];
    let turn_id = initial_turn["turn_id"].as_str().expect("turn id");
    assert!(turn_id.starts_with("turn_"));
    assert_eq!(initial_turn["session_id"], session_id);
    assert_eq!(initial_turn["state"], "queued");
    assert_eq!(initial_turn["input"]["summary"], "do the first thing");
    assert_eq!(body["data"]["session"]["current_turn_id"], Value::Null);

    let (turn_status, turn_body) = get(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}/turns/{turn_id}"),
    )
    .await;
    assert_eq!(turn_status, StatusCode::OK);
    assert_eq!(turn_body["data"]["turn"]["state"], "queued");
    assert_eq!(
        turn_body["data"]["turn"]["input"]["summary"],
        "do the first thing"
    );
    assert_eq!(turn_body["data"]["turn"]["metadata"]["priority"], "high");
}

#[tokio::test]
async fn create_session_is_idempotent_when_idempotency_key_is_retried() {
    let _scope = GenericClientTestScope::new().await;
    let (state, _workspace, _pontia_home) = test_state().await;
    let body = json!({
        "client_type":"generic",
        "workspace":_workspace.path(),
        "initial_task":{"input":"only once"}
    });

    let first = post_json(
        state.clone(),
        "/api/v1/sessions",
        Some(TOKEN),
        Some("create-session-once"),
        body.clone(),
    )
    .await;
    let second = post_json(
        state.clone(),
        "/api/v1/sessions",
        Some(TOKEN),
        Some("create-session-once"),
        body,
    )
    .await;

    assert_eq!(first.0, StatusCode::CREATED);
    assert_eq!(second.0, StatusCode::OK);
    assert_eq!(second.1["data"], first.1["data"]);

    let session_id = first.1["data"]["session"]["session_id"].as_str().unwrap();
    let (events_status, events_body) =
        get(state, &format!("/api/v1/sessions/{session_id}/events")).await;
    assert_eq!(events_status, StatusCode::OK);
    assert_eq!(events_body["data"]["events"].as_array().unwrap().len(), 6);
}

#[tokio::test]
async fn public_create_session_rejects_internal_modes_before_idempotency() {
    let (state, workspace, _home) = test_state().await;
    state
        .idempotency()
        .run("create_session", Some("bot-mode"), || async {
            Ok(json!({"session": "cached"}))
        })
        .await
        .unwrap();
    for mode in ["bot", "memory"] {
        let (status, body) = post_json(
            state.clone(),
            "/api/v1/sessions",
            Some(TOKEN),
            Some("bot-mode"),
            json!({
                "mode":mode, "client_type":"generic", "workspace":workspace.path()
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"]["code"], "invalid_request");
        assert_eq!(
            body["error"]["message"],
            "Session mode must be 'default' or 'yolo'"
        );
    }
}
