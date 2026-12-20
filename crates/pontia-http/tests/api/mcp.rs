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
    for (field, value) in [("command", json!("changed")), ("args", json!(["changed"]))] {
        let mut changed = input.clone();
        changed[field] = value;
        call(&app, "PUT", &url, changed, 400).await;
    }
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
    let mut changed = input.clone();
    changed["url"] = json!("https://other.example");
    call(&app, "PUT", &url, changed, 400).await;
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

#[tokio::test]
async fn catalog_only_returns_preset_ids_and_connection_status() {
    let app = TestApp::new().await;
    let url = create(
        &app,
        json!({
            "name":"private-name","preset_id":"amap","transport":"http",
            "url":"https://mcp.amap.com/mcp","notify_target":{"bot_id":"absent","topic_id":"topic"}
        }),
    )
    .await;
    let (status, view) = get_json(app.state.clone(), &url).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["data"]["mcp_server"]["preset_id"], "amap");
    assert!(view["data"]["mcp_server"].get("notify_target").is_none());
    let (status, body) = get_json(app.state.clone(), "/local/mcp/catalog").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rows = body["data"].as_array().unwrap();
    assert!(rows.contains(&json!(["amap", "connected"])));
    assert!(rows.contains(&json!(["github", "available"])));
    assert!(rows.contains(&json!(["spaceship", "available"])));
    assert!(rows.iter().all(|row| row.as_array().unwrap().len() == 2));
    assert!(!body.to_string().contains("private-name"));
    call(&app, "PATCH", &url, json!({"enabled":false}), 200).await;
    let (_, body) = get_json(app.state.clone(), "/local/mcp/catalog").await;
    assert!(
        body["data"]
            .as_array()
            .unwrap()
            .contains(&json!(["amap", "available"]))
    );
}

#[tokio::test]
async fn only_chat_connections_notify_the_bot() {
    use super::common::generic_client::GenericClientTestScope;
    use pontia_agent_control::{client_contract, clients::ClientRegistry};
    let scope = GenericClientTestScope::new().await;
    let mut generic = client_contract::test_registration();
    let pi = pontia_client_pi::registration();
    generic.configuration = pi.configuration;
    generic.instructions = pi.instructions;
    let mut clients = ClientRegistry::default();
    clients.register(generic);
    let app = TestApp::builder().clients(clients).build().await;
    client_contract::seed_model_catalog(&app.db, "generic", "default", &["test"]).await;
    sqlx::query("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('ops','Ops','generic','default','test')")
        .execute(&app.db).await.unwrap();
    create(&app,json!({
       "name":"docs","transport":"http","preset_id":"volcengine-ark","url":"https://mcp.ark-doc-resources.cn/mcp/"
    })).await;
    create(&app,json!({
       "name":"maps","transport":"http","preset_id":"amap","url":"https://mcp.amap.com/mcp",
       "query_secrets":{"key":{"kind":"secret","value":"private-token"}},"notify_target":{"bot_id":"ops"}
    })).await;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while scope.recorded_inputs().is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let inputs = scope.recorded_inputs();
    assert_eq!(inputs.len(), 1);
    assert_eq!(
        inputs[0].input,
        "<source type=\"system_notification\" />\n\nmcp:amap connected."
    );
}

#[tokio::test]
async fn device_login_rejects_invalid_notification_data_without_echoing_it() {
    let app = TestApp::new().await;
    call(
        &app,
        "POST",
        &format!("{URL}/unknown/oauth/device/start"),
        json!({"notify_target":"private-token"}),
        400,
    )
    .await;
}

#[tokio::test]
async fn conversation_can_only_manage_disabled_custom_servers() {
    let app = TestApp::new().await;
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id) VALUES
        ('a','Atlas','pi','default','test','s1');
        INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES
        ('s1','pi','idle','bot','main:a:00000000-0000-0000-0000-000000000001'), ('helper','pi','idle','bot','helper:a:00000000-0000-0000-0000-000000000001'); UPDATE sessions SET session_token='pst_v1_' || session_id").execute(&app.db).await.unwrap();
    let local = async |token: &str, method: &str, path: &str, input: &Value, status: u16| {
        let request = Request::builder()
            .method(method)
            .uri(format!("/local/mcp/servers{path}"))
            .header("authorization", format!("Bearer pst_v1_{token}"))
            .header("content-type", "application/json")
            .body(Body::from(input.to_string()))
            .unwrap();
        let (code, data) = json_response(app.router().oneshot(request).await.unwrap()).await;
        assert_eq!(code, status, "{data}");
        data["data"]["mcp_server"].clone()
    };
    let input = json!({"name":"local","transport":"stdio","command":"node","enabled":true});
    local("helper", "POST", "", &input, 403).await;
    let draft = local("s1", "POST", "", &input, 201).await;
    assert_eq!(draft["enabled"], false);
    let path = format!("/{}", draft["id"].as_str().unwrap());
    local("helper", "GET", "", &Value::Null, 403).await;
    local("helper", "GET", &path, &Value::Null, 403).await;
    local("s1", "GET", "", &Value::Null, 200).await;
    for field in [
        json!({"kind":"secret","value":"private-token"}),
        json!({"kind":"keep"}),
    ] {
        local(
            "s1",
            "POST",
            "",
            &json!({"name":"test","transport":"stdio","command":"node","env":{"TOKEN":field}}),
            400,
        )
        .await;
    }
    let manual = json!({
        "name":"test","transport":"http","url":"https://example.org",
        "auth_mode":"oauth","enabled":false,
        "oauth":{"client_id":"id","client_secret":"private-token"}
    });
    local("s1", "POST", "", &manual, 400).await;
    let configured = create(&app, manual).await;
    let configured = configured.strip_prefix(URL).unwrap();
    local("s1", "DELETE", configured, &Value::Null, 403).await;
    let remote = json!({"name":"docs","transport":"http","url":"https://example.org/mcp","enabled":true,
        "headers":{"Authorization":{"kind":"placeholder"},"X-Mode":{"kind":"plain","value":"test"}},
        "query_secrets":{"key":{"kind":"placeholder"}}});
    let updated = local("s1", "PUT", &path, &remote, 200).await;
    assert_eq!(updated["enabled"], false);
    assert_eq!(
        updated["headers"]["Authorization"],
        json!({"kind":"secret","is_set":false})
    );
    let url = format!("{URL}{path}/secrets");
    call(&app,"PATCH",&url,json!({"expected_updated_at":"stale","headers":{"Authorization":"private-token"},"enable":true}),409).await;
    call(
        &app,
        "PATCH",
        &format!("{URL}{path}"),
        json!({"expected_updated_at":"stale","enabled":true}),
        409,
    )
    .await;
    call(
        &app,
        "PATCH",
        &format!("{URL}{path}"),
        json!({"enabled":true}),
        400,
    )
    .await;
    call(
        &app,
        "PATCH",
        &url,
        json!({"headers":{"Authorization":"private-token"},"enable":true}),
        400,
    )
    .await;
    let partial = call(
        &app,
        "PATCH",
        &url,
        json!({"headers":{"Authorization":"private-token"}}),
        200,
    )
    .await;
    assert_eq!(partial["data"]["mcp_server"]["enabled"], false);
    local("s1", "PUT", &path, &input, 403).await;
    local("s1", "DELETE", &path, &Value::Null, 403).await;
    let result = call(
        &app,
        "PATCH",
        &url,
        json!({"query_secrets":{"key":"private-token"},"enable":true}),
        200,
    )
    .await;
    let server = &result["data"]["mcp_server"];
    assert_eq!(server["enabled"], true);
    assert_eq!(server["headers"]["Authorization"]["is_set"], true);
    assert_eq!(server["query_secrets"]["key"]["is_set"], true);
    assert_eq!(server["headers"]["X-Mode"]["value"], "test");
    local("s1", "PUT", &path, &input, 403).await;
    local("s1", "DELETE", &path, &Value::Null, 403).await;
    assert_eq!(local("s1", "GET", &path, &Value::Null, 200).await, *server);
}
