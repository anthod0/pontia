use super::{
    common::test_app::TestApp,
    support::http::{get_json, json_response},
};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use pontia_core::SessionMode;
use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt};
use tower::ServiceExt;

const URL: &str = "/api/v1/mcp-servers";

async fn call(app: &TestApp, method: &str, url: &str, body: Value, status: u16) -> Value {
    let request = Request::builder()
        .method(method)
        .uri(url)
        .header("authorization", "Bearer test-token")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.router().oneshot(request).await.unwrap();
    assert_eq!(response.headers()["cache-control"], "no-store");
    let (code, value) = json_response(response).await;
    assert_eq!(code, status, "{value}");
    assert!(!value.to_string().contains("private-token"));
    assert!(!value.to_string().contains("secret_id"));
    value
}

async fn create(app: &TestApp, input: Value) -> String {
    let saved = call(app, "POST", URL, input, 201).await;
    format!(
        "{URL}/{}",
        saved["data"]["mcp_server"]["id"].as_str().unwrap()
    )
}

async fn workspaces(app: &TestApp) {
    for id in ["wks_a", "wks_b"] {
        let path = app.workspace().path().join(id);
        fs::create_dir(&path).unwrap();
        sqlx::query(
            "INSERT INTO workspaces (workspace_id,canonical_path,display_path) VALUES (?1,?2,?2)",
        )
        .bind(id)
        .bind(path.to_str().unwrap())
        .execute(&app.db)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn secrets_stay_private_through_edits_and_removal() {
    let app = TestApp::new().await;
    let mut input = json!({"name":"tools","transport":"stdio","command":"node","args":["main.js"],
        "env":{"TOKEN":{"kind":"secret","value":"private-token"},"MODE":{"kind":"plain","value":"dev"}}});
    let url = create(&app, input.clone()).await;
    let dir = app.pontia_home().path().join("mcp-secrets");
    let raw: String = sqlx::query_scalar("SELECT env_json FROM mcp_servers")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert!(!raw.contains("private-token"));
    let data: Value = serde_json::from_str(&raw).unwrap();
    let file = dir.join(data["TOKEN"]["secret_id"].as_str().unwrap());
    assert_eq!(
        fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        get_json(app.state.clone(), "/api/v1/secrets").await.1["data"]["secrets"],
        json!([])
    );
    let list = call(&app, "GET", URL, Value::Null, 200).await;
    assert_eq!(
        list["data"]["mcp_servers"][0]["env"]["TOKEN"],
        json!({"kind":"secret","is_set":true})
    );
    input["env"]["TOKEN"] = json!({"kind":"keep"});
    call(&app, "PUT", &url, input.clone(), 200).await;
    assert_eq!(fs::read_to_string(&file).unwrap(), "private-token");
    input["env"]["TOKEN"] = json!({"kind":"secret","value":"private-token-2"});
    call(&app, "PUT", &url, input.clone(), 200).await;
    assert!(!file.exists());
    let file = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    assert_eq!(fs::read_to_string(&file).unwrap(), "private-token-2");
    let writer = app.db.begin_with("BEGIN IMMEDIATE").await.unwrap();
    let service = app.state.control().mcp_servers();
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        service.resolve_session_mcp_servers("w", "codex", SessionMode::Default),
    )
    .await
    .expect("resolution should not wait for a writer")
    .unwrap();
    writer.rollback().await.unwrap();
    assert_eq!(result.servers[0].env["TOKEN"], "private-token-2");
    assert_eq!(result.servers[0].env["MODE"], "dev");
    input["env"]["TOKEN"] = json!({"kind":"clear"});
    call(&app, "PUT", &url, input, 200).await;
    assert!(!file.exists());
    call(&app, "DELETE", &url, Value::Null, 200).await;
    call(&app, "GET", &url, Value::Null, 404).await;
}

#[tokio::test]
async fn rejects_unauthorized_and_malformed_requests_without_echoing_values() {
    let app = TestApp::new().await;
    let response = app
        .router()
        .oneshot(Request::get(URL).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(response.headers()["cache-control"], "no-store");
    for invalid in [
        json!({"workspace_ids":[],"enabled":false}),
        json!({"clients":[]}),
        json!({"workspace_ids":["missing"]}),
        json!({"env":{"KEY":{"kind":"keep"}}}),
        json!({"env":{"KEY":{"kind":"secret","secret_id":"private-token"}}}),
        json!({"transport":"private-token"}),
    ] {
        let mut input = json!({"name":"tools","transport":"stdio","command":"x"});
        input
            .as_object_mut()
            .unwrap()
            .extend(invalid.as_object().unwrap().clone());
        call(&app, "POST", URL, input, 400).await;
    }
}

#[tokio::test]
async fn conflicts_require_both_dimensions_and_are_checked_on_enable_and_update() {
    let app = TestApp::new().await;
    workspaces(&app).await;
    let input = json!({"name":"tools","transport":"stdio","command":"x","workspace_ids":["wks_a"],"clients":["pi"]});
    create(&app, input.clone()).await;
    let mut other = input.clone();
    other["clients"] = json!(["codex"]);
    let url = create(&app, other).await;
    call(&app, "PUT", &url, input.clone(), 409).await;
    let mut other = input;
    other["workspace_ids"] = json!(["wks_b"]);
    create(&app, other.clone()).await;
    other["workspace_ids"] = Value::Null;
    other["enabled"] = json!(false);
    let disabled = create(&app, other).await;
    let failure = call(&app, "PATCH", &disabled, json!({"enabled":true}), 409).await;
    assert_eq!(failure["error"]["code"], "mcp_scope_conflict");
    let service = app.state.control().mcp_servers();
    let result = service
        .resolve_session_mcp_servers("wks_b", "codex", SessionMode::Default)
        .await
        .unwrap();
    assert!(result.servers.is_empty());
    assert_eq!(
        service
            .resolve_session_mcp_servers("wks_a", "codex", SessionMode::Default)
            .await
            .unwrap()
            .servers
            .len(),
        1
    );
}

#[tokio::test]
async fn workspace_soft_delete_disables_last_binding_and_preserves_secrets() {
    let app = TestApp::new().await;
    workspaces(&app).await;
    let mut input = json!({"name":"tools","transport":"http","url":"https://example.org","workspace_ids":["wks_a","wks_b"],"headers":{"Authorization":{"kind":"secret","value":"private-token"}}});
    let url = create(&app, input.clone()).await;
    for (id, remaining, enabled) in [
        ("wks_a", json!(["wks_b"]), true),
        ("wks_b", json!([]), false),
    ] {
        let response = app
            .router()
            .oneshot(
                Request::delete(format!("/api/v1/workspaces/{id}"))
                    .header("authorization", "Bearer test-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let detail = call(&app, "GET", &url, Value::Null, 200).await;
        assert_eq!(detail["data"]["mcp_server"]["workspace_ids"], remaining);
        assert_eq!(detail["data"]["mcp_server"]["enabled"], enabled);
    }
    call(&app, "PATCH", &url, json!({"enabled":true}), 400).await;
    let mut omitted = input.clone();
    omitted.as_object_mut().unwrap().remove("workspace_ids");
    omitted["enabled"] = json!(true);
    call(&app, "PUT", &url, omitted, 400).await;
    input["workspace_ids"] = Value::Null;
    input["headers"]["Authorization"] = json!({"kind":"keep"});
    call(&app, "PUT", &url, input, 200).await;
    call(&app, "PATCH", &url, json!({"enabled":true}), 200).await;
    let result = app
        .state
        .control()
        .mcp_servers()
        .resolve_session_mcp_servers("new", "pi", SessionMode::Yolo)
        .await
        .unwrap();
    assert_eq!(result.servers[0].headers["Authorization"], "private-token");
    call(&app, "DELETE", &url, Value::Null, 200).await;
    assert_eq!(
        fs::read_dir(app.pontia_home().path().join("mcp-secrets"))
            .unwrap()
            .count(),
        0
    );
}

#[tokio::test]
async fn skips_unsupported_transports_and_unreadable_secrets_per_server() {
    let app = TestApp::new().await;
    let remote = create(
        &app,
        json!({
            "name":"remote", "transport":"sse", "url":"https://example.org",
            "headers":{"key":{"kind":"secret","value":"private-token"}}
        }),
    )
    .await;
    create(
        &app,
        json!({"name":"local","transport":"stdio","command":"x"}),
    )
    .await;
    let service = app.state.control().mcp_servers();
    for (client, count) in [
        ("pi", 1),
        ("codex", 1),
        ("opencode", 0),
        ("claude-agent", 2),
        ("acp", 2),
    ] {
        let result = service
            .resolve_session_mcp_servers("w", client, SessionMode::Default)
            .await
            .unwrap();
        assert_eq!(result.servers.len(), count);
        assert_eq!(result.warnings.len(), 2 - count);
        assert!(!result.warnings.join("").contains("private-token"));
    }
    let file = fs::read_dir(app.pontia_home().path().join("mcp-secrets"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::remove_file(file).unwrap();
    let detail = call(&app, "GET", &remote, Value::Null, 200).await;
    assert_eq!(
        detail["data"]["mcp_server"]["headers"]["key"]["is_set"],
        false
    );
    let result = service
        .resolve_session_mcp_servers("w", "acp", SessionMode::Default)
        .await
        .unwrap();
    assert_eq!(result.servers.len(), 1);
    assert_eq!(result.servers[0].name, "local");
    assert_eq!(result.warnings.len(), 1);
}

#[tokio::test]
async fn concurrent_creates_admit_one_server_and_write_one_secret() {
    let app = TestApp::new().await;
    let input = json!({"name":"tools","transport":"stdio","command":"x","env":{"A":{"kind":"secret","value":"private-token"}}});
    let create = || super::support::http::post_json(app.state.clone(), URL, input.clone());
    let (first, second) = tokio::join!(create(), create());
    let mut statuses = [first.0, second.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::CONFLICT]);
    assert_eq!(
        fs::read_dir(app.pontia_home().path().join("mcp-secrets"))
            .unwrap()
            .count(),
        1
    );
}

#[tokio::test]
async fn failed_file_edit_restores_earlier_changes_and_rolls_back_row() {
    let app = TestApp::new().await;
    let mut input = json!({"name":"tools","transport":"stdio","command":"x","env":{"A":{"kind":"secret","value":"private-token"},"B":{"kind":"secret","value":"private-token"}}});
    let url = create(&app, input.clone()).await;
    let dir = app.pontia_home().path().join("mcp-secrets");
    let raw: String = sqlx::query_scalar("SELECT env_json FROM mcp_servers")
        .fetch_one(&app.db)
        .await
        .unwrap();
    let data: Value = serde_json::from_str(&raw).unwrap();
    let path = |key: &str| dir.join(data[key]["secret_id"].as_str().unwrap());
    fs::remove_file(path("B")).unwrap();
    fs::create_dir(path("B")).unwrap();
    input["name"] = json!("changed");
    input["env"]["A"]["value"] = json!("private-token-edited");
    call(&app, "PUT", &url, input, 500).await;
    assert_eq!(fs::read_to_string(path("A")).unwrap(), "private-token");
    assert_eq!(
        call(&app, "GET", &url, Value::Null, 200).await["data"]["mcp_server"]["name"],
        "tools"
    );
}

async fn acp_app() -> TestApp {
    let mut clients = crate::common::clients::clients();
    clients.register(pontia_client_acp::registration());
    TestApp::builder().clients(clients).build().await
}

#[tokio::test]
async fn acp_sessions_only_receive_their_own_and_legacy_servers() {
    let app = acp_app().await;
    let server = |name: &str, client: &str| json!({"name":name,"transport":"stdio","command":client,"clients":[client]});
    for client in ["acp/unknown", "acp/", "opencode", "pi/default"] {
        call(&app, "POST", URL, server("invalid", client), 400).await;
    }
    create(&app, server("legacy", "acp")).await;
    for agent in ["kiro", "grok"] {
        let client = format!("acp/{agent}");
        create(&app, server("tools", &client)).await;
        let failure = call(&app, "POST", URL, server("legacy", &client), 409).await;
        assert_eq!(failure["error"]["code"], "mcp_scope_conflict");
        sqlx::query("INSERT INTO sessions(session_id,client_type,state,metadata) VALUES (?,'acp','idle',json_object('acp_agent_id',?))")
            .bind(agent).bind(agent).execute(&app.db).await.unwrap();
        sqlx::query("INSERT INTO events(event_id,session_id,source,client_type,event_type,occurred_at) VALUES (?,?,'agent_client','acp','session.created','2026-01-01')")
            .bind(agent).bind(agent).execute(&app.db).await.unwrap();
    }
    call(&app, "POST", URL, server("tools", "acp"), 409).await;
    call(
        &app,
        "POST",
        URL,
        json!({"name":"tools","transport":"stdio","command":"all"}),
        409,
    )
    .await;
    for agent in ["kiro", "grok"] {
        let servers = app.state.control().store().session_mcp_servers(agent).await;
        assert_eq!(servers.len(), 2);
        assert_eq!(servers[0].command.as_deref(), Some("acp"));
        assert_eq!(
            servers[1].command.as_ref().unwrap(),
            &format!("acp/{agent}")
        );
    }
}

mod oauth;

#[tokio::test]
async fn preset_survives_edits_without_exposing_the_header() {
    let app = TestApp::new().await;
    let url = create(
        &app,
        json!({
            "name":"tavily", "preset_id":"tavily", "transport":"http",
            "url":"https://mcp.tavily.com/mcp/",
            "headers":{"Authorization":{"kind":"secret","value":"Bearer private-token"}}
        }),
    )
    .await;
    let edited = call(
        &app,
        "PUT",
        &url,
        json!({
            "name":"search", "transport":"http", "url":"https://mcp.tavily.com/mcp/",
            "headers":{"Authorization":{"kind":"keep"}}
        }),
        200,
    )
    .await;
    assert_eq!(edited["data"]["mcp_server"]["preset_id"], "tavily");
    let list = call(&app, "GET", URL, Value::Null, 200).await;
    let server = &list["data"]["mcp_servers"][0];
    assert_eq!(server["preset_id"], "tavily");
    assert_eq!(
        server["headers"]["Authorization"],
        json!({"kind":"secret","is_set":true})
    );
}
