use crate::common::test_app::TestApp;
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::{Arc, Mutex as StdMutex},
};

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use pontia_agent_control::{AgentBindingService, EventIngestService, UpsertAgentBindingRequest};
use pontia_application::AppState;
use pontia_client_pi::raw_transcripts::{PiJsonlV2Cursor, TimelineBoundaryRelation};
use pontia_core::domain::{
    EventSource, EventType, ProjectionState, ReportedEvent, TimelineBoundary,
};
use serde_json::{Value, json};
use tempfile::tempdir;
use tower::ServiceExt;
use tracing::instrument::WithSubscriber;
use tracing_subscriber::fmt::MakeWriter;

const TOKEN: &str = "test-token";

mod branch_replay;
mod opencode_fixture;
mod runtime_history;
mod session_messages;
mod timeline_boundaries;
mod timeline_queries;
mod timeline_reading;
mod turn_tree;

#[derive(Clone, Default)]
struct CapturedLogWriter(Arc<StdMutex<Vec<u8>>>);

impl CapturedLogWriter {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl Write for CapturedLogWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'writer> MakeWriter<'writer> for CapturedLogWriter {
    type Writer = Self;

    fn make_writer(&'writer self) -> Self::Writer {
        self.clone()
    }
}

async fn test_state() -> (AppState, tempfile::TempDir) {
    TestApp::builder()
        .database_name("raw-transcript-api.db")
        .external_api_token(Some(TOKEN.to_string()))
        .build_state()
        .await
}

async fn get_json(state: AppState, uri: &str) -> (StatusCode, Value) {
    let response = crate::common::http::router(state)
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

async fn post_internal_event(state: AppState, body: Value) -> (StatusCode, Value) {
    crate::common::reporting::report_fact(state, body).await
}

async fn seed_session_for_client(state: &AppState, session_id: &str, client_type: &str) {
    let service = EventIngestService::for_projection_tests(state.db())
        .with_clients(crate::common::clients::clients());
    service
        .ingest_reported_event(ReportedEvent::new(
            format!("evt_{session_id}_created"),
            session_id.to_string(),
            None,
            EventSource::AgentAdapter,
            client_type.to_string(),
            EventType::SessionCreated,
            json!({}),
        ))
        .await
        .unwrap();
}

async fn seed_session(state: &AppState, session_id: &str) {
    seed_session_for_client(state, session_id, "pi").await;
    sqlx::query("INSERT INTO session_runtimes(runtime_id,session_id,role,state,created_at) VALUES ('runtime_' || ?,?,'pi_tui','running',strftime('%Y-%m-%dT%H:%M:%fZ','now'))").bind(session_id).bind(session_id).execute(&state.db()).await.unwrap();
}

async fn precreate_turn_if_missing(state: &AppState, session_id: &str, turn_id: &str) {
    let service = EventIngestService::for_projection_tests(state.db())
        .with_clients(crate::common::clients::clients());
    if service.get_turn(turn_id).await.unwrap().is_some() {
        return;
    }
    service
        .ingest_reported_event(ReportedEvent::new(
            format!("evt_precreate_{turn_id}"),
            session_id.to_string(),
            Some(turn_id.to_string()),
            EventSource::ExternalApi,
            "pi".to_string(),
            EventType::TurnCreated,
            json!({}),
        ))
        .await
        .unwrap();
}

async fn post_pi_turn_event(
    state: AppState,
    session_id: &str,
    turn_id: &str,
    _event_id: &str,
    event_type: &str,
    timeline_anchor: Value,
) {
    if event_type == "turn.started" {
        precreate_turn_if_missing(&state, session_id, turn_id).await;
    }
    let (status, body) = post_internal_event(
        state,
        json!({
            "session_id": session_id,
            "turn_id": turn_id,
            "type": event_type,
            "data": {
                "runtime_id": format!("runtime_{session_id}"),
                "timeline_anchor": timeline_anchor,
            }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
}
