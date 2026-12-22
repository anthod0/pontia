#[path = "support/acp_relay.rs"]
mod acp_relay;
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use pontia_agent_control::{
    client_contract::{
        DetectionContext,
        install::{
            AuthGuidance, ClientInstaller, InstallMethod, InstallProvenance, InstallSpec,
            PrerequisiteStatus,
        },
    },
    clients::ClientRegistry,
};
use pontia_application::AppState;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;

async fn app() -> (Router, tempfile::TempDir) {
    app_with_acp(|_| pontia_client_acp::registration()).await
}

async fn app_with_database() -> (Router, tempfile::TempDir, sqlx::SqlitePool) {
    build_app_with_acp_and_prerequisite(|_| pontia_client_acp::registration(), true).await
}

struct TestInstaller {
    ready: bool,
}

impl ClientInstaller for TestInstaller {
    fn client_type(&self) -> &'static str {
        "acp"
    }

    fn client_key(&self) -> &'static str {
        "grok"
    }

    fn inspect(&self, _: &DetectionContext<'_>) -> InstallSpec {
        InstallSpec {
            provenance: InstallProvenance::NotInstalled,
            methods: vec![InstallMethod {
                id: "test".into(),
                label: "Test installer".into(),
                recommended: true,
                supported_on_platform: true,
                source_summary: "test fixture".into(),
                target_summary: "temporary directory".into(),
                prerequisites: vec![PrerequisiteStatus {
                    id: "fixture".into(),
                    label: "Test prerequisite".into(),
                    required: true,
                    satisfied: self.ready,
                    detected_detail: self.ready.then(|| "available".into()),
                    missing_hint: (!self.ready).then(|| "Install the test prerequisite".into()),
                }],
            }],
            auth: AuthGuidance {
                login_command: Some("grok login".into()),
                headless_login_command: None,
                env_vars: Vec::new(),
                docs_url: None,
            },
        }
    }

    fn install(
        &self,
        _: &str,
        _: &mut pontia_runtime::client_operations::InstallOperation,
    ) -> std::io::Result<()> {
        unreachable!()
    }
}

async fn app_with_acp(
    registration: impl FnOnce(&std::path::Path) -> pontia_agent_control::clients::ClientRegistration,
) -> (Router, tempfile::TempDir) {
    app_with_acp_and_prerequisite(registration, true).await
}

async fn app_with_acp_and_prerequisite(
    registration: impl FnOnce(&std::path::Path) -> pontia_agent_control::clients::ClientRegistration,
    prerequisite_ready: bool,
) -> (Router, tempfile::TempDir) {
    let (app, root, _) =
        build_app_with_acp_and_prerequisite(registration, prerequisite_ready).await;
    (app, root)
}

async fn build_app_with_acp_and_prerequisite(
    registration: impl FnOnce(&std::path::Path) -> pontia_agent_control::clients::ClientRegistration,
    prerequisite_ready: bool,
) -> (Router, tempfile::TempDir, sqlx::SqlitePool) {
    let root = tempfile::tempdir().unwrap();
    let db = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&db).await.unwrap();
    let mut clients = ClientRegistry::default();
    clients.register_integration(pontia_client_codex::setup::integration());
    clients.register_integration(pontia_client_pi::setup::integration());
    clients.register(pontia_client_pi::registration());
    clients.register(pontia_client_codex::registration());
    clients.register(registration(root.path()));
    clients.register_installer(Arc::new(TestInstaller {
        ready: prerequisite_ready,
    }));
    let state = AppState::builder(
        pontia_agent_control::AgentControl::builder(db.clone(), root.path().into())
            .clients(clients)
            .build(),
    )
    .external_api_token(Some("test-token".into()))
    .build();
    (pontia_http::core_router(state), root, db)
}

async fn request(
    app: &Router,
    method: &str,
    path: &str,
    body: Option<Value>,
    authorized: bool,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("/api/v1/agent-clients{path}"));
    if authorized {
        request = request.header("Authorization", "Bearer test-token");
    }
    let response = app
        .clone()
        .oneshot(
            request
                .header("Content-Type", "application/json")
                .body(Body::from(
                    body.map(|value| value.to_string()).unwrap_or_default(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    (status, value)
}

async fn external_request(
    app: &Router,
    method: &str,
    path: &str,
    body: Option<Value>,
    authorized: bool,
) -> axum::response::Response {
    let mut request = Request::builder().method(method).uri(path);
    if authorized {
        request = request.header("Authorization", "Bearer test-token");
    }
    app.clone()
        .oneshot(
            request
                .header("Content-Type", "application/json")
                .body(Body::from(
                    body.map(|value| value.to_string()).unwrap_or_default(),
                ))
                .unwrap(),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn quota_distinguishes_unsupported_clients_from_unknown_entries() {
    let (app, _root) = app().await;
    let (status, data) = request(&app, "GET", "/pi/default/quota", None, true).await;
    assert_eq!(status, StatusCode::OK);
    let quota = &data["data"]["quota"];
    assert_eq!(quota["client_type"], "pi");
    assert_eq!(quota["client_key"], "default");
    assert_eq!(quota["state"], "unsupported");
    assert!(quota.get("error_code").is_none());
    assert_eq!(quota["windows"], json!([]));
    assert_eq!(quota["balances"], json!([]));

    for path in ["/unknown/default/quota", "/acp/unknown/quota"] {
        let (status, data) = request(&app, "GET", path, None, true).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(data["error"]["code"], "not_found");
    }
}

#[tokio::test]
async fn kiro_quota_uses_the_configured_cli_and_v3_arguments() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let (app, _root) = app_with_acp(|root| {
        let program = root.join("kiro-cli");
        fs::write(
            &program,
            r#"#!/usr/bin/env python3
import json, sys
assert sys.argv[1:] == ["acp", "--agent-engine=v3"]
for method, response in [
    ("initialize", {"result":{"protocolVersion":1,"agentCapabilities":{}}}),
    ("_kiro/account/getUsage", {"result":{"success":True,"data":{"usageBreakdowns":[
        {"resourceType":"CREDIT","displayName":"Credits","used":12.5,"limit":20,"hasLimit":True}
    ]}}}),
]:
    request = json.loads(input())
    assert request["method"] == method
    print(json.dumps({"jsonrpc":"2.0","id":request["id"],**response}), flush=True)
sys.stdin.read()
"#,
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        let mut kiro = pontia_client_acp::AcpAgents::builtin()
            .get("kiro")
            .unwrap()
            .clone();
        kiro.launch.command = program.display().to_string();
        pontia_client_acp::registration_with_relay(
            pontia_client_acp::AcpAgents::new([("kiro".into(), kiro)]),
            root.join("relay"),
        )
    })
    .await;
    let (status, response) = request(&app, "GET", "/acp/kiro/quota", None, true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(response["data"]["quota"]["state"], "available");
    assert_eq!(response["data"]["quota"]["balances"][0]["remaining"], 7.5);
}

#[tokio::test]
async fn quota_queries_the_configured_antigravity_on_each_request() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let (app, root) = app_with_acp(|root| {
        let mut agent = pontia_client_acp::AcpAgents::builtin()
            .get("antigravity")
            .unwrap()
            .clone();
        agent.launch.command = root.join("agy").display().to_string();
        pontia_client_acp::registration_with_relay(
            pontia_client_acp::AcpAgents::new([("antigravity".into(), agent)]),
            root.join("relay"),
        )
    })
    .await;
    let path = "/acp/antigravity/quota";
    let (status, response) = request(&app, "GET", path, None, true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(response["data"]["quota"]["state"], "unavailable");
    assert_eq!(response["data"]["quota"]["error_code"], "unavailable");

    let program = root.path().join("agy");
    fs::write(&program, r#"#!/bin/sh
[ "$*" = "usage --json" ] || exit 1
echo '{"command":{"data":{"groups":[{"name":"Models","buckets":[{"id":"w","name":"Weekly","window":"weekly","remaining_fraction":0.42,"reset_time":"1970-01-01T00:00:00Z"}]}]}}}'
"#).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    let (status, response) = request(&app, "GET", path, None, true).await;
    assert_eq!(status, StatusCode::OK);
    let quota = &response["data"]["quota"];
    assert_eq!(quota["state"], "available");
    assert!(quota.get("error_code").is_none());
    assert_eq!(quota["windows"][0]["remaining_percent"], 42.0);
    assert_eq!(quota["fetched_at"], quota["checked_at"]);

    fs::write(&program, "#!/bin/sh\necho 'not signed in' >&2\nexit 1\n").unwrap();
    let (_, response) = request(&app, "GET", path, None, true).await;
    assert_eq!(response["data"]["quota"]["state"], "unauthenticated");
    assert_eq!(response["data"]["quota"]["error_code"], "unauthenticated");

    fs::write(&program, "#!/bin/sh\nexit 1\n").unwrap();
    let (status, response) = request(&app, "GET", path, None, true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(response["data"]["quota"]["state"], "unavailable");
    assert_eq!(response["data"]["quota"]["windows"], json!([]));
}

#[tokio::test]
async fn all_management_operations_require_authentication() {
    let (app, _root) = app().await;
    for (method, path, body) in [
        ("GET", "", None),
        ("GET", "/pi/default", None),
        ("GET", "/pi/default/quota", None),
        ("POST", "/pi/default/setup", None),
        ("PATCH", "/pi/default", Some(json!({"enabled":false}))),
        ("DELETE", "/pi/default", None),
    ] {
        let (status, envelope) = request(&app, method, path, body, false).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(envelope["data"].is_null());
    }
    let (_, result) = request(&app, "GET", "/pi/default", None, true).await;
    assert_eq!(result["data"]["agent_client"]["has_record"], false);
}

#[tokio::test]
async fn management_lists_builtin_entries_and_rejects_unknown_acp_clients() {
    let (app, _root) = app().await;
    let (_, result) = request(&app, "GET", "", None, true).await;
    let entries = result["data"]["agent_clients"].as_array().unwrap();
    let identities: Vec<_> = entries
        .iter()
        .map(|entry| {
            (
                entry["client_type"].as_str().unwrap(),
                entry["client_key"].as_str().unwrap(),
            )
        })
        .collect();
    for entry in entries {
        assert_eq!(entry["default_model_editable"], true);
        assert_eq!(entry["quota_supported"], entry["client_type"] != "pi");
    }
    for entry in entries.iter().filter(|entry| entry["client_type"] == "acp") {
        assert_eq!(entry["setup"]["status"], "not_required");
    }
    assert!(identities.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(
        identities
            .iter()
            .filter(|(client_type, _)| *client_type == "acp")
            .map(|(_, key)| *key)
            .collect::<Vec<_>>(),
        vec!["antigravity", "grok", "kiro"]
    );
    for identity in [("pi", "default"), ("codex", "default"), ("acp", "grok")] {
        assert!(identities.contains(&identity));
    }
    assert!(entries.iter().all(|entry| entry["has_record"] == false
        && entry["enabled"] == false
        && entry["created_at"].is_null()
        && entry["updated_at"].is_null()));
    let (status, _) = request(
        &app,
        "PATCH",
        "/acp/pi",
        Some(json!({"enabled":true})),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn unconfigured_clients_cannot_create_sessions() {
    let (app, root) = app().await;
    for (client, metadata) in [
        ("pi", json!({})),
        ("codex", json!({})),
        ("acp", json!({"acp_agent_id":"grok"})),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/sessions")
                    .header("Authorization", "Bearer test-token")
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "client_type":client, "workspace":root.path(), "metadata":metadata
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(body["error"]["code"], "client_disabled");
    }
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/sessions/overview?sections=list")
                .header("Authorization", "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert!(
        body["groups"]["list"]["sessions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn patch_updates_the_enabled_setting_and_delete_restores_defaults() {
    let (app, _root) = app().await;
    let (_, mut original) = request(&app, "GET", "/pi/default", None, true).await;
    let (status, saved) = request(
        &app,
        "PATCH",
        "/pi/default",
        Some(json!({"enabled":false})),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entry = &saved["data"]["agent_client"];
    assert_eq!(entry["enabled"], false);
    assert_eq!(entry["has_record"], true);
    assert!(entry["created_at"].is_string());
    let (_, enabled) = request(
        &app,
        "PATCH",
        "/pi/default",
        Some(json!({"enabled":true})),
        true,
    )
    .await;
    assert_eq!(enabled["data"]["agent_client"]["enabled"], true);
    assert_eq!(
        enabled["data"]["agent_client"]["created_at"],
        entry["created_at"]
    );
    for _ in 0..2 {
        assert_eq!(
            request(&app, "DELETE", "/pi/default", None, true).await.0,
            StatusCode::OK
        );
    }
    let (_, reset) = request(&app, "GET", "/pi/default", None, true).await;
    for field in ["version", "version_checked_at"] {
        original["data"]["agent_client"][field] = enabled["data"]["agent_client"][field].clone();
    }
    assert_eq!(reset, original);
    assert_eq!(reset["data"]["agent_client"]["enabled"], false);
}

#[tokio::test]
async fn invalid_patches_are_atomic_and_unknown_queries_are_not_found() {
    let (app, root, db) = app_with_database().await;
    request(
        &app,
        "PATCH",
        "/codex/default",
        Some(json!({"enabled":true})),
        true,
    )
    .await;
    let (_, original) = request(&app, "GET", "/codex/default", None, true).await;
    for invalid in [json!({}), json!({"enabled":null}), json!({"unknown":true})] {
        assert_eq!(
            request(&app, "PATCH", "/codex/default", Some(invalid), true)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            request(&app, "GET", "/codex/default", None, true).await.1,
            original
        );
    }
    let settings = || {
        sqlx::query_as::<_, (String, String, bool, String, String)>(
            "SELECT client_type, client_key, enabled, created_at, updated_at
         FROM agent_clients ORDER BY client_type, client_key",
        )
        .fetch_all(&db)
    };
    let before = settings().await.unwrap();
    for id in [".", "..", "%2E", "%2e%2E"] {
        assert_eq!(
            request(
                &app,
                "PATCH",
                &format!("/acp/{id}"),
                Some(json!({"enabled":true})),
                true
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(settings().await.unwrap(), before);
    for id in [".", ".."] {
        let response = app.clone().oneshot(Request::builder().method("POST").uri("/api/v1/sessions")
            .header("Authorization", "Bearer test-token").header("Content-Type", "application/json")
            .body(Body::from(json!({"client_type":"acp", "workspace":root.path(), "metadata":{"acp_agent_id":id}}).to_string())).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
    for path in ["/acp/unknown", "/pi/unknown", "/unknown/default"] {
        assert_eq!(
            request(&app, "GET", path, None, true).await.0,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        request(
            &app,
            "PATCH",
            "/unknown/default",
            Some(json!({"enabled":true})),
            true
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn removed_acp_records_are_hidden() {
    let (app, _root, db) = app_with_database().await;
    pontia_storage_sqlite::repositories::agent_clients::SqliteAgentClientRepository::new(db)
        .save("acp", "removed", true)
        .await
        .unwrap();
    let (_, listed) = request(&app, "GET", "", None, true).await;
    assert!(
        listed["data"]["agent_clients"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["client_key"] != "removed")
    );
    assert_eq!(
        request(&app, "GET", "/acp/removed", None, true).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn codex_requires_no_startup_service() {
    let (app, _root, _) = app_with_database().await;
    let (status, response) = request(&app, "GET", "/codex/default", None, true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        response["data"]["agent_client"]["setup"]["status"],
        "not_required"
    );
}

#[tokio::test]
async fn setup_inspection_errors_are_reported_per_entry_and_rechecked_on_read() {
    use pontia_agent_control::{agent_clients::AgentClientService, client_contract::ClientSetup};
    use pontia_client_opencode::setup;
    use std::fs;
    let (_app, root, db) = app_with_database().await;
    let home = root.path().join("user");
    let vars = std::collections::HashMap::from([
        ("HOME".into(), home.display().to_string()),
        ("PATH".into(), home.display().to_string()),
    ]);
    let context = DetectionContext {
        vars: &vars,
        pontia_home: root.path(),
    };
    let mut clients = ClientRegistry::default();
    clients.register_integration(setup::integration());
    clients.register(pontia_client_opencode::registration());
    let clients = AgentClientService::new(db, clients);
    let binary = home.join("bin/opencode");
    let (service, definition) = if cfg!(target_os = "macos") {
        (
            home.join("Library/LaunchAgents")
                .join(format!("{}.plist", setup::LAUNCHD_LABEL)),
            setup::render_launchd(&binary, None).unwrap(),
        )
    } else {
        (
            home.join(".config/systemd/user")
                .join(setup::SYSTEMD_SERVICE_NAME),
            setup::render_systemd(&binary, None).unwrap(),
        )
    };
    fs::create_dir_all(service.parent().unwrap()).unwrap();
    fs::write(&service, [0xff]).unwrap();

    clients.save("opencode", "default", false).await.unwrap();
    let read = || clients.listed_details("opencode", "default", &context);
    let entry = read().await.unwrap();
    assert!(matches!(entry.setup, Some(ClientSetup::Unknown(_))));

    fs::remove_file(&service).unwrap();
    let current = read().await.unwrap();
    assert!(matches!(current.setup, Some(ClientSetup::Required(_))));
    assert_eq!(json!(current.detection), json!(entry.detection));
    assert!(!current.enabled);

    fs::write(service, definition).unwrap();
    assert_eq!(read().await.unwrap().setup, Some(ClientSetup::Initialized));
}

#[tokio::test]
async fn setup_is_advertised_only_for_registered_integrations_and_rejects_other_targets() {
    let (app, root) = app().await;
    let (_, pi) = request(&app, "GET", "/pi/default", None, true).await;
    assert_eq!(
        pi["data"]["agent_client"]["setup_command"],
        "pontia setup pi"
    );
    let (_, acp) = request(&app, "GET", "/acp/grok", None, true).await;
    assert_eq!(
        acp["data"]["agent_client"]["setup"]["status"],
        "not_required"
    );
    assert!(acp["data"]["agent_client"]["setup_command"].is_null());
    assert_eq!(
        request(&app, "POST", "/acp/grok/setup", None, true).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        request(&app, "POST", "/pi/unknown/setup", None, true)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert!(!root.path().join("state/client-operations").exists());
    let removed = external_request(&app, "GET", "/api/v1/agent-client-setup", None, true).await;
    assert_eq!(removed.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn detection_refreshes_from_files_without_changing_enabled_settings() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let (app, root) = app_with_acp(|root| {
        let mut agent = pontia_client_acp::AcpAgents::builtin()
            .get("grok")
            .unwrap()
            .clone();
        agent
            .launch
            .env
            .insert("PATH".into(), root.display().to_string());
        pontia_client_acp::registration_with_relay(
            pontia_client_acp::AcpAgents::new([("grok".into(), agent)]),
            acp_relay::executable(),
        )
    })
    .await;
    let program = root.path().join("grok");
    let (status, missing) = request(
        &app,
        "PATCH",
        "/acp/grok",
        Some(json!({
            "enabled":true
        })),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        missing["data"]["agent_client"]["detection"]["status"],
        "not_detected"
    );
    fs::write(&program, "#!/bin/sh\nexit 99\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let (_, found) = request(&app, "GET", "", None, true).await;
    let found = found["data"]["agent_clients"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["client_key"] == "grok")
        .unwrap();
    assert_eq!(
        missing["data"]["agent_client"]["setup"]["status"],
        "not_required"
    );
    assert_eq!(found["setup"]["status"], "not_required");
    assert_eq!(found["detection"]["status"], "detected");
    assert_eq!(found["enabled"], true);
    assert!(found["version"].is_null());
    assert!(found["version_checked_at"].is_string());
    fs::write(
        &program,
        "#!/bin/sh\n[ \"$*\" = --version ] && echo 'grok 1.0.92 (abc) [stable]'\n",
    )
    .unwrap();
    let (_, enabled) = request(
        &app,
        "PATCH",
        "/acp/grok",
        Some(json!({"enabled":true})),
        true,
    )
    .await;
    assert_eq!(enabled["data"]["agent_client"]["version"], "1.0.92");
    fs::remove_file(&program).unwrap();
    let (status, missing_again) = request(
        &app,
        "PATCH",
        "/acp/grok",
        Some(json!({"enabled": true})),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(missing_again["data"]["agent_client"]["version"], "1.0.92");
    assert_ne!(
        missing_again["data"]["agent_client"]["version_checked_at"],
        enabled["data"]["agent_client"]["version_checked_at"]
    );
    assert_eq!(
        missing_again["data"]["agent_client"]["detection"]["status"],
        "not_detected"
    );
    assert_eq!(missing_again["data"]["agent_client"]["enabled"], true);
}

#[tokio::test]
async fn listing_returns_saved_details_while_the_version_check_runs() {
    use std::{fs, os::unix::fs::PermissionsExt, time::Duration};
    let root = tempfile::tempdir().unwrap();
    let program = root.path().join("grok");
    let gate = root.path().join("continue");
    fs::write(
        &program,
        format!(
            "#!/bin/sh\nwhile [ ! -e '{}' ]; do sleep 0.02; done\necho 'grok 2.3.4'\n",
            gate.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();

    let db = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&db).await.unwrap();
    let mut registry = ClientRegistry::default();
    let mut agent = pontia_client_acp::AcpAgents::builtin()
        .get("grok")
        .unwrap()
        .clone();
    agent.launch.env.insert(
        "PATH".into(),
        format!("{}:/usr/bin:/bin", root.path().display()),
    );
    registry.register(pontia_client_acp::registration_with_relay(
        pontia_client_acp::AcpAgents::new([("grok".into(), agent)]),
        acp_relay::executable(),
    ));
    pontia_storage_sqlite::repositories::agent_clients::SqliteAgentClientRepository::new(
        db.clone(),
    )
    .save("acp", "grok", true)
    .await
    .unwrap();
    let app = pontia_http::core_router(
        AppState::builder(
            pontia_agent_control::AgentControl::builder(db, root.path().into())
                .clients(registry)
                .build(),
        )
        .external_api_token(Some("test-token".into()))
        .build(),
    );
    let (status, listed) = request(&app, "GET", "", None, true).await;
    assert_eq!(status, StatusCode::OK);
    assert!(listed["data"]["agent_clients"][0]["version"].is_null());
    fs::write(gate, "").unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let (_, data) = request(&app, "GET", "/acp/grok", None, true).await;
            if data["data"]["agent_client"]["version"] == "2.3.4" {
                assert_eq!(data["data"]["agent_client"]["has_record"], true);
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("settings page triggered a background version check");
}

#[tokio::test]
async fn install_inspection_and_preflight_errors_are_exposed_by_the_external_api() {
    let (app, _root) =
        app_with_acp_and_prerequisite(|_| pontia_client_acp::registration(), false).await;
    let (_, response) = request(&app, "GET", "/acp/grok", None, true).await;
    let install = &response["data"]["agent_client"]["install"];
    assert_eq!(install["provenance"], "not_installed");
    assert_eq!(install["supported"], true);
    assert_eq!(install["auth"]["login_command"], "grok login");
    assert!(install["auth"].get("status").is_none());
    assert_eq!(install["available_actions"], json!(["install"]));
    assert_eq!(install["methods"][0]["id"], "test");
    assert_eq!(install["methods"][0]["ready"], false);
    assert_eq!(
        install["methods"][0]["prerequisites"][0]["satisfied"],
        false
    );

    let response = external_request(
        &app,
        "POST",
        "/api/v1/agent-clients/acp/grok/install",
        Some(json!({})),
        true,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(body["error"]["code"], "prerequisite_missing");

    let response = external_request(
        &app,
        "POST",
        "/api/v1/agent-clients/acp/grok/upgrade",
        Some(json!({})),
        true,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(body["error"]["code"], "action_unavailable");
}

#[tokio::test]
async fn setup_output_and_terminal_state_use_the_operation_stream() {
    let (app, root) = app().await;
    let operation = pontia_runtime::client_operations::run_setup(
        root.path(),
        std::path::Path::new("/bin/echo"),
        "pi",
        "default",
        "pi",
    )
    .unwrap();
    let stream = external_request(
        &app,
        "GET",
        &format!("/api/v1/agent-client-operations/{}/stream", operation.id),
        None,
        true,
    )
    .await;
    assert_eq!(stream.status(), StatusCode::OK);
    let body = String::from_utf8(
        to_bytes(stream.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(body.contains(r#""action":"setup""#));
    assert!(body.contains(r#""method_id":null"#));
    assert!(body.contains(r#""chunk":"setup pi\n""#));
    assert!(body.contains("event: done"));
    assert!(body.contains(r#""status":"succeeded""#));
}

#[tokio::test]
async fn operation_snapshots_and_sse_resume_logs_by_byte_offset() {
    use pontia_runtime::client_operations::{self as operations, Phase};

    let (app, root) = app().await;
    let operation = operations::run_action(
        root.path(),
        "acp",
        "grok",
        "test",
        operations::Action::Upgrade,
        |operation| {
            operation.log("first")?;
            operation.advance(Phase::Upgrading)?;
            operation.log("second")?;
            operation.advance(Phase::Verifying)
        },
    )
    .unwrap();

    let latest = external_request(
        &app,
        "GET",
        "/api/v1/agent-client-operations/latest",
        None,
        true,
    )
    .await;
    assert_eq!(latest.status(), StatusCode::OK);
    let latest: Value =
        serde_json::from_slice(&to_bytes(latest.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(latest["data"]["operation"]["id"], operation.id.to_string());
    assert_eq!(latest["data"]["operation"]["output"], "first\nsecond\n");

    let incremental = external_request(
        &app,
        "GET",
        &format!("/api/v1/agent-client-operations/{}?offset=6", operation.id),
        None,
        true,
    )
    .await;
    let incremental: Value =
        serde_json::from_slice(&to_bytes(incremental.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(incremental["data"]["operation"]["output"], "second\n");

    let stream = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/agent-client-operations/{}/stream",
                    operation.id
                ))
                .header("Authorization", "Bearer test-token")
                .header("Last-Event-ID", "6")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stream.status(), StatusCode::OK);
    assert!(
        stream.headers()[axum::http::header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let body = String::from_utf8(
        to_bytes(stream.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(body.contains(r#""action":"upgrade""#));
    assert!(body.contains("event: state"));
    assert!(body.contains("event: log"));
    assert!(body.contains("event: done"));
    assert!(body.contains(r#""offset":6"#));
    assert!(body.contains(r#""chunk":"second\n""#));
    assert!(!body.contains(r#""chunk":"first"#));
}

#[tokio::test]
async fn install_conflicts_and_cancellation_use_the_persisted_operation() {
    use pontia_runtime::client_operations::{self as operations, Phase, Status};
    use std::{sync::mpsc, thread, time::Duration};

    let (app, root) = app().await;
    let home = root.path().to_path_buf();
    let worker_home = home.clone();
    let (started, receipt) = mpsc::channel();
    let worker = thread::spawn(move || {
        operations::run(&worker_home, "acp", "grok", "test", |operation| {
            operation.advance(Phase::Installing)?;
            operation.log("working")?;
            started.send(operation.id()).unwrap();
            loop {
                operation.checkpoint()?;
                thread::sleep(Duration::from_millis(10));
            }
        })
        .unwrap()
    });
    let id = receipt.recv().unwrap();

    let conflict = external_request(
        &app,
        "POST",
        "/api/v1/agent-clients/acp/grok/install",
        Some(json!({"method_id":"test"})),
        true,
    )
    .await;
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    let conflict: Value =
        serde_json::from_slice(&to_bytes(conflict.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(conflict["error"]["code"], "operation_in_progress");

    let (status, setup) = request(&app, "POST", "/pi/default/setup", None, true).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(setup["error"]["code"], "operation_in_progress");

    let cancelled = external_request(
        &app,
        "POST",
        &format!("/api/v1/agent-client-operations/{id}/cancel"),
        None,
        true,
    )
    .await;
    assert_eq!(cancelled.status(), StatusCode::OK);
    let cancelled: Value =
        serde_json::from_slice(&to_bytes(cancelled.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(cancelled["data"]["operation"]["cancel_requested"], true);
    assert_eq!(worker.join().unwrap().status, Status::Cancelled);

    let again = external_request(
        &app,
        "POST",
        &format!("/api/v1/agent-client-operations/{id}/cancel"),
        None,
        true,
    )
    .await;
    assert_eq!(again.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn operation_routes_require_authentication() {
    let (app, _root) = app().await;
    for (method, path) in [
        ("GET", "/api/v1/agent-client-operations/latest"),
        (
            "GET",
            "/api/v1/agent-client-operations/00000000-0000-0000-0000-000000000000",
        ),
        (
            "GET",
            "/api/v1/agent-client-operations/00000000-0000-0000-0000-000000000000/stream",
        ),
        (
            "POST",
            "/api/v1/agent-client-operations/00000000-0000-0000-0000-000000000000/cancel",
        ),
        ("POST", "/api/v1/agent-clients/acp/grok/install"),
        ("POST", "/api/v1/agent-clients/acp/grok/upgrade"),
        ("POST", "/api/v1/agent-clients/pi/default/setup"),
        ("POST", "/api/v1/agent-clients/acp/grok/refresh"),
        ("POST", "/api/v1/agent-clients/check-updates"),
    ] {
        let response = external_request(&app, method, path, Some(json!({})), false).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn checking_an_unsupported_client_returns_its_reason_and_install_rejects_upgrade() {
    let (app, _root) = app().await;
    let (status, result) = request(
        &app,
        "POST",
        "/check-updates",
        Some(json!({"client_type":"acp","client_key":"grok"})),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entries = result["data"]["agent_clients"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["update_check"]["status"], "unsupported");
    assert_eq!(entries[0]["upgrade"]["supported"], false);
    assert!(
        entries[0]["upgrade"]["unavailable_reason"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    let (status, _) = request(
        &app,
        "POST",
        "/acp/grok/install",
        Some(json!({"action":"upgrade"})),
        true,
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}
