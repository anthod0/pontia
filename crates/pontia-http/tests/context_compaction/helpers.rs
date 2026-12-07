use super::fixture::*;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use pontia_core::Error;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn seed_bot(fixture: &Fixture) {
    fixture.seed().await;
    sqlx::query(
        r#"INSERT INTO sessions(session_id,client_type,state,application_id,application_ref)
        VALUES ('bot-session','compaction-test','idle','bot','main:bot:00000000-0000-0000-0000-000000000001');
        INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id)
        VALUES ('bot','Bot','compaction-test','default','test','bot-session'); UPDATE sessions SET session_token='pst_v1_bot-token' WHERE session_id='bot-session';
        INSERT INTO bot_helpers(reference,bot_id,session_id) VALUES ('helper:bot:00000000-0000-0000-0000-000000000001','bot','session');"#,
    )
    .execute(&fixture.state.db())
    .await
    .unwrap();
}

async fn compact(fixture: &Fixture, token: &str) -> (StatusCode, Value) {
    let response = crate::common::http::router(fixture.state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/local/bot/helper")
                .header("Content-Type", "application/json")
                .header("authorization", format!("Bearer pst_v1_{token}"))
                .body(Body::from(
                    json!({
                        "session_id":"bot-session",
                        "command":{"action":"compact", "input":{"session_id":"session"}}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn helper_compaction_authenticates_then_returns_the_native_operation_receipt() {
    let fixture = Fixture::new(&SPEC, true).await;
    seed_bot(&fixture).await;
    assert_eq!(
        compact(&fixture, "wrong-token").await.0,
        StatusCode::UNAUTHORIZED
    );
    assert!(fixture.channel.operations.lock().unwrap().is_empty());
    for state in ["idle", "interrupted"] {
        fixture.set_state(state).await;
        let (status, body) = compact(&fixture, "bot-token").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["data"]["accepted"], true);
        let operation = body["data"]["operation_id"].as_str().unwrap();
        assert!(!operation.is_empty());
        assert_eq!(
            fixture.channel.operations.lock().unwrap().last().unwrap(),
            operation
        );
        assert_eq!(
            fixture
                .state
                .control()
                .queries()
                .get_session("session")
                .await
                .unwrap()
                .unwrap()
                .state,
            state
        );
    }
    assert_eq!(fixture.channel.operations.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn helper_compaction_preserves_capability_state_and_unknown_errors() {
    let fixture = Fixture::new(&UNSUPPORTED, true).await;
    seed_bot(&fixture).await;
    let (status, body) = compact(&fixture, "bot-token").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "unsupported");
    assert!(fixture.channel.operations.lock().unwrap().is_empty());

    let fixture = Fixture::new(&SPEC, true).await;
    seed_bot(&fixture).await;
    for state in ["busy", "exited"] {
        fixture.set_state(state).await;
        let (status, body) = compact(&fixture, "bot-token").await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["error"]["code"], "state_conflict");
    }
    assert!(fixture.channel.operations.lock().unwrap().is_empty());
    let fixture = Fixture::new(&SPEC, true).await;
    seed_bot(&fixture).await;
    *fixture.channel.error.lock().unwrap() = Some(Error::ControlUnknown("receipt lost".into()));
    let (status, body) = compact(&fixture, "bot-token").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "control_unknown");
    assert_eq!(fixture.channel.operations.lock().unwrap().len(), 1);
}
