use super::common::test_app::TestApp;
use super::support::http::json_response;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::json;
use tower::ServiceExt;

#[tokio::test]
async fn peer_routes_require_matching_main_or_topic_session_credentials() {
    let app = TestApp::new().await;
    let router = app.router();
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id) VALUES
        ('a','Atlas','pi','default','test','s1'), ('b','Other','pi','default','test',NULL);
        INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES
        ('s1','pi','idle','bot','main:a:00000000-0000-0000-0000-000000000001'), ('helper','pi','idle','bot','helper:a:00000000-0000-0000-0000-000000000001'); UPDATE sessions SET session_token='pst_v1_' || session_id").execute(&app.db).await.unwrap();
    let reference = pontia_bot::identity::BotRole::new_topic_session_reference("a", "topic");
    sqlx::query(
        "INSERT INTO bot_topics(id,bot_id,title,session_ref) VALUES ('topic','a','Topic',?)",
    )
    .bind(&reference)
    .execute(&app.db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref,session_token) VALUES ('t1','pi','idle','bot',?,'pst_v1_t1')").bind(reference).execute(&app.db).await.unwrap();
    for (path, input) in [
        ("list", json!({})),
        ("send", json!({"to_bot_id":"b","message":"hello"})),
    ] {
        for (session, token, expected) in [
            ("s1", "wrong-token", StatusCode::UNAUTHORIZED),
            ("helper", "s1", StatusCode::FORBIDDEN),
            ("s1", "helper", StatusCode::FORBIDDEN),
            ("s1", "s1", StatusCode::OK),
            ("t1", "t1", StatusCode::OK),
        ] {
            let request = Request::post(format!("/local/bot/peer/{path}"))
                .header("Content-Type", "application/json")
                .header("authorization", format!("Bearer pst_v1_{token}"))
                .body(Body::from(
                    json!({"session_id":session,"input":input}).to_string(),
                ))
                .unwrap();
            let (status, body) =
                json_response(router.clone().oneshot(request).await.unwrap()).await;
            assert_eq!(status, expected, "{body}");
            if status == StatusCode::OK {
                if path == "list" {
                    assert!(
                        body["data"]["bots"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|bot| bot["bot_id"] == "b")
                    );
                } else {
                    assert_eq!(body["data"]["from_bot_id"], "a");
                    assert_eq!(
                        body["data"]["from_topic_id"],
                        json!((session == "t1").then_some("topic"))
                    );
                }
            }
        }
    }
}
