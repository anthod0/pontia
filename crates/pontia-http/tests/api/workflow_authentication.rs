use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::support::http::json_response;
use crate::common::test_app::TestApp;

const COMMAND_PATHS: [&str; 3] = [
    "/api/v1/workflows",
    "/api/v1/workflow/submissions",
    "/api/v1/workflow/terminate",
];

async fn post(app: &TestApp, path: &str, authorization: Option<&str>) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(authorization) = authorization {
        request = request.header(header::AUTHORIZATION, authorization);
    }
    let response = app
        .router()
        .oneshot(request.body(Body::from("{}")).unwrap())
        .await
        .unwrap();
    json_response(response).await
}

#[tokio::test]
async fn workflow_commands_require_authentication_before_payload_validation() {
    for token in [Some("test-token".to_owned()), None] {
        let app = TestApp::builder()
            .external_api_token(token.clone())
            .build()
            .await;
        for path in COMMAND_PATHS {
            for authorization in [None, Some("Bearer wrong-token"), Some("Bearer test-token")] {
                if token.is_some() && authorization == Some("Bearer test-token") {
                    continue;
                }
                let (status, body) = post(&app, path, authorization).await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}: {body}");
                assert_eq!(body["error"]["code"], "authentication_failed");
                assert_eq!(body["data"], Value::Null);
                assert_eq!(body["meta"], json!({}));
            }
        }
    }
}

#[tokio::test]
async fn workflow_commands_return_the_api_envelope_for_invalid_payloads() {
    let app = TestApp::builder().build().await;
    for path in COMMAND_PATHS {
        let (status, body) = post(&app, path, Some("Bearer test-token")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}: {body}");
        assert_eq!(body["error"]["code"], "invalid_request");
        assert_eq!(body["data"], Value::Null);
        assert_eq!(body["meta"], json!({}));
    }
}

async fn bot_post(
    app: &TestApp,
    path: &str,
    token: Option<&str>,
    input: &Value,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/bot/workflow/{path}"))
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = token {
        request = request.header(pontia_bot::identity::TOOL_TOKEN_HEADER, token);
    }
    json_response(
        app.router()
            .oneshot(request.body(Body::from(input.to_string())).unwrap())
            .await
            .unwrap(),
    )
    .await
}

#[tokio::test]
async fn bot_workflow_operations_are_bound_to_the_authenticated_application() {
    let app = TestApp::new().await;
    let _origin = super::workflow_submission::seed_running_workflow(&app).await;
    sqlx::raw_sql("UPDATE sessions SET application_id='bot', application_ref='alpha:launch' WHERE session_id='sess_http_submit';
        INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES ('other','generic','busy','bot','beta:launch'), ('retired','pi','exited','bot','alpha:old');
        INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id,tool_token) VALUES
        ('alpha','Alpha','pi','default','model','sess_http_submit','alpha-token'),
        ('beta','Beta','generic','default','model','other','beta-token');").execute(&app.db).await.unwrap();
    app.state.control().agent_profiles().create(serde_json::from_value(json!({
        "profile_id":"writer", "name":"Writer", "client_type":"codex","client_key":"default","model":"writer-model"
    })).unwrap(), None).await.unwrap();
    let run = json!({"session_id":"sess_http_submit","workflow_id":"wf_alpha","title":"Bot task","cwd":app.workspace().path(),
        "nodes":[{"phase":"Build","title":"Build","instructions":"Work","output":"out.md","execution_profile_id":"writer"}]});
    for token in [None, Some("beta-token")] {
        assert_eq!(
            bot_post(&app, "run", token, &run).await.0,
            StatusCode::FORBIDDEN
        );
    }
    let mut forged = run.clone();
    forged["target"] = json!({"application_id":"bot", "target_id":"beta"});
    assert_eq!(
        bot_post(&app, "run", Some("alpha-token"), &forged).await.0,
        StatusCode::BAD_REQUEST
    );
    let mut retired = run.clone();
    retired["session_id"] = json!("retired");
    assert_eq!(
        bot_post(&app, "run", Some("alpha-token"), &retired).await.0,
        StatusCode::FORBIDDEN
    );
    let (status, body) = bot_post(&app, "run", Some("alpha-token"), &run).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let owner: (String, String, String) = sqlx::query_as("SELECT target_kind,target_application_id,target_id FROM workflows WHERE workflow_id='wf_alpha'").fetch_one(&app.db).await.unwrap();
    assert_eq!(owner, ("application".into(), "bot".into(), "alpha".into()));

    let caller = json!({"session_id":"sess_http_submit"});
    let other = json!({"session_id":"other"});
    for (token, session, expected) in [
        ("alpha-token", &caller, vec!["wf_alpha"]),
        ("beta-token", &other, vec![]),
    ] {
        let (status, data) = bot_post(&app, "list", Some(token), session).await;
        assert_eq!(status, StatusCode::OK, "{data}");
        let ids: Vec<_> = data["data"]["workflows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w["workflow_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, expected);
    }
    for action in ["context", "detail", "timeline", "pause", "resume"] {
        let path = format!("wf_alpha/{action}");
        assert_eq!(
            bot_post(&app, &path, Some("beta-token"), &other).await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            bot_post(
                &app,
                &format!("wf_http_submit/{action}"),
                Some("alpha-token"),
                &caller
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
    }
    for (action, expected) in [
        ("context", "running"),
        ("pause", "paused"),
        ("resume", "running"),
    ] {
        let (status, data) = bot_post(
            &app,
            &format!("wf_alpha/{action}"),
            Some("alpha-token"),
            &caller,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{data}");
        let workflow = if action == "context" {
            &data["data"]["context"]["workflow"]
        } else {
            &data["data"]["workflow"]
        };
        assert_eq!(workflow["state"], expected);
    }
}
