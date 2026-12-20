use super::*;
use axum::{
    Form, Json, Router,
    extract::State,
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
};

const CIMD: &str = "https://app.pontia.dev/client-metadata.json";
const REDIRECT: &str = "http://127.0.0.1:1234/dashboard/settings/mcp/oauth/callback";

#[derive(Default)]
struct Provider {
    origin: String,
    challenge: Mutex<String>,
    registered: Mutex<Option<String>>,
    registrations: AtomicUsize,
    refreshes: AtomicUsize,
    revoked: AtomicUsize,
    failure: AtomicUsize,
    cimd: AtomicBool,
    delayed: AtomicBool,
    release: tokio::sync::Notify,
}

impl Provider {
    async fn serve() -> Arc<Self> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let provider = Arc::new(Self {
            origin: format!("http://{}", listener.local_addr().unwrap()),
            ..Default::default()
        });
        let app = Router::new()
            .route("/mcp", get(Self::probe))
            .route("/resource", get(Self::resource))
            .route(
                "/.well-known/oauth-authorization-server/issuer",
                get(|State(p): State<Arc<Self>>| async move { p.metadata("/issuer") }),
            )
            .route(
                "/.well-known/openid-configuration",
                get(|State(p): State<Arc<Self>>| async move { p.metadata("") }),
            )
            .route("/register", post(Self::register))
            .route("/token", post(Self::token))
            .route("/revoke", post(Self::revoke))
            .with_state(provider.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        provider
    }
    async fn probe(State(p): State<Arc<Self>>) -> impl axum::response::IntoResponse {
        let challenge = format!(
            r#"Bearer resource_metadata="{}/resource", scope="read write""#,
            p.origin
        );
        (StatusCode::UNAUTHORIZED, [("www-authenticate", challenge)])
    }
    async fn resource(State(p): State<Arc<Self>>) -> Json<Value> {
        Json(json!({
            "resource":format!("{}/mcp",p.origin),
            "authorization_servers":[format!("{}/issuer",p.origin)]
        }))
    }
    async fn register(State(p): State<Arc<Self>>, Json(input): Json<Value>) -> Json<Value> {
        *p.registered.lock().unwrap() = Some(input["redirect_uris"][0].as_str().unwrap().into());
        assert_eq!(input["application_type"], "native");
        p.registrations.fetch_add(1, SeqCst);
        Json(json!({
            "client_id":"dynamic","client_secret":"private-token-client",
            "token_endpoint_auth_method":"client_secret_post"
        }))
    }
    async fn revoke(
        State(p): State<Arc<Self>>,
        Form(form): Form<HashMap<String, String>>,
    ) -> StatusCode {
        assert!(form["token"].starts_with("private-token"));
        p.revoked.fetch_add(1, SeqCst);
        StatusCode::NO_CONTENT
    }
    fn metadata(&self, path: &str) -> Json<Value> {
        let o = &self.origin;
        Json(json!({
            "issuer":format!("{o}{path}"),
            "authorization_endpoint":format!("{o}/authorize"),
            "token_endpoint":format!("{o}/token"),
            "registration_endpoint":format!("{o}/register"),
            "revocation_endpoint":format!("{o}/revoke"),
            "code_challenge_methods_supported":["S256"],
            "client_id_metadata_document_supported":self.cimd.load(SeqCst),
            "token_endpoint_auth_methods_supported":["none","client_secret_post"]
        }))
    }
    async fn token(
        State(p): State<Arc<Self>>,
        Form(f): Form<HashMap<String, String>>,
    ) -> (StatusCode, Json<Value>) {
        if f["client_id"] == CIMD {
            assert!(!f.contains_key("client_secret"));
        } else {
            assert!(f["client_secret"] == "private-token-client");
        }
        let path = if f["client_id"] != "manual" {
            "mcp"
        } else {
            "legacy"
        };
        assert_eq!(f["resource"], format!("{}/{path}", p.origin));
        if f["grant_type"] == "authorization_code" {
            assert_eq!(
                f["redirect_uri"],
                p.registered.lock().unwrap().as_deref().unwrap_or(REDIRECT)
            );
            assert_eq!(f["code"], "private-token-code");
            assert_eq!(
                URL_SAFE_NO_PAD.encode(Sha256::digest(f["code_verifier"].as_bytes())),
                *p.challenge.lock().unwrap()
            );
            return (
                StatusCode::OK,
                Json(
                    json!({"token_type":"Bearer","access_token":"private-token-access","refresh_token":"private-token-refresh","expires_in":60}),
                ),
            );
        }
        let count = p.refreshes.fetch_add(1, SeqCst);
        if p.delayed.load(SeqCst) {
            p.release.notified().await;
        }
        assert!(
            f["refresh_token"]
                == if count == 0 {
                    "private-token-refresh"
                } else {
                    "private-token-rotated"
                }
        );
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        match p.failure.load(SeqCst) {
            0 => (
                StatusCode::OK,
                Json(
                    json!({"token_type":"bearer","access_token":"private-token-new","refresh_token":"private-token-rotated","expires_in":3600}),
                ),
            ),
            n => (
                if n == 1 {
                    StatusCode::BAD_GATEWAY
                } else {
                    StatusCode::BAD_REQUEST
                },
                Json(json!({"error":"invalid_grant","error_description":"private-token"})),
            ),
        }
    }
    async fn login(&self, app: &TestApp, url: &str, manual: bool) {
        let start = call(
            app,
            "POST",
            &format!("{url}/oauth/start"),
            json!({"redirect_uri":REDIRECT}),
            200,
        )
        .await;
        let auth =
            reqwest::Url::parse(start["data"]["authorization_url"].as_str().unwrap()).unwrap();
        let q = auth.query_pairs().collect::<HashMap<_, _>>();
        assert_eq!(q["redirect_uri"], REDIRECT);
        assert_eq!(q["code_challenge_method"], "S256");
        assert!(!q.contains_key("code_verifier"));
        assert_eq!(
            q["client_id"],
            if manual {
                "manual"
            } else if self.cimd.load(SeqCst) {
                CIMD
            } else {
                "dynamic"
            }
        );
        assert_eq!(q["scope"], if manual { "custom" } else { "read write" });
        assert_eq!(
            q["resource"],
            format!("{}/{}", self.origin, if manual { "legacy" } else { "mcp" })
        );
        *self.challenge.lock().unwrap() = q["code_challenge"].to_string();
        let cb = format!("{url}/oauth/callback");
        call(
            app,
            "POST",
            &cb,
            json!({"state":"wrong","code":"private-token-code"}),
            400,
        )
        .await;
        let input = json!({"state":q["state"],"code":"private-token-code"});
        let result = call(app, "POST", &cb, input.clone(), 200).await;
        assert_eq!(result["data"]["mcp_server"]["oauth"]["status"], "connected");
        call(app, "POST", &cb, input, 400).await;
    }
}

async fn expire(app: &TestApp, seconds: i64) {
    sqlx::query("UPDATE mcp_server_oauth SET access_token_expires_at=unixepoch()+?")
        .bind(seconds)
        .execute(&app.db)
        .await
        .unwrap();
}

#[tokio::test]
async fn expired_access_token_keeps_refreshable_preset_connected() {
    let app = TestApp::new().await;
    let p = Provider::serve().await;
    let input = json!({
        "name":"tools","preset_id":"aliyun","transport":"http",
        "auth_mode":"oauth","url":format!("{}/mcp",p.origin)
    });
    let url = create(&app, input).await;
    call(
        &app,
        "POST",
        &format!("{url}/oauth/start"),
        json!({"callback_mode":"loopback"}),
        400,
    )
    .await;
    p.login(&app, &url, false).await;
    expire(&app, -1).await;
    let detail = call(&app, "GET", &url, Value::Null, 200).await;
    assert_eq!(detail["data"]["mcp_server"]["oauth"]["status"], "connected");
    let (status, catalog) = get_json(app.state.clone(), "/local/mcp/catalog").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        catalog["data"]
            .as_array()
            .unwrap()
            .contains(&json!(["aliyun", "connected"]))
    );
    assert_eq!(p.refreshes.load(SeqCst), 0);

    sqlx::query("UPDATE mcp_server_oauth SET refresh_token_secret_id=NULL")
        .execute(&app.db)
        .await
        .unwrap();
    let detail = call(&app, "GET", &url, Value::Null, 200).await;
    assert_eq!(detail["data"]["mcp_server"]["oauth"]["status"], "expired");
    expire(&app, 60).await;
    let detail = call(&app, "GET", &url, Value::Null, 200).await;
    assert_eq!(detail["data"]["mcp_server"]["oauth"]["status"], "expiring");
}

#[tokio::test]
async fn discovery_rotation_and_failure_recovery() {
    let app = TestApp::new().await;
    let p = Provider::serve().await;
    let input = json!({"name":"tools","transport":"http","auth_mode":"oauth","url":format!("{}/mcp",p.origin)});
    let url = create(&app, input).await;
    let service = app.state.control().mcp_servers();
    let resolve = || service.resolve_session_mcp_servers("w", "pi", SessionMode::Default);
    assert!(resolve().await.unwrap().servers.is_empty());
    p.login(&app, &url, false).await;
    let (a, b, c) = tokio::join!(resolve(), resolve(), resolve());
    for result in [a, b, c] {
        assert!(result.unwrap().servers[0].headers["Authorization"] == "Bearer private-token-new");
    }
    assert_eq!(p.refreshes.load(SeqCst), 1);
    p.failure.store(1, SeqCst);
    expire(&app, 50).await;
    assert!(
        resolve().await.unwrap().servers[0].headers["Authorization"] == "Bearer private-token-new"
    );
    expire(&app, -1).await;
    let result = resolve().await.unwrap();
    assert!(result.servers.is_empty() && !result.warnings.is_empty());
    assert!(!result.warnings.join("").contains("private-token"));
    let detail = call(&app, "GET", &url, Value::Null, 200).await;
    let view = &detail["data"]["mcp_server"]["oauth"];
    assert_eq!(view["status"], "expired");
    assert_eq!(view["last_error"], "OAuth refresh failed");
    assert_eq!(view["has_refresh_token"], true);

    p.failure.store(0, SeqCst);
    assert_eq!(resolve().await.unwrap().servers.len(), 1);
    let detail = call(&app, "GET", &url, Value::Null, 200).await;
    let view = &detail["data"]["mcp_server"]["oauth"];
    assert_eq!(view["status"], "connected");
    assert!(view["last_error"].is_null());

    expire(&app, -1).await;
    p.failure.store(2, SeqCst);
    assert!(resolve().await.unwrap().servers.is_empty());
    let detail = call(&app, "GET", &url, Value::Null, 200).await;
    let view = &detail["data"]["mcp_server"]["oauth"];
    assert_eq!(view["status"], "reauth_required");
    assert_eq!(view["last_error"], "invalid_grant");
    assert_eq!(view["has_refresh_token"], false);
    p.login(&app, &url, false).await;
    assert_eq!(p.registrations.load(SeqCst), 1);
    sqlx::query("UPDATE mcp_server_oauth SET dcr_client_secret_expires_at=1")
        .execute(&app.db)
        .await
        .unwrap();
    p.login(&app, &url, false).await;
    assert_eq!(p.registrations.load(SeqCst), 2);
    call(&app, "DELETE", &url, Value::Null, 200).await;
    assert_eq!(
        fs::read_dir(app.pontia_home().path().join("mcp-secrets"))
            .unwrap()
            .count(),
        0
    );
}

#[tokio::test]
async fn manual_legacy_oidc_logout_and_url_change() {
    let app = TestApp::new().await;
    let p = Provider::serve().await;
    p.cimd.store(true, SeqCst);
    let mut input = json!({
        "name":"tools","transport":"http","auth_mode":"oauth","url":format!("{}/legacy",p.origin),
        "oauth":{"client_id":"manual","client_secret":"private-token-client","scopes":["custom"]}
    });
    let url = create(&app, input.clone()).await;
    let count = || {
        fs::read_dir(app.pontia_home().path().join("mcp-secrets"))
            .unwrap()
            .count()
    };
    p.login(&app, &url, true).await;
    assert_eq!(count(), 3);
    let logout = call(
        &app,
        "POST",
        &format!("{url}/oauth/logout"),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(
        logout["data"]["mcp_server"]["oauth"]["manual_client_secret_is_set"],
        true
    );
    assert_eq!(p.revoked.load(SeqCst), 2);
    assert_eq!(count(), 1);
    p.login(&app, &url, true).await;
    assert_eq!(p.registrations.load(SeqCst), 0);
    input.as_object_mut().unwrap().remove("oauth");
    input["url"] = "https://example.com/mcp".into();
    call(&app, "PUT", &url, input, 200).await;
    assert_eq!(count(), 0);
}

#[tokio::test]
async fn oauth_guards() {
    let app = TestApp::new().await;
    for action in ["start", "callback", "logout", "device/start", "device/poll"] {
        let response = app
            .router()
            .oneshot(
                Request::post(format!("{URL}/id/oauth/{action}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()["cache-control"], "no-store");
    }
    for input in [
        json!({"transport":"stdio","command":"a"}),
        json!({"transport":"http","url":"http://example.org"}),
        json!({"transport":"sse","url":"https://example.org","headers":{"AUThorization":{"kind":"plain","value":"private-token"}}}),
    ] {
        let mut fields = input;
        fields["name"] = "tools".into();
        fields["auth_mode"] = "oauth".into();
        call(&app, "POST", URL, fields, 400).await;
    }
}

#[tokio::test]
async fn switching_transport_or_auth_mode_removes_credentials() {
    let app = TestApp::new().await;
    let input = json!({
        "name":"tools","transport":"http","auth_mode":"oauth","url":"https://example.org",
        "oauth":{"client_id":"manual","client_secret":"private-token"}
    });
    let url = create(&app, input.clone()).await;
    for change in [
        json!({"name":"tools","transport":"http","auth_mode":"none","url":"https://example.org"}),
        json!({"name":"tools","transport":"stdio","command":"x"}),
    ] {
        call(&app, "PUT", &url, input.clone(), 200).await;
        let result = call(&app, "PUT", &url, change, 200).await;
        assert!(result["data"]["mcp_server"]["oauth"].is_null());
        assert_eq!(
            fs::read_dir(app.pontia_home().path().join("mcp-secrets"))
                .unwrap()
                .count(),
            0
        );
    }
}

#[tokio::test]
async fn refresh_respects_concrete_and_legacy_acp_scopes() {
    for scope in ["acp/kiro", "acp"] {
        let app = acp_app().await;
        let p = Provider::serve().await;
        let url = create(&app,json!({"name":"tools","transport":"http","auth_mode":"oauth","url":format!("{}/mcp",p.origin),"clients":[scope]})).await;
        p.login(&app, &url, false).await;
        let service = app.state.control().mcp_servers();
        let excluded = if scope == "acp" { "pi" } else { "acp/grok" };
        assert!(
            service
                .resolve_session_mcp_servers("w", excluded, SessionMode::Default)
                .await
                .unwrap()
                .servers
                .is_empty()
        );
        assert_eq!(p.refreshes.load(SeqCst), 0);
        let result = service
            .resolve_session_mcp_servers("w", "acp/kiro", SessionMode::Default)
            .await
            .unwrap();
        assert!(result.servers[0].headers["Authorization"] == "Bearer private-token-new");
        assert_eq!(p.refreshes.load(SeqCst), 1);
    }
}

#[tokio::test]
async fn device_login_requires_the_exact_github_preset_and_pending_state() {
    let app = TestApp::new().await;
    for (name, url, client) in [
        ("other", "https://example.org/mcp/", "Iv23li3leWV0mYoLs0ES"),
        ("custom", "https://api.githubcopilot.com/mcp/", "custom"),
    ] {
        let server = create(&app,json!({"name":name,"transport":"http","auth_mode":"oauth","url":url,"oauth":{"client_id":client}})).await;
        call(
            &app,
            "POST",
            &format!("{server}/oauth/device/start"),
            json!({}),
            400,
        )
        .await;
        call(
            &app,
            "POST",
            &format!("{server}/oauth/device/poll"),
            json!({"state":"unknown"}),
            400,
        )
        .await;
    }
}

#[tokio::test]
async fn cimd_replaces_cached_registration_and_refreshes_without_a_secret() {
    let app = TestApp::new().await;
    let p = Provider::serve().await;
    let url = create(&app, json!({
        "name":"tools", "transport":"http", "auth_mode":"oauth", "url":format!("{}/mcp",p.origin)
    })).await;
    p.login(&app, &url, false).await;
    p.cimd.store(true, SeqCst);
    p.login(&app, &url, false).await;
    assert_eq!(p.registrations.load(SeqCst), 1);
    let view = call(&app, "GET", &url, Value::Null, 200).await;
    assert_eq!(view["data"]["mcp_server"]["oauth"]["client_mode"], "cimd");
    let result = app
        .state
        .control()
        .mcp_servers()
        .resolve_session_mcp_servers("w", "pi", SessionMode::Default)
        .await
        .unwrap();
    assert_eq!(
        result.servers[0].headers["Authorization"],
        "Bearer private-token-new"
    );
    assert_eq!(p.refreshes.load(SeqCst), 1);
    p.cimd.store(false, SeqCst);
    p.login(&app, &url, false).await;
    assert_eq!(p.registrations.load(SeqCst), 2);
}

#[tokio::test]
async fn slow_refresh_does_not_block_ready_servers_or_lose_rotated_tokens() {
    use std::time::Duration;
    let app = TestApp::new().await;
    let mut delayed = Vec::new();
    for i in 0..20 {
        let p = Provider::serve().await;
        let url = create(
            &app,
            json!({
                "name":format!("tools-{i}"), "transport":"http",
                "auth_mode":"oauth", "url":format!("{}/mcp",p.origin)
            }),
        )
        .await;
        p.login(&app, &url, false).await;
        if i != 19 {
            p.delayed.store(true, SeqCst);
            delayed.push(p);
        }
    }
    expire(&app, -1).await;
    let service = app.state.control().mcp_servers();
    let resolve = || service.resolve_session_mcp_servers("w", "pi", SessionMode::Default);
    let result = tokio::time::timeout(Duration::from_secs(4), resolve())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.servers.len(), 1);
    assert_eq!(result.servers[0].name, "tools-19");
    for provider in &delayed {
        assert_eq!(provider.refreshes.load(SeqCst), 1);
        provider.release.notify_one();
    }
    assert_eq!(resolve().await.unwrap().servers.len(), 20);
    for provider in delayed {
        assert_eq!(provider.refreshes.load(SeqCst), 1);
    }
}

#[tokio::test]
async fn preset_can_prefer_dcr_when_cimd_is_advertised() {
    let app = TestApp::new().await;
    let p = Provider::serve().await;
    p.cimd.store(true, SeqCst);
    let url = create(
        &app,
        json!({
            "name":"tools", "preset_id":"airtable", "transport":"http",
            "auth_mode":"oauth", "url":format!("{}/mcp",p.origin)
        }),
    )
    .await;
    call(
        &app,
        "POST",
        &format!("{url}/oauth/start"),
        json!({"redirect_uri":REDIRECT}),
        200,
    )
    .await;
    assert_eq!(p.registrations.load(SeqCst), 1);
}

#[tokio::test]
async fn loopback_requires_the_registered_callback_and_consumes_it_once() {
    check_loopback(None, false).await;
    check_loopback(None, true).await;
    check_loopback(Some("spaceship"), false).await;
}

async fn check_loopback(preset: Option<&str>, missing: bool) {
    let app = TestApp::new().await;
    let p = Provider::serve().await;
    p.cimd.store(true, SeqCst);
    let mut input = json!({
        "name":"custom","enabled":false,"preset_id":preset,"transport":"http","auth_mode":"oauth",
        "url":format!("{}/mcp",p.origin)
    });
    if missing {
        input["headers"] = json!({"X-Key":{"kind":"placeholder"}});
    }
    let url = create(&app, input).await;
    let start = call(
        &app,
        "POST",
        &format!("{url}/oauth/start"),
        if preset.is_none() {
            json!({"callback_mode":"loopback","enable":true})
        } else {
            json!({"callback_mode":"loopback","notify_target":{"bot_id":"ops"}})
        },
        200,
    )
    .await;
    let auth = reqwest::Url::parse(start["data"]["authorization_url"].as_str().unwrap()).unwrap();
    let q = auth.query_pairs().collect::<HashMap<_, _>>();
    let redirect = &q["redirect_uri"];
    let state = &q["state"];
    let port = reqwest::Url::parse(redirect).unwrap().port().unwrap();
    assert!(port >= 49152);
    assert_eq!(
        redirect.as_ref(),
        format!("http://127.0.0.1:{port}/callback")
    );
    assert_eq!(
        p.registered.lock().unwrap().as_deref(),
        Some(redirect.as_ref())
    );
    *p.challenge.lock().unwrap() = q["code_challenge"].to_string();
    let cb = format!("{url}/oauth/callback");
    call(
        &app,
        "POST",
        &cb,
        json!({"state":state,"code":"private-token-code"}),
        400,
    )
    .await;
    for raw in [
        "bad paste".into(),
        format!("http://127.0.0.1:1/callback?code=x&state={state}"),
        format!("{redirect}?code=x&state=wrong"),
        format!("{redirect}?code=x&code=y&state={state}"),
        format!("{redirect}?code=&state={state}"),
        format!("{redirect}?state={state}&error=access_denied&error_description=Cancelled"),
    ] {
        call(
            &app,
            "POST",
            &cb,
            json!({"state":state,"callback_url":raw}),
            400,
        )
        .await;
    }
    let input = json!({"state":state,"callback_url":format!("{redirect}?code=private%2Dtoken-code&state={state}")});
    call(&app, "POST", &cb, input.clone(), 200).await;
    call(&app, "POST", &cb, input, 400).await;
    let detail = call(&app, "GET", &url, Value::Null, 200).await;
    assert_eq!(
        detail["data"]["mcp_server"]["enabled"],
        preset.is_none() && !missing
    );
    if missing {
        let id = detail["data"]["mcp_server"]["id"].as_str().unwrap();
        assert!(
            app.state
                .control()
                .mcp_servers()
                .delete_draft(id)
                .await
                .is_err()
        );
    }
    assert_eq!(detail["data"]["mcp_server"]["oauth"]["status"], "connected");
}
