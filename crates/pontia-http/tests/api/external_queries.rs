use crate::common::http;
use crate::common::test_app::TestApp;
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use pontia_agent_control::EventIngestService;
use pontia_application::AppState;
use pontia_core::domain::{EventSource, EventType, ReportedEvent, TurnTopology};
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "test-token";

async fn test_state() -> (AppState, tempfile::TempDir) {
    TestApp::builder()
        .database_name("external_queries.db")
        .external_api_token(Some(TOKEN.to_string()))
        .build_state()
        .await
}

fn event(
    event_id: &str,
    event_type: EventType,
    session_id: &str,
    turn_id: Option<&str>,
    payload: Value,
) -> ReportedEvent {
    ReportedEvent::new(
        event_id.to_string(),
        session_id.to_string(),
        turn_id.map(str::to_string),
        if event_type == EventType::SessionReady {
            EventSource::RuntimeManager
        } else {
            EventSource::AgentAdapter
        },
        "generic".to_string(),
        event_type,
        payload,
    )
}

async fn bind_session_to_active_workspace(state: &AppState, session_id: &str) {
    let workspace_id = format!("ws_{session_id}");
    let canonical_path = format!("/tmp/{workspace_id}");
    sqlx::query(
        r#"INSERT INTO workspaces (workspace_id, canonical_path, display_path, name, state)
           VALUES (?, ?, ?, ?, 'active')"#,
    )
    .bind(&workspace_id)
    .bind(&canonical_path)
    .bind(&canonical_path)
    .bind(&workspace_id)
    .execute(&state.db())
    .await
    .unwrap();
    sqlx::query("UPDATE sessions SET workspace_id = ?, workspace_ref = ? WHERE session_id = ?")
        .bind(&workspace_id)
        .bind(&canonical_path)
        .bind(session_id)
        .execute(&state.db())
        .await
        .unwrap();
}

async fn seed_session_turn(state: &AppState) {
    let service = EventIngestService::for_projection_tests(state.db())
        .with_clients(crate::common::clients::clients());
    service
        .ingest_reported_event(event(
            "evt_external_queries_1",
            EventType::SessionCreated,
            "sess_external_queries_1",
            None,
            json!({"metadata":{"purpose":"test"}}),
        ))
        .await
        .unwrap();
    service
        .ingest_reported_event(event(
            "evt_external_queries_2",
            EventType::SessionReady,
            "sess_external_queries_1",
            None,
            json!({}),
        ))
        .await
        .unwrap();
    service
        .ingest_event_with_topology(
            event(
                "evt_external_queries_3",
                EventType::TurnStarted,
                "sess_external_queries_1",
                Some("turn_external_queries_1"),
                json!({"input":{"summary":"do work"}}),
            ),
            TurnTopology::Root,
        )
        .await
        .unwrap();
    service
        .ingest_reported_event(event(
            "evt_external_queries_4",
            EventType::TurnCompleted,
            "sess_external_queries_1",
            Some("turn_external_queries_1"),
            json!({"output":{"summary":"done"}}),
        ))
        .await
        .unwrap();
    service
        .ingest_reported_event(event(
            "evt_external_queries_5",
            EventType::TurnFailed,
            "sess_external_queries_1",
            Some("turn_external_queries_1"),
            json!({"failure":{"message":"ignored after completion"}}),
        ))
        .await
        .unwrap();
    service
        .ingest_reported_event(event(
            "evt_external_queries_0",
            EventType::TurnCompleted,
            "sess_external_queries_1",
            Some("turn_external_queries_1"),
            json!({"output":{"summary":"ignored late completion"}}),
        ))
        .await
        .unwrap();
    sqlx::query(
        "UPDATE events SET created_at = '2026-04-24T12:00:00.000Z' WHERE event_id IN ('evt_external_queries_3', 'evt_external_queries_4')",
    )
    .execute(&state.db())
    .await
    .unwrap();

    bind_session_to_active_workspace(state, "sess_external_queries_1").await;
}

async fn get(state: AppState, uri: &str, token: Option<&str>) -> (StatusCode, Value) {
    request(state, "GET", uri, token).await
}

async fn request(
    state: AppState,
    method: &str,
    uri: &str,
    token: Option<&str>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }

    let response = http::router(state)
        .oneshot(builder.body(Body::empty()).expect("request"))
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

#[tokio::test]
async fn system_version_requires_authentication() {
    let (state, _pontia_home) = test_state().await;
    let path = "/api/v1/system/version";
    let (status, body) = get(state.clone(), path, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["version"], pontia_version::version());
    assert!(body["can_self_update"].is_boolean());
    assert_eq!(get(state, path, None).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn update_routes_require_authentication_before_disclosing_capability_or_state() {
    let (state, _home) = test_state().await;
    let start = "/api/v1/system/update";
    let missing = format!("{start}/{}", uuid::Uuid::now_v7());
    assert_eq!(
        request(state.clone(), "POST", start, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        get(state.clone(), &missing, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        get(state.clone(), &missing, Some(TOKEN)).await.0,
        StatusCode::NOT_FOUND
    );
    if !pontia_update::can_self_update() {
        let (status, body) = request(state, "POST", start, Some(TOKEN)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["code"], "self_update_unsupported");
    }
}

#[tokio::test]
async fn external_api_validates_bearer_token_explicitly() {
    let (state, _pontia_home) = test_state().await;

    let valid = get(state.clone(), "/api/v1/auth/validate", Some(TOKEN)).await;
    let missing = get(state.clone(), "/api/v1/auth/validate", None).await;
    let wrong = get(state, "/api/v1/auth/validate", Some("wrong-token")).await;

    assert_eq!(valid.0, StatusCode::OK);
    assert_eq!(valid.1["error"], Value::Null);
    assert_eq!(valid.1["data"]["authenticated"], true);
    assert_eq!(missing.0, StatusCode::UNAUTHORIZED);
    assert_eq!(missing.1["data"], Value::Null);
    assert_eq!(missing.1["error"]["code"], "authentication_failed");
    assert_eq!(wrong.0, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.1["error"]["code"], "authentication_failed");
}

#[tokio::test]
async fn external_api_rejects_missing_or_wrong_bearer_token() {
    let (state, _pontia_home) = test_state().await;

    let missing = get(
        state.clone(),
        "/api/v1/sessions/overview?sections=list",
        None,
    )
    .await;
    let wrong = get(
        state,
        "/api/v1/sessions/overview?sections=list",
        Some("wrong-token"),
    )
    .await;

    assert_eq!(missing.0, StatusCode::UNAUTHORIZED);
    assert_eq!(missing.1["data"], Value::Null);
    assert_eq!(missing.1["error"]["code"], "authentication_failed");
    assert_eq!(wrong.0, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.1["error"]["code"], "authentication_failed");
}

#[tokio::test]
async fn external_api_gets_session_views() {
    let (state, _pontia_home) = test_state().await;
    seed_session_turn(&state).await;

    let (get_status, get_body) = get(
        state,
        "/api/v1/sessions/sess_external_queries_1",
        Some(TOKEN),
    )
    .await;

    assert_eq!(get_status, StatusCode::OK);
    assert_eq!(
        get_body["data"]["session"]["session_id"],
        "sess_external_queries_1"
    );
    assert_eq!(
        get_body["data"]["session"]["current_turn_id"],
        "turn_external_queries_1"
    );
    assert_eq!(get_body["data"]["session"]["state"], "idle");
    assert_eq!(get_body["data"]["session"]["client_type"], "generic");
    assert!(get_body["data"]["session"]["capabilities"].is_object());
    assert_eq!(
        get_body["data"]["session"]["capabilities"]["context_usage"],
        "unsupported"
    );
    assert_eq!(get_body["data"]["session"]["context_usage"], Value::Null);
}

#[tokio::test]
async fn external_api_reads_runtime_binding_capabilities_column() {
    let (state, _pontia_home) = test_state().await;
    let service = EventIngestService::for_projection_tests(state.db())
        .with_clients(crate::common::clients::clients());
    service
        .ingest_reported_event(ReportedEvent::new(
            "evt_external_queries_legacy_cap_created".to_string(),
            "sess_external_queries_legacy_cap".to_string(),
            None,
            EventSource::AgentAdapter,
            "pi".to_string(),
            EventType::SessionCreated,
            json!({}),
        ))
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO session_runtimes(session_id, runtime_id, start_command, tmux_socket_path, tmux_pane_id, role, state, created_at) VALUES (?, 'rtinst_legacy_cap', 'pi --approve', '/tmp/tmux-1000/default', '%150', 'pi_tui', 'starting', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))"#)
        .bind("sess_external_queries_legacy_cap")
        .execute(&state.db())
        .await
        .unwrap();
    service
        .ingest_reported_event(ReportedEvent::new(
            "evt_external_queries_legacy_cap_ready".to_string(),
            "sess_external_queries_legacy_cap".to_string(),
            None,
            EventSource::RuntimeManager,
            "pi".to_string(),
            EventType::SessionReady,
            json!({"runtime_id":"rtinst_legacy_cap"}),
        ))
        .await
        .unwrap();

    let (status, body) = get(
        state,
        "/api/v1/sessions/sess_external_queries_legacy_cap",
        Some(TOKEN),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["session"]["capabilities"]["accept_task"], true);
    assert_eq!(body["data"]["session"]["capabilities"]["interrupt"], true);
}

#[tokio::test]
async fn external_api_exposes_projected_session_context_usage() {
    let (state, _pontia_home) = test_state().await;
    let service = EventIngestService::for_projection_tests(state.db())
        .with_clients(crate::common::clients::clients());
    service
        .ingest_reported_event(event(
            "evt_external_queries_context_created",
            EventType::SessionCreated,
            "sess_external_queries_context",
            None,
            json!({"metadata":{"kept":"yes"}}),
        ))
        .await
        .unwrap();
    service
        .ingest_reported_event(event(
            "evt_external_queries_context_usage",
            EventType::SessionContextUsageUpdated,
            "sess_external_queries_context",
            None,
            json!({
                "context_usage": {
                    "used_tokens": 7,
                    "max_tokens": 10,
                    "usage_ratio": 0.7,
                    "confidence": "estimated"
                },
                "model": "m"
            }),
        ))
        .await
        .unwrap();
    bind_session_to_active_workspace(&state, "sess_external_queries_context").await;

    let (get_status, get_body) = get(
        state,
        "/api/v1/sessions/sess_external_queries_context",
        Some(TOKEN),
    )
    .await;

    assert_eq!(get_status, StatusCode::OK);
    assert_eq!(
        get_body["data"]["session"]["context_usage"]["used_tokens"],
        7
    );
    assert_eq!(
        get_body["data"]["session"]["context_usage"]["max_tokens"],
        10
    );
    assert_eq!(
        get_body["data"]["session"]["context_usage"]["usage_ratio"],
        0.7
    );
    assert_eq!(
        get_body["data"]["session"]["context_usage"]["confidence"],
        "estimated"
    );
    assert!(get_body["data"]["session"]["context_usage"]["observed_at"].is_string());
    assert_eq!(get_body["data"]["session"]["model"], "m");
    assert!(
        get_body["data"]["session"]["context_usage"]
            .get("model")
            .is_none()
    );
    assert_eq!(get_body["data"]["session"]["metadata"]["kept"], "yes");
}

#[tokio::test]
async fn external_api_lists_and_gets_turn_views() {
    let (state, _pontia_home) = test_state().await;
    seed_session_turn(&state).await;

    let (list_status, list_body) = get(
        state.clone(),
        "/api/v1/sessions/sess_external_queries_1/turns",
        Some(TOKEN),
    )
    .await;
    let (get_status, get_body) = get(
        state,
        "/api/v1/sessions/sess_external_queries_1/turns/turn_external_queries_1",
        Some(TOKEN),
    )
    .await;

    assert_eq!(list_status, StatusCode::OK);
    assert_eq!(list_body["data"]["turns"].as_array().unwrap().len(), 1);
    assert_eq!(
        list_body["data"]["turns"][0]["turn_id"],
        "turn_external_queries_1"
    );
    assert_eq!(list_body["data"]["turns"][0]["state"], "completed");
    assert!(list_body["data"]["turns"][0].get("turn_index").is_none());
    assert_eq!(list_body["data"]["turns"][0]["topology_status"], "root");
    assert_eq!(list_body["data"]["turns"][0]["parent_turn_id"], Value::Null);
    assert!(list_body["data"]["turns"][0].get("head_cursor").is_none());
    assert!(list_body["data"]["turns"][0].get("tail_cursor").is_none());

    assert_eq!(get_status, StatusCode::OK);
    assert_eq!(
        get_body["data"]["turn"]["turn_id"],
        "turn_external_queries_1"
    );
    assert_eq!(
        get_body["data"]["turn"]["session_id"],
        "sess_external_queries_1"
    );
    assert!(get_body["data"]["turn"].get("turn_index").is_none());
    assert_eq!(get_body["data"]["turn"]["topology_status"], "root");
    assert_eq!(get_body["data"]["turn"]["parent_turn_id"], Value::Null);
    assert!(get_body["data"]["turn"].get("head_cursor").is_none());
    assert!(get_body["data"]["turn"].get("tail_cursor").is_none());
    assert_eq!(get_body["data"]["turn"]["input"]["summary"], "do work");
    assert_eq!(get_body["data"]["turn"]["output"]["summary"], "done");
    assert_eq!(get_body["data"]["turn"]["failure"], Value::Null);
    assert!(get_body["data"]["turn"]["started_at"].is_string());
    assert!(get_body["data"]["turn"]["completed_at"].is_string());
}

#[tokio::test]
async fn external_api_lists_linked_topology_in_turn_id_order() {
    let (state, _pontia_home) = test_state().await;
    let service = EventIngestService::for_projection_tests(state.db())
        .with_clients(crate::common::clients::clients());
    service
        .ingest_reported_event(event(
            "evt_topology_external_session",
            EventType::SessionCreated,
            "sess_topology_external",
            None,
            json!({}),
        ))
        .await
        .unwrap();
    service
        .ingest_event_with_topology(
            event(
                "evt_topology_external_root",
                EventType::TurnStarted,
                "sess_topology_external",
                Some("turn_01900000-0000-7000-8000-000000000001"),
                json!({}),
            ),
            TurnTopology::Root,
        )
        .await
        .unwrap();
    service
        .ingest_reported_event(event(
            "evt_topology_external_root_done",
            EventType::TurnCompleted,
            "sess_topology_external",
            Some("turn_01900000-0000-7000-8000-000000000001"),
            json!({}),
        ))
        .await
        .unwrap();
    service
        .ingest_event_with_topology(
            event(
                "evt_topology_external_child",
                EventType::TurnStarted,
                "sess_topology_external",
                Some("turn_01900000-0000-7000-8000-000000000002"),
                json!({}),
            ),
            TurnTopology::linked("turn_01900000-0000-7000-8000-000000000001"),
        )
        .await
        .unwrap();
    bind_session_to_active_workspace(&state, "sess_topology_external").await;

    let (status, body) = get(
        state,
        "/api/v1/sessions/sess_topology_external/turns",
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let turns = body["data"]["turns"].as_array().unwrap();
    assert_eq!(turns.len(), 2);
    assert_eq!(
        turns[0]["turn_id"],
        "turn_01900000-0000-7000-8000-000000000001"
    );
    assert!(turns[0].get("turn_index").is_none());
    assert_eq!(turns[0]["topology_status"], "root");
    assert_eq!(
        turns[1]["turn_id"],
        "turn_01900000-0000-7000-8000-000000000002"
    );
    assert!(turns[1].get("turn_index").is_none());
    assert_eq!(turns[1]["topology_status"], "linked");
    assert_eq!(
        turns[1]["parent_turn_id"],
        "turn_01900000-0000-7000-8000-000000000001"
    );
}

#[tokio::test]
async fn external_api_orders_turns_by_uuid_v7_id() {
    let (state, _pontia_home) = test_state().await;
    EventIngestService::for_projection_tests(state.db())
        .with_clients(crate::common::clients::clients())
        .ingest_reported_event(event(
            "evt_uuid_order_session",
            EventType::SessionCreated,
            "sess_uuid_order",
            None,
            json!({}),
        ))
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO turns (turn_id, session_id, state) VALUES
           ('turn_01900000-0000-7000-8000-000000000002', 'sess_uuid_order', 'completed'),
           ('turn_01900000-0000-7000-8000-000000000001', 'sess_uuid_order', 'completed')"#,
    )
    .execute(&state.db())
    .await
    .unwrap();

    let (status, body) = get(state, "/api/v1/sessions/sess_uuid_order/turns", Some(TOKEN)).await;

    assert_eq!(status, StatusCode::OK, "{body:?}");
    let turn_ids = body["data"]["turns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|turn| turn["turn_id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        turn_ids,
        vec![
            "turn_01900000-0000-7000-8000-000000000001",
            "turn_01900000-0000-7000-8000-000000000002"
        ]
    );
}

#[tokio::test]
async fn external_api_lists_session_and_turn_events() {
    let (state, _pontia_home) = test_state().await;
    seed_session_turn(&state).await;

    let (session_status, session_body) = get(
        state.clone(),
        "/api/v1/sessions/sess_external_queries_1/events",
        Some(TOKEN),
    )
    .await;
    let (turn_status, turn_body) = get(
        state,
        "/api/v1/sessions/sess_external_queries_1/turns/turn_external_queries_1/events",
        Some(TOKEN),
    )
    .await;

    assert_eq!(session_status, StatusCode::OK);
    assert_eq!(session_body["data"]["events"].as_array().unwrap().len(), 4);
    assert_eq!(session_body["data"]["events"][0]["type"], "session.created");
    assert_eq!(session_body["data"]["events"][0]["source"], "agent_adapter");
    for event in session_body["data"]["events"].as_array().unwrap() {
        assert!(event.get("turn_topology").is_none());
        assert!(event.get("timeline_boundary").is_none());
    }

    assert_eq!(turn_status, StatusCode::OK);
    assert_eq!(
        turn_body["data"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| event["type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["turn.started", "turn.completed"]
    );
    assert_eq!(
        turn_body["data"]["events"][0]["turn_id"],
        "turn_external_queries_1"
    );
}

#[tokio::test]
async fn external_api_returns_clear_not_found_errors() {
    let (state, _pontia_home) = test_state().await;

    let session = get(state.clone(), "/api/v1/sessions/sess_missing", Some(TOKEN)).await;

    assert_eq!(session.0, StatusCode::NOT_FOUND);
    assert_eq!(session.1["data"], Value::Null);
    assert_eq!(session.1["error"]["code"], "not_found");
}

#[tokio::test]
async fn failures_are_projected_and_session_recovery_clears_the_current_failure() {
    let (state, _root) = test_state().await;
    let ingest = EventIngestService::for_projection_tests(state.db());
    let sid = "session_failed";
    let diagnostic = json!({"category":"quota","summary":"Account quota exhausted","detail":"Provider detail","code":"quota_exceeded","retryable":false});
    for (id, kind, turn, data) in [
        ("create", EventType::SessionCreated, None, json!({})),
        ("queued", EventType::TurnQueued, Some("t"), json!({})),
        (
            "dispatch",
            EventType::TurnDispatchFailed,
            Some("t"),
            json!({"runtime_id":"r","failure":diagnostic}),
        ),
    ] {
        let mut fact = event(id, kind, sid, turn, data);
        fact.source = EventSource::RuntimeManager;
        ingest.ingest_reported_event(fact).await.unwrap();
    }
    bind_session_to_active_workspace(&state, sid).await;
    let queries = pontia_agent_control::ControlQueryService::new(state.db());
    let last = queries
        .latest_terminal_event(sid, Some("r"), Some("t"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(serde_json::to_value(last.failure).unwrap(), diagnostic);
    let (status, body) = get(
        state.clone(),
        "/api/v1/sessions/session_failed/turns/t",
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["turn"]["failure"], diagnostic);
    assert!(body["data"]["turn"]["completed_at"].is_string());

    ingest
        .ingest_reported_event(event(
            "error",
            EventType::SessionError,
            sid,
            None,
            json!({"failure":{"message":"HTTP 401 Unauthorized"}}),
        ))
        .await
        .unwrap();
    let last = queries
        .latest_terminal_event(sid, None, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(last.event_type, "session.error");
    let (status, body) = get(
        state.clone(),
        "/api/v1/sessions/session_failed",
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["session"]["failure"]["category"], "auth");

    ingest
        .ingest_reported_event(event(
            "resume",
            EventType::SessionResuming,
            sid,
            None,
            json!({}),
        ))
        .await
        .unwrap();
    let session = queries.get_session(sid).await.unwrap().unwrap();
    assert_eq!(session.state, "starting");
    assert_eq!(session.failure, None);
}
