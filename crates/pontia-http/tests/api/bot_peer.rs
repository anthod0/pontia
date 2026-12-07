use super::common::test_app::TestApp;
use super::support::http::json_response;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::json;
use tower::ServiceExt;

#[tokio::test]
async fn peer_routes_require_main_session_credentials() {
    let app = TestApp::new().await;
    let router = app.router();
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id,tool_token) VALUES
        ('a','Atlas','pi','default','test','s1','tool-token'), ('b','Other','pi','default','test',NULL,'other-token');
        INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES
        ('s1','pi','idle','bot','a:launch'), ('helper','pi','idle','bot','helper:a:task')").execute(&app.db).await.unwrap();
    for (path, input) in [
        ("list", json!({})),
        ("send", json!({"to_bot_id":"b","message":"hello"})),
    ] {
        for (session, token, expected) in [
            ("s1", "wrong-token", StatusCode::FORBIDDEN),
            ("helper", "tool-token", StatusCode::FORBIDDEN),
            ("s1", "tool-token", StatusCode::OK),
        ] {
            let request = Request::post(format!("/local/bot/peer/{path}"))
                .header("Content-Type", "application/json")
                .header(pontia_bot::identity::TOOL_TOKEN_HEADER, token)
                .body(Body::from(
                    json!({"session_id":session,"input":input}).to_string(),
                ))
                .unwrap();
            let (status, body) =
                json_response(router.clone().oneshot(request).await.unwrap()).await;
            assert_eq!(status, expected, "{body}");
            if status == StatusCode::OK {
                if path == "list" {
                    assert_eq!(body["data"]["bots"][0]["bot_id"], "b");
                } else {
                    assert_eq!(body["data"]["from_bot_id"], "a");
                }
            }
        }
    }
}
