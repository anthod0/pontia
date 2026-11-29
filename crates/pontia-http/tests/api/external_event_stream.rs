use crate::common::test_app::TestApp;
use std::time::Duration;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use pontia_agent_control::EventIngestService;
use pontia_application::AppState;
use pontia_core::domain::{EventSource, EventType, ReportedEvent};
use pontia_http as http;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

const TOKEN: &str = "test-token";
const STREAM_ONCE_HEADER: &str = "x-pontia-test-stream-once";

async fn test_state(name: &str) -> (AppState, axum::Router, tempfile::TempDir) {
    let (state, home) = TestApp::builder()
        .database_name(format!("{name}.db"))
        .external_api_token(Some(TOKEN.to_string()))
        .build_state()
        .await;
    let workflows = pontia_workflow::WorkflowState::new(state.db(), state.control())
        .await
        .unwrap();
    let routes = pontia_http::dashboard_events_router(state.clone(), workflows);
    let router =
        crate::common::http::entrypoints_with_routes(state.clone().into(), routes).local_http();
    (state, router, home)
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

async fn ingest(state: &AppState, event: ReportedEvent) {
    EventIngestService::for_projection_tests(state.db())
        .with_clients(crate::common::clients::clients())
        .ingest_reported_event(event)
        .await
        .expect("ingest event");
}

async fn seed_session_events(state: &AppState) {
    ingest(
        state,
        event(
            "evt_stream_1",
            EventType::SessionCreated,
            "sess_stream_1",
            None,
            json!({}),
        ),
    )
    .await;
    ingest(
        state,
        event(
            "evt_stream_2",
            EventType::SessionReady,
            "sess_stream_1",
            None,
            json!({}),
        ),
    )
    .await;
}

async fn stream_get(
    router: axum::Router,
    uri: &str,
    token: Option<&str>,
) -> (StatusCode, String, String) {
    let mut builder = Request::builder()
        .method("GET")
        .uri(uri)
        .header(STREAM_ONCE_HEADER, "true");
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }

    let response = router
        .oneshot(builder.body(Body::empty()).expect("request"))
        .await
        .expect("response");
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (
        status,
        content_type,
        String::from_utf8(bytes.to_vec()).expect("utf8"),
    )
}

#[tokio::test]
async fn interaction_facts_reach_queries_subscribers_and_cursor_replay() {
    use pontia_agent_control::ReportedFact;
    let (state, router, _pontia_home) = test_state("blocking").await;
    seed_session_events(&state).await;
    sqlx::query("INSERT INTO session_runtimes(session_id,runtime_id,role,state,created_at) VALUES ('sess_stream_1','blocking-runtime','generic_control','running','2026-01-01T00:00:00Z')")
        .execute(&state.db()).await.unwrap();
    let service = state.control().event_ingest_service();
    let mut subscriber = state.control().agent_events().subscribe();
    let fact = ReportedFact {
        session_id: "sess_stream_1".into(),
        turn_id: None,
        report_key: Some("block-a".into()),
        fact_type: EventType::InteractionBlocked,
        data: json!({"interaction_id":"a", "runtime_id":"blocking-runtime"}),
    };
    let blocked = service.report_fact(fact.clone()).await.unwrap();
    assert!(blocked.accepted);
    assert_eq!(
        subscriber.try_recv().unwrap().event_type,
        EventType::InteractionBlocked
    );
    assert!(service.report_fact(fact).await.unwrap().duplicate);
    assert!(subscriber.try_recv().is_err());
    let (status, _, body) = stream_get(
        router.clone(),
        "/api/v1/sessions/sess_stream_1",
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["data"]["session"]["state"], "waiting_for_interaction");
    let (status, _, body) = stream_get(
        router.clone(),
        "/api/v1/sessions/sess_stream_1/events",
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(&blocked.event_id));
    let (_, _, body) = stream_get(
        router.clone(),
        "/api/v1/sessions/sess_stream_1/events/stream?after=evt_stream_2",
        Some(TOKEN),
    )
    .await;
    assert!(body.contains(&blocked.event_id));
    let unblocked = service
        .report_fact(ReportedFact {
            session_id: "sess_stream_1".into(),
            turn_id: None,
            report_key: Some("unblock-a".into()),
            fact_type: EventType::InteractionUnblocked,
            data: json!({"interaction_id":"a", "runtime_id":"blocking-runtime"}),
        })
        .await
        .unwrap();
    assert_eq!(
        subscriber.try_recv().unwrap().event_type,
        EventType::InteractionUnblocked
    );
    let (_, _, body) = stream_get(
        router,
        &format!(
            "/api/v1/sessions/sess_stream_1/events/stream?after={}",
            blocked.event_id
        ),
        Some(TOKEN),
    )
    .await;
    assert!(body.contains(&unblocked.event_id));
    assert!(!body.contains(&blocked.event_id));
    assert_eq!(
        service
            .get_session("sess_stream_1")
            .await
            .unwrap()
            .unwrap()
            .state,
        pontia_core::domain::SessionState::Idle
    );
}

#[tokio::test]
async fn interaction_reporting_rejects_invalid_ids_and_foreign_turns_without_committing() {
    use pontia_agent_control::{EventReportError, ReportedFact};
    let (state, _router, _pontia_home) = test_state("blocking-invalid").await;
    seed_session_events(&state).await;
    let service = state.control().event_ingest_service();
    let before = service.list_events("sess_stream_1").await.unwrap().len();
    for data in [
        json!({}),
        json!({"interaction_id":4}),
        json!({"interaction_id":" "}),
    ] {
        let result = service
            .report_fact(ReportedFact {
                session_id: "sess_stream_1".into(),
                turn_id: None,
                report_key: None,
                fact_type: EventType::InteractionBlocked,
                data,
            })
            .await;
        assert!(matches!(result, Err(EventReportError::InvalidFact(_))));
    }
    ingest(
        &state,
        event(
            "other-created",
            EventType::SessionCreated,
            "other",
            None,
            json!({}),
        ),
    )
    .await;
    ingest(
        &state,
        event(
            "other-started",
            EventType::TurnStarted,
            "other",
            Some("foreign"),
            json!({}),
        ),
    )
    .await;
    assert!(
        service
            .report_fact(ReportedFact {
                session_id: "sess_stream_1".into(),
                turn_id: Some("foreign".into()),
                report_key: None,
                fact_type: EventType::InteractionBlocked,
                data: json!({"interaction_id":"a"}),
            })
            .await
            .is_err()
    );
    assert_eq!(
        service.list_events("sess_stream_1").await.unwrap().len(),
        before
    );
}

#[tokio::test]
async fn event_stream_rejects_missing_or_wrong_bearer_token() {
    let (_state, router, _pontia_home) = test_state("auth").await;

    let missing = stream_get(
        router.clone(),
        "/api/v1/sessions/sess_stream_1/events/stream",
        None,
    )
    .await;
    let wrong = stream_get(
        router,
        "/api/v1/sessions/sess_stream_1/events/stream",
        Some("wrong-token"),
    )
    .await;

    assert_eq!(missing.0, StatusCode::UNAUTHORIZED);
    assert!(missing.2.contains("authentication_failed"));
    assert_eq!(wrong.0, StatusCode::UNAUTHORIZED);
    assert!(wrong.2.contains("authentication_failed"));
}

#[tokio::test]
async fn dashboard_event_stream_rejects_missing_or_wrong_bearer_token() {
    let (_state, router, _pontia_home) = test_state("dashboard_auth").await;

    let missing = stream_get(router.clone(), "/api/v1/dashboard/events/stream", None).await;
    let wrong = stream_get(
        router,
        "/api/v1/dashboard/events/stream",
        Some("wrong-token"),
    )
    .await;

    assert_eq!(missing.0, StatusCode::UNAUTHORIZED);
    assert!(missing.2.contains("authentication_failed"));
    assert_eq!(wrong.0, StatusCode::UNAUTHORIZED);
    assert!(wrong.2.contains("authentication_failed"));
}

#[tokio::test]
async fn dashboard_event_stream_without_cursor_starts_at_current_tail() {
    let (state, router, _pontia_home) = test_state("dashboard_tail").await;
    seed_session_events(&state).await;

    let (status, content_type, body) =
        stream_get(router, "/api/v1/dashboard/events/stream", Some(TOKEN)).await;

    assert_eq!(status, StatusCode::OK);
    assert!(content_type.starts_with("text/event-stream"));
    assert!(!body.contains(r#""event_id":"evt_stream_1""#));
    assert!(!body.contains(r#""event_id":"evt_stream_2""#));
}

#[tokio::test]
async fn dashboard_event_stream_emits_session_events_after_explicit_zero_cursor() {
    let (state, router, _pontia_home) = test_state("dashboard_session").await;
    seed_session_events(&state).await;

    let (status, content_type, body) = stream_get(
        router,
        "/api/v1/dashboard/events/stream?after=session:0",
        Some(TOKEN),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(content_type.starts_with("text/event-stream"));
    assert!(body.contains("event: dashboard_event"));
    assert!(body.contains("id: session:"));
    assert!(body.contains(r#""kind":"session_event""#));
    assert!(body.contains(r#""event_id":"evt_stream_1""#));
    assert!(body.contains(r#""type":"session.created""#));
}

#[tokio::test]
async fn dashboard_event_stream_after_cursor_does_not_repeat_read_events() {
    let (state, router, _pontia_home) = test_state("dashboard_after").await;
    seed_session_events(&state).await;

    let (status, _, first_body) = stream_get(
        router.clone(),
        "/api/v1/dashboard/events/stream?after=session:0",
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cursor = first_body
        .lines()
        .filter_map(|line| line.strip_prefix("id: "))
        .next_back()
        .expect("stream cursor");

    let (status, _, second_body) = stream_get(
        router,
        &format!("/api/v1/dashboard/events/stream?after={cursor}"),
        Some(TOKEN),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(!second_body.contains("evt_stream_1"));
    assert!(!second_body.contains("evt_stream_2"));
}

#[tokio::test]
async fn dashboard_event_stream_replays_batches_and_resumes_in_persistence_order() {
    let (state, router, _pontia_home) = test_state("dashboard_batches").await;
    for index in 0..105 {
        let mut reported = event(
            &format!("evt_batch_{index}"),
            EventType::SessionCreated,
            &format!("sess_batch_{index}"),
            None,
            json!({}),
        );
        reported.occurred_at =
            time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1 - index % 2);
        ingest(&state, reported).await;
    }
    // Physical row order can differ from the committed sequence.
    sqlx::query("UPDATE events SET rowid = -rowid")
        .execute(&state.db())
        .await
        .unwrap();
    let (status, _, body) = stream_get(
        router.clone(),
        "/api/v1/dashboard/events/stream?after=session:0",
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<String> = body
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|data| {
            serde_json::from_str::<Value>(data).unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        ids,
        (0..105)
            .map(|index| format!("evt_batch_{index}"))
            .collect::<Vec<_>>()
    );

    let cursor = body
        .lines()
        .filter_map(|line| line.strip_prefix("id: "))
        .nth(49)
        .unwrap();
    let (status, _, resumed) = stream_get(
        router,
        &format!("/api/v1/dashboard/events/stream?after={cursor}"),
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let resumed_ids: Vec<String> = resumed
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|data| {
            serde_json::from_str::<Value>(data).unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(resumed_ids, ids[50..]);
}

#[tokio::test]
async fn dashboard_event_stream_rejects_invalid_cursors() {
    let (_state, router, _pontia_home) = test_state("dashboard_invalid_cursor").await;
    for cursor in [
        "invalid",
        "session:",
        "session:no",
        "session:-1",
        "session:1;session:2",
    ] {
        let (status, _, body) = stream_get(
            router.clone(),
            &format!("/api/v1/dashboard/events/stream?after={cursor}"),
            Some(TOKEN),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("invalid_request"));
    }
}

#[tokio::test]
async fn session_event_stream_emits_existing_events_as_sse_frames() {
    let (state, router, _pontia_home) = test_state("session_frames").await;
    seed_session_events(&state).await;

    let (status, content_type, body) = stream_get(
        router,
        "/api/v1/sessions/sess_stream_1/events/stream",
        Some(TOKEN),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(content_type.starts_with("text/event-stream"));
    assert!(body.contains("id: evt_stream_1"));
    assert!(body.contains("event: domain_event"));
    assert!(body.contains(r#""event_id":"evt_stream_1""#));
    assert!(body.contains(r#""type":"session.created""#));
    assert!(body.contains("id: evt_stream_2"));
}

#[tokio::test]
async fn session_event_stream_after_cursor_resumes_with_later_events_only() {
    let (state, router, _pontia_home) = test_state("after_cursor").await;
    seed_session_events(&state).await;

    sqlx::query("UPDATE events SET rowid = -rowid")
        .execute(&state.db())
        .await
        .unwrap();
    let (status, _, body) = stream_get(
        router,
        "/api/v1/sessions/sess_stream_1/events/stream?after=evt_stream_1",
        Some(TOKEN),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("id: evt_stream_1"));
    assert!(body.contains("id: evt_stream_2"));
}

#[tokio::test]
async fn turn_event_stream_only_emits_events_for_requested_turn() {
    let (state, router, _pontia_home) = test_state("turn_scope").await;
    seed_session_events(&state).await;
    ingest(
        &state,
        event(
            "evt_turn_1",
            EventType::TurnStarted,
            "sess_stream_1",
            Some("turn_stream_1"),
            json!({"input":{"summary":"first"}}),
        ),
    )
    .await;
    ingest(
        &state,
        event(
            "evt_turn_1_done",
            EventType::TurnCompleted,
            "sess_stream_1",
            Some("turn_stream_1"),
            json!({"output":{"summary":"done"}}),
        ),
    )
    .await;
    ingest(
        &state,
        event(
            "evt_turn_2",
            EventType::TurnStarted,
            "sess_stream_1",
            Some("turn_stream_2"),
            json!({"input":{"summary":"second"}}),
        ),
    )
    .await;

    let (status, _, body) = stream_get(
        router,
        "/api/v1/sessions/sess_stream_1/turns/turn_stream_1/events/stream",
        Some(TOKEN),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("id: evt_turn_1"));
    assert!(!body.contains("id: evt_turn_2"));
    assert!(!body.contains("id: evt_stream_1"));
}

#[tokio::test]
async fn session_stream_follows_new_commits_after_replay() {
    let (state, _router, _home) = test_state("follow").await;
    seed_session_events(&state).await;
    let response = crate::common::http::router(state.clone())
        .oneshot(
            Request::get("/api/v1/sessions/sess_stream_1/events/stream?after=evt_stream_1")
                .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    async fn expect_frame(body: &mut Body, id: &str) {
        let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
            .into_data()
            .unwrap();
        let id_line = format!("id: {id}");
        assert!(
            std::str::from_utf8(&frame)
                .unwrap()
                .lines()
                .any(|line| line == id_line)
        );
    }
    expect_frame(&mut body, "evt_stream_2").await;
    assert!(
        tokio::time::timeout(Duration::from_millis(20), body.frame())
            .await
            .is_err()
    );
    state
        .control()
        .event_ingest_service()
        .ingest_reported_event(event(
            "new-turn",
            EventType::TurnStarted,
            "sess_stream_1",
            Some("turn_live"),
            json!({"input":{"summary":"live"}}),
        ))
        .await
        .unwrap();
    expect_frame(&mut body, "new-turn").await;
}

#[tokio::test]
async fn event_stream_rejects_cursor_outside_requested_scope() {
    let (state, router, _pontia_home) = test_state("invalid_cursor").await;
    seed_session_events(&state).await;
    ingest(
        &state,
        event(
            "evt_other_session",
            EventType::SessionCreated,
            "sess_other",
            None,
            json!({}),
        ),
    )
    .await;

    let (status, _, body) = stream_get(
        router,
        "/api/v1/sessions/sess_stream_1/events/stream?after=evt_other_session",
        Some(TOKEN),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("invalid_request"));
}

#[tokio::test]
async fn graceful_shutdown_closes_event_stream_without_waiting_for_timeout() {
    let (state, _router, _pontia_home) = test_state("shutdown_with_stream").await;
    seed_session_events(&state).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind listener");
    let addr = listener.local_addr().expect("local addr");
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    let shutdown = state.control().shutdown();

    let server = tokio::spawn(http::serve_with_shutdown_timeout(
        listener,
        crate::common::http::router(state),
        async move {
            let _ = shutdown_rx.await;
            shutdown.notify();
        },
        Duration::from_secs(5),
    ));

    let mut stream = tokio::net::TcpStream::connect(addr)
        .await
        .expect("connect sse client");
    stream
        .write_all(
            b"GET /api/v1/sessions/sess_stream_1/events/stream HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-token\r\n\r\n",
        )
        .await
        .expect("send request");

    let mut response = Vec::new();
    let mut buffer = [0_u8; 1024];
    loop {
        let read = stream.read(&mut buffer).await.expect("read response");
        assert!(read > 0, "server closed stream before headers");
        response.extend_from_slice(&buffer[..read]);
        if response.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    assert!(
        String::from_utf8_lossy(&response).starts_with("HTTP/1.1 200 OK"),
        "unexpected response: {}",
        String::from_utf8_lossy(&response)
    );

    shutdown_tx.send(()).expect("send shutdown");
    tokio::time::timeout(Duration::from_millis(500), server)
        .await
        .expect("server should stop promptly after closing the event stream")
        .expect("server task")
        .expect("server result");
}
