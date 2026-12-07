use super::{
    common::{
        generic_client::GenericClientTestScope,
        test_app::{TestApp, workspace_id},
    },
    support::http::post_json,
};
use axum::http::StatusCode;
use pontia_core::domain::EventType;
use serde_json::{Value, json};

#[tokio::test]
async fn reload_exits_a_busy_bot_runtime() {
    let scope = GenericClientTestScope::new().await;
    let app = TestApp::new().await;
    let (status, body) = post_json(
        app.state.clone(),
        "/api/v1/sessions",
        json!({
            "client_type":"generic","workspace_id":workspace_id(&app.state).await,
            "initial_task":{"input":"working"}
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let session = body["data"]["session"]["session_id"].as_str().unwrap();
    let runtime = scope.runtime_handle(&app.state, session).await;
    assert!(scope.is_runtime_alive(&runtime));
    let events = app.state.control().event_ingest_service();
    events
        .report_client_fact(session, Some(&runtime), EventType::SessionReady, json!({}))
        .await
        .unwrap();
    events
        .report_fact(pontia_agent_control::ReportedFact {
            session_id: session.into(),
            turn_id: Some(
                body["data"]["initial_turn"]["turn_id"]
                    .as_str()
                    .unwrap()
                    .into(),
            ),
            report_key: None,
            fact_type: EventType::TurnStarted,
            data: json!({"runtime_id":runtime}),
        })
        .await
        .unwrap();
    sqlx::query("INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id) VALUES ('a','A','generic','test','model',?)")
        .bind(session).execute(&app.db).await.unwrap();

    let report_exit = async {
        while scope.is_runtime_alive(&runtime) {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        events
            .report_client_fact(session, Some(&runtime), EventType::SessionExited, json!({}))
            .await
            .unwrap();
    };
    let request = post_json(app.state.clone(), "/api/v1/bots/a/reload", Value::Null);
    let ((status, body), ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(request, report_exit)
    })
    .await
    .unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    let current: Option<String> =
        sqlx::query_scalar("SELECT current_session_id FROM bots WHERE bot_id='a'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(current, None);
}
