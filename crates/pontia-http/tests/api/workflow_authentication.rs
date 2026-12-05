use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::support::http::json_response;
use crate::common::test_app::TestApp;

const COMMAND_PATHS: [&str; 3] = [
    "/local/workflows",
    "/local/workflows/block",
    "/local/workflows/wf_http_node/nodes/build/messages",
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

#[tokio::test]
async fn session_workflow_relationship_requires_dashboard_authentication() {
    let app = TestApp::new().await;
    let response = app
        .router()
        .oneshot(
            Request::get("/api/v1/sessions/session/workflow")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

async fn bot_post(
    app: &TestApp,
    path: &str,
    token: Option<&str>,
    input: &Value,
) -> (StatusCode, Value) {
    let uri = if path == "run" {
        "/local/workflows".into()
    } else if let Some(query) = path.strip_prefix("list") {
        format!("/local/workflows{query}")
    } else {
        format!("/local/workflows/{path}")
    };
    let session_id = input
        .get("_session_id")
        .or_else(|| input.get("session_id"))
        .and_then(Value::as_str)
        .unwrap();
    let mut payload = input.clone();
    payload.as_object_mut().unwrap().remove("_session_id");
    let method = if path.ends_with("/context") || path.starts_with("list") {
        "GET"
    } else if path.ends_with("/definition") {
        "PATCH"
    } else {
        "POST"
    };
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(pontia_bot::identity::TOOL_SESSION_HEADER, session_id)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = token {
        request = request.header(pontia_bot::identity::TOOL_TOKEN_HEADER, token);
    }
    json_response(
        app.router()
            .oneshot(request.body(Body::from(payload.to_string())).unwrap())
            .await
            .unwrap(),
    )
    .await
}

#[tokio::test]
async fn bot_workflow_operations_are_bound_to_the_authenticated_application() {
    let app = TestApp::new().await;
    let _origin = super::workflow_block::seed_running_workflow(&app).await;
    sqlx::raw_sql("UPDATE sessions SET application_id='bot', application_ref='alpha:launch' WHERE session_id='sess_http_node';
        INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES ('other','generic','busy','bot','beta:launch'), ('retired','pi','exited','bot','alpha:old');
        INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id,tool_token) VALUES
        ('alpha','Alpha','pi','default','model','sess_http_node','alpha-token'),
        ('beta','Beta','generic','default','model','other','beta-token');").execute(&app.db).await.unwrap();
    for (method, path) in [
        ("GET", "/api/v1/workflows"),
        ("GET", "/api/v1/sessions/sess_http_node/workflow"),
        ("GET", "/api/v1/workflows/wf_http_node/context"),
        ("POST", "/api/v1/workflows/wf_http_node/pause"),
        ("POST", "/api/v1/workflows/wf_http_node/resume"),
        ("POST", "/api/v1/workflows/wf_http_node/cancel"),
        ("POST", "/local/workflows/block"),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::AUTHORIZATION, "Bearer test-token")
            .header(pontia_bot::identity::TOOL_TOKEN_HEADER, "alpha-token")
            .header(pontia_bot::identity::TOOL_SESSION_HEADER, "sess_http_node")
            .body(Body::empty())
            .unwrap();
        let response = app.router().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
    app.state.control().agent_profiles().create(serde_json::from_value(json!({
        "profile_id":"writer", "name":"Writer", "client_type":"codex","client_key":"default","model":"writer-model"
    })).unwrap(), None).await.unwrap();
    let run = json!({"session_id":"sess_http_node","workflow_id":"wf_alpha","title":"Bot task","cwd":app.workspace().path(),
    "nodes":[
        {"id":"build","phase":"Build","title":"Build","instructions":"Work","execution_profile_id":"writer"},
        {"id":"review","phase":"Review","title":"Review","instructions":"Review","execution_profile_id":"writer","depends_on":["build"]}
    ]});
    for (token, expected) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some("beta-token"), StatusCode::FORBIDDEN),
    ] {
        assert_eq!(bot_post(&app, "run", token, &run).await.0, expected);
    }
    let mut impersonated = run.clone();
    impersonated["session_id"] = json!("other");
    let response = app
        .router()
        .oneshot(
            Request::post("/local/workflows")
                .header(header::CONTENT_TYPE, "application/json")
                .header(pontia_bot::identity::TOOL_TOKEN_HEADER, "alpha-token")
                .header(pontia_bot::identity::TOOL_SESSION_HEADER, "sess_http_node")
                .body(Body::from(impersonated.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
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

    let caller = json!({"session_id":"sess_http_node"});
    let other = json!({"session_id":"other"});
    let (status, data) = bot_post(&app, "list", Some("alpha-token"), &caller).await;
    assert_eq!(status, StatusCode::OK, "{data}");
    assert_eq!(data["data"]["workflows"].as_array().unwrap().len(), 1);
    assert_eq!(data["data"]["workflows"][0]["workflow_id"], "wf_alpha");
    let (status, data) = bot_post(&app, "list?bot_id=beta", Some("alpha-token"), &caller).await;
    assert_eq!(status, StatusCode::OK, "{data}");
    assert_eq!(data["data"]["workflows"], json!([]));
    for action in [
        "context",
        "pause",
        "resume",
        "definition",
        "cancel",
        "nodes/build/messages",
    ] {
        let path = format!("wf_alpha/{action}");
        assert_eq!(
            bot_post(&app, &path, Some("beta-token"), &other).await.0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            bot_post(
                &app,
                &format!("wf_http_node/{action}"),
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

    let edit = json!({
        "_session_id": "sess_http_node",
        "expected_revision": 1,
        "update_nodes": [{"id": "review", "title": "Revised review"}]
    });
    bot_post(&app, "wf_alpha/pause", Some("alpha-token"), &caller).await;
    let (status, data) = bot_post(&app, "wf_alpha/definition", Some("alpha-token"), &edit).await;
    assert_eq!(status, StatusCode::OK, "{data}");
    assert_eq!(data["data"]["workflow"]["definition_revision"], 2);
    let (status, data) = bot_post(&app, "wf_alpha/cancel", Some("alpha-token"), &caller).await;
    assert_eq!(status, StatusCode::OK, "{data}");
    assert_eq!(data["data"]["workflow"]["state"], "cancelled");
}

#[tokio::test]
async fn bot_message_is_attributed_and_idempotent_on_the_owned_node() {
    let app = TestApp::new().await;
    let _peer = super::workflow_block::seed_running_workflow(&app).await;
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref)
        VALUES ('operator','generic','busy','bot','owner:launch'), ('worker','pi','busy','workflow','worker');
        INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id,tool_token) VALUES
        ('owner','Owner','generic','default','model','operator','owner-token');
        UPDATE workflows SET target_kind='application',target_application_id='bot',target_id='owner' WHERE workflow_id='wf_http_node';
        UPDATE workflow_nodes SET session_id='worker' WHERE node_id='node_http_node';
        INSERT INTO turns(turn_id,session_id,state) VALUES ('active','worker','running')").execute(&app.db).await.unwrap();
    let path = "/local/workflows/wf_http_node/nodes/current/messages";
    for (message, status) in [
        (json!({"message":"  "}), StatusCode::BAD_REQUEST),
        (
            json!({"message":"extra","source":"user"}),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let request = Request::post(path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(pontia_bot::identity::TOOL_TOKEN_HEADER, "owner-token")
            .header(pontia_bot::identity::TOOL_SESSION_HEADER, "operator")
            .body(Body::from(message.to_string()))
            .unwrap();
        assert_eq!(
            app.router().oneshot(request).await.unwrap().status(),
            status
        );
    }
    for _ in 0..2 {
        let request = Request::post(path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(pontia_bot::identity::TOOL_TOKEN_HEADER, "owner-token")
            .header(pontia_bot::identity::TOOL_SESSION_HEADER, "operator")
            .header("Idempotency-Key", "message-one")
            .body(Body::from(json!({"message":"revise"}).to_string()))
            .unwrap();
        let (status, body) = json_response(app.router().oneshot(request).await.unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            body["data"],
            json!({"workflow_id":"wf_http_node","node_id":"current","session_id":"worker","delivery":"queued"})
        );
    }
    let messages: Vec<String> =
        sqlx::query_scalar("SELECT input_summary FROM inbox_messages WHERE session_id='worker'")
            .fetch_all(&app.db)
            .await
            .unwrap();
    assert_eq!(messages, ["Source: Bot\n\nrevise"]);
}
