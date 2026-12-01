use super::*;
use axum::{
    Json, Router,
    extract::{Path, State},
    response::IntoResponse,
    routing::get,
};
use pontia_agent_control::clients::ClientRegistry;
use pontia_client_opencode::service::{ServiceManager, ServiceStarter};
use std::{collections::HashMap, sync::Arc};
use tokio::sync::Mutex;

#[derive(Clone)]
struct NativeState {
    sessions: Arc<Mutex<HashMap<String, Value>>>,
    messages: Arc<Mutex<HashMap<String, Vec<Value>>>>,
}

#[derive(Clone)]
struct NoopStarter;

impl ServiceStarter for NoopStarter {
    fn start<'a>(&'a self) -> pontia_agent_control::client_contract::ClientOperation<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}

async fn info() -> Json<Value> {
    Json(json!({"data":{"version":"2.4.3","pid":std::process::id(),"urls":[]}}))
}

async fn session(
    State(state): State<NativeState>,
    Path(native): Path<String>,
) -> axum::response::Response {
    match state.sessions.lock().await.get(&native).cloned() {
        Some(session) => Json(json!({"data":session})).into_response(),
        None => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}

async fn messages(State(state): State<NativeState>, Path(native): Path<String>) -> Json<Value> {
    Json(json!({
        "data":state.messages.lock().await.get(&native).cloned().unwrap_or_default(),
        "cursor":{},
    }))
}

async fn fixture() -> (
    AppState,
    tempfile::TempDir,
    tempfile::TempDir,
    NativeState,
    tokio::task::JoinHandle<()>,
) {
    let native = NativeState {
        sessions: Default::default(),
        messages: Default::default(),
    };
    let router = Router::new()
        .route("/api/info", get(info))
        .route("/api/session/{native}", get(session))
        .route("/api/session/{native}/message", get(messages))
        .with_state(native.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let state_root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(state_root.path().join("opencode")).unwrap();
    std::fs::write(
        state_root.path().join("opencode/service.json"),
        json!({"id":"fixture","version":"2.4.3","url":url,"pid":std::process::id()}).to_string(),
    )
    .unwrap();
    let mut clients = ClientRegistry::default();
    clients.register(pontia_client_opencode::registration_with_manager(
        ServiceManager::new(state_root.path().into(), Arc::new(NoopStarter)),
    ));
    let (state, pontia_home) = TestApp::builder()
        .clients(clients)
        .external_api_token(Some(TOKEN.into()))
        .build_state()
        .await;
    (state, pontia_home, state_root, native, server)
}

async fn turn_event(
    state: &AppState,
    session: &str,
    turn: &str,
    event_type: EventType,
    anchor: &str,
) {
    if event_type == EventType::TurnStarted {
        precreate_turn_if_missing(state, session, turn).await;
    }
    state
        .control()
        .event_ingest_service()
        .ingest_reported_event(ReportedEvent::new(
            format!("evt_{turn}_{event_type}"),
            session.into(),
            Some(turn.into()),
            EventSource::AgentAdapter,
            "opencode".to_string(),
            event_type,
            json!({
                "native_turn_id":format!("exec:{turn}"),
                "opencode_history_anchor":anchor,
            }),
        ))
        .await
        .unwrap();
}

async fn post(state: AppState, path: &str, input: Value) -> (StatusCode, Value) {
    let response = crate::common::http::router(state)
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(path)
                .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(input.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn client_independent_raw_transcript_routes_use_opencode_http_history() {
    let (state, _pontia_home, _service_root, native, server) = fixture().await;
    let session_id = "sess_opencode_http_history";
    let native_id = "ses_fixture";
    seed_session_for_client(&state, session_id, "opencode").await;
    AgentBindingService::new(state.db())
        .upsert_binding(UpsertAgentBindingRequest {
            session_id: session_id.into(),
            client_type: "opencode".into(),
            launch_cwd: "/fixture".into(),
            client_session_key: native_id.into(),
            client_session_file: None,
            metadata: json!({}),
        })
        .await
        .unwrap();
    native.sessions.lock().await.insert(
        native_id.into(),
        json!({
            "id":native_id,"time":{"created":1,"updated":9},"location":{"directory":"/fixture"},
        }),
    );
    native.messages.lock().await.insert(native_id.into(), vec![
        json!({"id":"msg_user","type":"user","text":"question","time":{"created":1000}}),
        json!({"id":"msg_compaction","type":"compaction","status":"completed","reason":"auto","summary":"checkpoint","time":{"created":1500}}),
        json!({"id":"msg_assistant","type":"assistant","agent":"build","model":{"providerID":"openai","id":"test"},"content":[
            {"type":"text","text":"answer"},
            {"type":"tool","id":"call_read","name":"read","state":{"status":"completed","input":{"path":"file.txt"},"content":[{"type":"text","text":"contents"}]},"time":{"created":1600,"completed":1700}}
        ],"time":{"created":1500,"completed":1800}}),
        json!({"id":"msg_idle","type":"idle","outcome":"succeeded","time":{"created":2000}}),
    ]);
    turn_event(
        &state,
        session_id,
        "turn_fixture",
        EventType::TurnStarted,
        "msg_user",
    )
    .await;
    turn_event(
        &state,
        session_id,
        "turn_fixture",
        EventType::TurnCompleted,
        "msg_idle",
    )
    .await;

    let (status, timeline) = get_json(
        state.clone(),
        &format!("/api/v1/sessions/{session_id}/turns/timeline?direction=forward"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{timeline:?}");
    assert_eq!(
        timeline["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["kind"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "user",
            "context_compaction",
            "assistant",
            "tool_call",
            "tool_result"
        ]
    );

    let (status, messages) = post(
        state.clone(),
        "/api/v1/sessions/messages/read",
        json!({"session_id":session_id}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{messages:?}");
    assert_eq!(messages["data"]["items"][0]["kind"], "user");
    for endpoint in ["history", "updates"] {
        let (status, body) = get_json(
            state.clone(),
            &format!("/api/v1/sessions/{session_id}/turns/tree/{endpoint}"),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body:?}");
        assert!(body["data"]["groups"][0]["items"].as_array().unwrap().len() >= 4);
    }
    server.abort();
}
