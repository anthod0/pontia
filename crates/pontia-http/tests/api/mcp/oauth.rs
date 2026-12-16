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
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
};

const REDIRECT: &str = "http://127.0.0.1:1234/dashboard/settings/mcp/oauth/callback";

#[derive(Default)]
struct Provider {
    origin: String,
    challenge: Mutex<String>,
    registrations: AtomicUsize,
    refreshes: AtomicUsize,
    revoked: AtomicUsize,
    failure: AtomicUsize,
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
        assert_eq!(input["redirect_uris"][0], REDIRECT);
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
            "token_endpoint_auth_methods_supported":["client_secret_post"]
        }))
    }
    async fn token(
        State(p): State<Arc<Self>>,
        Form(f): Form<HashMap<String, String>>,
    ) -> (StatusCode, Json<Value>) {
        assert!(f["client_secret"] == "private-token-client");
        let path = if f["client_id"] == "dynamic" {
            "mcp"
        } else {
            "legacy"
        };
        assert_eq!(f["resource"], format!("{}/{path}", p.origin));
        if f["grant_type"] == "authorization_code" {
            assert_eq!(f["redirect_uri"], REDIRECT);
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
        assert_eq!(q["code_challenge_method"], "S256");
        assert!(!q.contains_key("code_verifier"));
        assert_eq!(q["client_id"], if manual { "manual" } else { "dynamic" });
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
        assert_eq!(result["data"]["mcp_server"]["oauth"]["status"], "expiring");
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
