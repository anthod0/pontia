mod common;
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use common::test_app::EnvGuard;
use pontia_agent_control::client_contract::ModelContext;
use pontia_agent_control::{agent_clients::AgentClientService, clients::ClientRegistry};
use pontia_application::AppState;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use tower::ServiceExt;

fn clients_with_pi() -> ClientRegistry {
    let mut clients = ClientRegistry::default();
    clients.register(pontia_client_pi::registration());
    clients.register(pontia_client_codex::registration());
    clients
}

async fn fixture_with_state(
    response: Value,
    state: Value,
) -> (Router, sqlx::SqlitePool, tempfile::TempDir, EnvGuard) {
    let root = tempfile::tempdir().unwrap();
    let mut env = EnvGuard::new();
    env.set(
        "PATH",
        std::env::join_paths(
            std::iter::once(root.path().to_owned())
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap(),
    );
    env.set("PI_CODING_AGENT_DIR", root.path().into());
    let script = root.path().join("pi");
    std::fs::write(
        &script,
        format!(
            r#"#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
if sys.argv[1:] == ['--version']:
    print('1.2.3')
    sys.exit(0)
assert sys.argv[1:] == ['--mode', 'rpc', '--no-session']
home = Path(os.environ['PI_CODING_AGENT_DIR'])
assert Path.cwd() == (home / 'project' if (home / 'project').exists() else home)
request = json.loads(sys.stdin.readline())
assert request['type'] == 'get_available_models'
Path('pid').write_text(str(os.getpid()))
print(json.dumps({{'type': 'event', 'message': 'ready'}}), flush=True)
response = json.loads({response:?})
if response.get('hang'):
    sys.stdin.read()
    sys.exit(0)
response.update(type='response', id=request['id'])
print(json.dumps(response), flush=True)
if response.get('success'):
    request = json.loads(sys.stdin.readline())
    assert request['type'] == 'get_state'
    state = json.loads({state:?})
    if 'model' not in state.get('data', {{}}) and Path('settings.json').exists():
        settings = json.loads(Path('settings.json').read_text())
        chosen = settings['defaultProvider'] + '/' + settings['defaultModel']
        enabled = settings.get('enabledModels')
        if enabled and chosen not in enabled:
            chosen = enabled[0]
        provider, model = chosen.split('/', 1)
        state['data']['model'] = dict(provider=provider,id=model,name='Chosen')
    state.update(type='response', id=request['id'])
    print(json.dumps(state), flush=True)
assert sys.stdin.read() == ''
Path('closed').touch()
"#,
            response = response.to_string(),
            state = state.to_string()
        ),
    )
    .unwrap();
    let db = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&db).await.unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    let clients = clients_with_pi();
    AgentClientService::new(db.clone(), clients.clone())
        .save("pi", "default", true)
        .await
        .unwrap();
    let state = AppState::builder(
        pontia_agent_control::AgentControl::builder(db.clone(), root.path().into())
            .clients(clients)
            .build(),
    )
    .external_api_token(Some("test-token".into()))
    .build();
    (crate::common::http::router(state), db, root, env)
}

async fn fixture(response: Value) -> (Router, sqlx::SqlitePool, tempfile::TempDir, EnvGuard) {
    fixture_with_state(response, json!({"success":true,"data":{}})).await
}

async fn request(app: &Router, client: &str, authorized: bool) -> (StatusCode, Value) {
    models_request(app, client, authorized, "").await
}

async fn models_request(
    app: &Router,
    client: &str,
    authorized: bool,
    query: &str,
) -> (StatusCode, Value) {
    let mut request =
        Request::builder().uri(format!("/api/v1/agent-clients/{client}/models{query}"));
    if authorized {
        request = request.header("Authorization", "Bearer test-token");
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

#[tokio::test]
async fn lists_configured_client_models_without_a_session_and_closes_the_process() {
    let (app, db, root, _env) = fixture_with_state(
        json!({"success":true,"data":{"models":[
            {"provider":"one","id":"same","name":"First"},
            {"provider":"two","id":"same","name":"Second","reasoning":true,"thinkingLevelMap":{"off":null,"minimal":null,"low":null,"max":"max"}}
        ]}}),
        json!({"success":true,"data":{"thinkingLevel":"medium","model":{"provider":"two","id":"same","name":"Second"}}}),
    )
    .await;
    let (status, response) = request(&app, "pi/default", true).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    assert_eq!(response["data"]["default_model"], "two/same");
    assert_eq!(
        response["data"]["models"],
        json!([
            {"id":"one/same","name":"First","description":"one","reasoning_efforts":[],"default_reasoning_effort":null},
            {"id":"two/same","name":"Second","description":"two","default_reasoning_effort":"medium","reasoning_efforts":[
                {"id":"medium","name":"medium","description":""},
                {"id":"high","name":"high","description":""},
                {"id":"max","name":"max","description":""}
            ]}
        ])
    );
    assert!(root.path().join("closed").exists());
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(sessions, 0);
}

#[tokio::test]
async fn startup_probe_warms_the_catalog_used_by_cached_http_queries() {
    let (app, db, root, _env) = fixture(json!({"success":true,"data":{"models":[
        {"provider":"one","id":"first","name":"First"}
    ]}}))
    .await;
    let script = root.path().join("pi");
    let service = AgentClientService::new(db, clients_with_pi());
    service
        .clone()
        .probe_detected(root.path().into(), false)
        .await;
    assert!(!root.path().join("pid").exists());

    service.save("pi", "default", false).await.unwrap();
    service
        .clone()
        .probe_detected(root.path().into(), true)
        .await;
    assert!(!root.path().join("pid").exists());

    service.save("pi", "default", true).await.unwrap();
    service
        .clone()
        .probe_detected(root.path().into(), true)
        .await;
    std::fs::remove_file(root.path().join("pid")).unwrap();
    service.probe_detected(root.path().into(), true).await;
    assert!(!root.path().join("pid").exists());
    std::fs::remove_file(script).unwrap();
    let (status, cached) = models_request(&app, "pi/default", true, "?prefer_cache=true").await;
    assert_eq!(status, StatusCode::OK, "{cached}");
    assert_eq!(cached["data"]["models"][0]["id"], "one/first");
    assert_eq!(cached["data"]["version"], "1.2.3");
}

#[tokio::test]
async fn cached_catalog_survives_version_change_and_failed_refresh() {
    let (app, db, root, _env) = fixture(json!({"success":true,"data":{"models":[
        {"provider":"one","id":"first","name":"First","reasoning":true}
    ]}}))
    .await;
    sqlx::query("UPDATE agent_clients SET version = 'v1'")
        .execute(&db)
        .await
        .unwrap();
    let query = "?prefer_cache=true";
    let (status, first) = models_request(&app, "pi/default", true, query).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["data"]["version"], "v1");
    assert!(first["data"]["fetched_at"].is_i64());
    let script = root.path().join("pi");
    let original = std::fs::read_to_string(&script).unwrap();
    std::fs::write(&script, "raise RuntimeError('offline')").unwrap();
    sqlx::query("UPDATE agent_clients SET version = 'v2'")
        .execute(&db)
        .await
        .unwrap();
    assert!(!request(&app, "pi/default", true).await.0.is_success());
    let (status, cached) = models_request(&app, "pi/default", true, query).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cached["data"], first["data"]);
    std::fs::write(&script, original.replace("First", "Second")).unwrap();
    let (status, latest) = request(&app, "pi/default", true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(latest["data"]["version"], "v2");
    assert_eq!(latest["data"]["models"][0]["name"], "Second");
    assert_eq!(
        models_request(&app, "pi/default", true, query).await.1["data"],
        latest["data"]
    );
    sqlx::query("UPDATE agent_clients SET enabled = 0")
        .execute(&db)
        .await
        .unwrap();
    assert!(
        !models_request(&app, "pi/default", true, query)
            .await
            .0
            .is_success()
    );
}

#[tokio::test]
async fn non_reasoning_default_model_reports_its_native_default_without_selectable_efforts() {
    let model = json!({"provider":"provider","id":"chat","name":"Chat","reasoning":false});
    let (app, _, _root, _env) = fixture_with_state(
        json!({"success":true,"data":{"models":[model]}}),
        json!({"success":true,"data":{"model":model,"thinkingLevel":"off"}}),
    )
    .await;
    let (status, response) = request(&app, "pi/default", true).await;
    assert_eq!(status, StatusCode::OK);
    let model = &response["data"]["models"][0];
    assert_eq!(model["reasoning_efforts"], json!([]));
    assert_eq!(model["default_reasoning_effort"], "off");
}

#[tokio::test]
async fn requires_authentication_and_an_enabled_client_before_starting_a_process() {
    let (app, db, root, _env) = fixture(json!({"success":true,"data":{"models":[]}})).await;
    assert_eq!(
        request(&app, "pi/default", false).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert!(!root.path().join("pid").exists());
    sqlx::query("UPDATE agent_clients SET enabled = 0")
        .execute(&db)
        .await
        .unwrap();
    let (status, response) = request(&app, "pi/default", true).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(response["error"]["code"], "client_disabled");
    assert!(!root.path().join("pid").exists());
}

#[tokio::test]
async fn returns_empty_catalog_and_propagates_native_failures() {
    let (app, _, _root, _env) = fixture(json!({"success":true,"data":{"models":[]}})).await;
    let (status, response) = request(&app, "pi/default", true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(response["data"]["models"], json!([]));
    assert_eq!(response["data"].get("default_model"), Some(&Value::Null));
    drop(_env);
    for response in [
        json!({"success":false,"error":"Cannot load models"}),
        json!({"success":true,"data":{"models":[{"provider":"one","id":"","name":"Invalid"}]}}),
    ] {
        let (app, _, _root, _env) = fixture(response).await;
        assert!(!request(&app, "pi/default", true).await.0.is_success());
    }
}

#[tokio::test]
async fn default_model_lookup_failure_is_not_reported_as_no_default() {
    let (app, _, _root, _env) = fixture_with_state(
        json!({"success":true,"data":{"models":[]}}),
        json!({"success":false,"error":"Cannot read state"}),
    )
    .await;
    let (status, response) = request(&app, "pi/default", true).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response["error"]["code"], "unavailable");
}

#[tokio::test]
async fn times_out_a_stalled_catalog_and_stops_its_process() {
    let (app, _, root, _env) = fixture(json!({"hang": true})).await;
    let (status, response) = request(&app, "pi/default", true).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response["error"]["code"], "unavailable");
    let pid = std::fs::read_to_string(root.path().join("pid")).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let running = std::process::Command::new("kill")
                .args(["-0", &pid])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap()
                .success();
            if !running {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[path = "agent_client_models/bot_profiles.rs"]
mod bot_profiles;

#[tokio::test]
async fn default_model_write_validates_selection_and_refreshes_cached_catalog() {
    let (app, db, root, _env) = fixture(json!({"success":true,"data":{"models":[
        {"provider":"one","id":"group/model","name":"Chosen","reasoning":true},{"provider":"one","id":"plain","name":"Plain"}
    ]}}))
    .await;
    let put = |body: Value| {
        app.clone().oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/agent-clients/pi/default/default-model")
                .header("Authorization", "Bearer test-token")
                .header("Content-Type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
    };
    assert!(
        put(json!({"model":"unknown"}))
            .await
            .unwrap()
            .status()
            .is_client_error()
    );
    assert!(!root.path().join("settings.json").exists());
    let model = "one/group/model";
    assert!(
        put(json!({"model":model,"reasoning_effort":"max"}))
            .await
            .unwrap()
            .status()
            .is_client_error()
    );
    assert!(!root.path().join("settings.json").exists());
    std::fs::write(
        root.path().join("settings.json"),
        r#"{"keep":true,"enabledModels":["one/plain","two/group/model"]}"#,
    )
    .unwrap();
    let response = put(json!({"model":model,"reasoning_effort":"high"}))
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["default_model"], "one/group/model");
    let (_, cached) = models_request(&app, "pi/default", true, "?prefer_cache=true").await;
    assert_eq!(cached["data"], body["data"]);
    assert_eq!(
        cached["data"]["native_efforts"][model]["configured"],
        "high"
    );
    for (payload, expected) in [
        (json!({"model":model}), json!("high")),
        (json!({"model":model,"reasoning_effort":null}), Value::Null),
        (
            json!({"model":model,"reasoning_effort":"low"}),
            json!("low"),
        ),
        (json!({"model":"one/plain"}), Value::Null),
    ] {
        assert!(put(payload).await.unwrap().status().is_success());
        let settings: Value =
            serde_json::from_slice(&std::fs::read(root.path().join("settings.json")).unwrap())
                .unwrap();
        assert_eq!(settings["keep"], true);
        assert_eq!(settings["defaultProvider"], "one");
        assert_eq!(
            settings["enabledModels"],
            json!(["one/plain", "two/group/model", "one/group/model"])
        );
        assert_eq!(settings["defaultThinkingLevel"], expected);
        assert_eq!(
            settings.get("defaultThinkingLevel").is_none(),
            expected.is_null()
        );
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn pi_reports_a_default_model_mismatch_after_refresh() {
    let (app, _, _root, _env) = fixture_with_state(
        json!({"success":true,"data":{"models":[{"provider":"one","id":"same","name":"Chosen"}]}}),
        json!({"success":true,"data":{"model":{"provider":"two","id":"same","name":"Fallback"}}}),
    )
    .await;
    let response = app
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/agent-clients/pi/default/default-model")
                .header("Authorization", "Bearer test-token")
                .header("Content-Type", "application/json")
                .body(Body::from(json!({"model":"one/same"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(response.status().is_client_error());
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    let message = body["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("one/same") && message.contains("two/same"),
        "{body}"
    );
}

#[tokio::test]
async fn json_clients_update_only_their_user_settings() {
    let root = tempfile::tempdir().unwrap();
    let vars = std::collections::HashMap::from([
        ("HOME".into(), root.path().display().to_string()),
        (
            "CLAUDE_CONFIG_DIR".into(),
            root.path().join("claude").display().to_string(),
        ),
        (
            "XDG_CONFIG_HOME".into(),
            root.path().join("config").display().to_string(),
        ),
    ]);
    let context = ModelContext::global(root.path(), &vars);
    let model = pontia_agent_control::sessions::SessionModel {
        id: "chosen".into(),
        name: "Chosen".into(),
        description: String::new(),
        default_reasoning_effort: None,
        reasoning_efforts: ["low", "medium", "high", "xhigh", "max"]
            .into_iter()
            .map(|id| pontia_agent_control::sessions::ReasoningEffortOption {
                id: id.into(),
                name: id.into(),
                description: String::new(),
            })
            .collect(),
    };
    for (client, relative) in [
        (pontia_client_claude::registration(), "claude/settings.json"),
        (
            pontia_client_opencode::registration(),
            "config/opencode/opencode.jsonc",
        ),
    ] {
        let path = root.path().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"keep":true,"model":"old"}"#).unwrap();
        let config = client.configuration.unwrap();
        assert!(config.supports_default_model("default"));
        if relative.starts_with("claude") {
            config
                .set_default_model("default", &model, Some("xhigh"), context)
                .await
                .unwrap();
            let efforts = config
                .native_efforts("default", std::slice::from_ref(&model), context)
                .await
                .unwrap();
            assert_eq!(efforts["chosen"].configured.as_deref(), Some("xhigh"));
            assert_eq!(
                efforts["chosen"].choices,
                ["low", "medium", "high", "xhigh"]
            );
        }
        config
            .set_default_model("default", &model, None, context)
            .await
            .unwrap();
        let result: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(result, json!({"keep":true,"model":"chosen"}));
    }
}

#[tokio::test]
async fn cached_models_validate_workspace_and_skip_directory_resolution() {
    let (app, db, root, _env) = fixture(json!({"success":true,"data":{"models":[]}})).await;
    let project = root.path().join("project");
    let managed = root.path().join("tools/bin/pi");
    std::fs::create_dir(&project).unwrap();
    std::fs::create_dir_all(managed.parent().unwrap()).unwrap();
    std::fs::rename(root.path().join("pi"), &managed).unwrap();
    std::fs::copy("/bin/false", root.path().join("pi")).unwrap();
    let (workspace, _) = pontia_agent_control::workspaces::upsert_canonical_workspace(
        &db,
        project.to_str().unwrap(),
        None,
    )
    .await
    .unwrap();
    let query = format!("?workspace_id={}&prefer_cache=true", workspace.workspace_id);
    let (status, first) = models_request(&app, "pi/default", true, &query).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let service = AgentClientService::new(db, clients_with_pi());
    service
        .model_catalog_with_workspace(
            "pi",
            "default",
            root.path(),
            &std::env::vars().collect(),
            true,
            async { panic!("cache hit polled directory resolution") },
        )
        .await
        .unwrap();
    let (status, cached) = models_request(&app, "pi/default", true, &query).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["data"], cached["data"]);
    let (status, _) = models_request(
        &app,
        "pi/default",
        true,
        "?workspace_id=missing&prefer_cache=true",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn disabled_and_unconfigured_clients_skip_automatic_commands_and_update_checks() {
    use pontia_agent_control::client_contract::{DetectionContext, DetectionStatus};
    use std::{fs, sync::Arc};
    let (_, db, root, mut env) = fixture(json!({})).await;
    env.set("PATH", root.path().into());
    env.set("HOME", root.path().into());
    env.set("NPM_CONFIG_REGISTRY", "http://127.0.0.1:1".into());
    let marker = root.path().join("invoked");
    for name in ["pi", "node"] {
        let executable = root.path().join(name);
        fs::write(
            &executable,
            format!(
                "#!/bin/sh\necho \"$@\" >> '{}'\necho 1.2.3\n",
                marker.display()
            ),
        )
        .unwrap();
        fs::set_permissions(executable, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut clients = clients_with_pi();
    clients.register_integration(pontia_client_pi::setup::integration());
    clients.register_installer(Arc::new(pontia_client_pi::config::PiConfiguration));
    clients.register_installer(Arc::new(pontia_client_codex::install::CodexInstaller));
    let service = AgentClientService::new(db.clone(), clients);
    service.save("pi", "default", false).await.unwrap();
    let context = DetectionContext {
        vars: &std::env::vars().collect(),
        pontia_home: root.path(),
    };
    service.warm_inspections(&context).await.unwrap();
    let entries = service.list(&context).await.unwrap();
    let pi = entries.iter().find(|e| e.client_type == "pi").unwrap();
    assert_eq!(pi.detection.status, DetectionStatus::Detected);
    let codex = entries.iter().find(|e| e.client_type == "codex").unwrap();
    assert!(!codex.has_record);
    assert!(codex.install.is_some());
    for startup in [true, false] {
        service
            .clone()
            .probe_detected(root.path().into(), startup)
            .await;
    }
    assert!(!marker.exists());
    let checks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM agent_client_version_cache")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(checks, 0);
    service.get("pi", "default", &context).await.unwrap();
    assert_eq!(fs::read_to_string(marker).unwrap().trim(), "list");
}

#[tokio::test]
async fn settings_queries_start_only_the_dedicated_codex_server() {
    use pontia_agent_control::client_contract::{
        auth::{AuthContext, AuthState},
        quota::QuotaFetchOutcome,
    };
    for (name, client) in [
        ("opencode", pontia_client_opencode::registration()),
        ("codex", pontia_client_codex::registration()),
    ] {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let bin = home.join("native");
        std::fs::create_dir(&bin).unwrap();
        let mut vars = std::collections::HashMap::from(
            ["HOME", "CODEX_HOME", "XDG_STATE_HOME"]
                .map(|key| (key.to_string(), home.display().to_string())),
        );
        vars.insert("PATH".into(), bin.display().to_string());
        let auth = AuthContext {
            pontia_home: home.into(),
            vars: vars.into(),
        };
        let context = ModelContext::global(home, &auth.vars);
        // On systemd hosts the detached launcher runs the command after "--".
        let launcher = bin.join("systemd-run");
        std::fs::write(
            &launcher,
            r#"#!/bin/sh
while [ "$1" != "--" ]; do shift; done
shift
exec "$@"
"#,
        )
        .unwrap();
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o700)).unwrap();
        let tool = bin.join(name);
        std::fs::write(
            &tool,
            r#"#!/bin/sh
echo "$*" >> "$HOME/started"
exit 1
"#,
        )
        .unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o700)).unwrap();
        let status = client.auth.unwrap().status("default", &auth).await.unwrap();
        assert_eq!(status.state, AuthState::Unknown);
        let expected = if name == "codex" {
            "background app-server exited during startup"
        } else {
            "not running"
        };
        assert!(
            status.detail.as_deref().unwrap().contains(expected),
            "{name}: {:?}",
            status.detail
        );
        let error = client
            .configuration
            .unwrap()
            .list_models(&json!({}), context)
            .await
            .unwrap_err();
        assert!(error.to_string().contains(expected));
        if name == "codex" {
            let outcome = client
                .quota
                .unwrap()
                .fetch("default", &auth.detection_context())
                .await
                .unwrap();
            assert!(matches!(outcome, QuotaFetchOutcome::TransientError { .. }));
            let socket = home
                .canonicalize()
                .unwrap()
                .join("state/codex/background-app-server.sock");
            let command = format!("app-server --listen unix://{}\n", socket.display());
            assert_eq!(
                std::fs::read_to_string(home.join("started")).unwrap(),
                command.repeat(3)
            );
        } else {
            assert!(!home.join("started").exists());
            assert!(!home.join("state").exists());
        }
    }
}
