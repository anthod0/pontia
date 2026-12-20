mod device;
mod discovery;
pub use device::{DeviceLogin, DevicePollResult};
mod storage;
mod tokens;
use super::{McpServer, McpService, SecretChanges, vault};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use discovery::{body, endpoint, redirect};
use pontia_core::delivery::DeliveryTarget;
use pontia_core::{Error, Result};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};
use storage::Record;
pub(super) use storage::configure;
pub use storage::{AuthMode, OAuthInput, OAuthView};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use uuid::Uuid;

fn error(msg: &'static str) -> Error {
    Error::Domain(msg.into())
}
fn network() -> Error {
    error("OAuth request failed")
}
fn now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum OAuthCallback {
    Dashboard { state: String, code: String },
    Loopback { state: String, callback_url: String },
}

fn pasted_code(raw: &str, redirect: &str, state: &str) -> Result<String> {
    let invalid = || error("Paste the complete callback URL from this sign-in attempt");
    let (base, query) = raw.trim().split_once('?').ok_or_else(invalid)?;
    if base != redirect
        || query.contains('#')
        || !query.bytes().all(|b| b.is_ascii_graphic())
        || query.split('%').skip(1).any(
            |s| !matches!(s.as_bytes(), [a,b,..] if a.is_ascii_hexdigit() && b.is_ascii_hexdigit()),
        )
    {
        return Err(invalid());
    }
    let mut params = HashMap::new();
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        if params.insert(key, value).is_some() {
            return Err(invalid());
        }
    }
    if params.get("state").map(|s| s.as_ref()) != Some(state) {
        return Err(invalid());
    }
    if let Some(reason) = params.get("error") {
        let description = params.get("error_description").unwrap_or(reason);
        return Err(Error::Domain(format!(
            "OAuth authorization failed: {description}"
        )));
    }
    params
        .remove("code")
        .filter(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_graphic()))
        .map(|c| c.into_owned())
        .ok_or_else(invalid)
}

struct Pending {
    loopback: bool,
    enable: bool,
    notify_target: Option<DeliveryTarget>,
    server: String,
    created: Instant,
    verifier: String,
    redirect: String,
    scope: String,
}

pub(super) struct Engine {
    http: Client,
    devices: Mutex<HashMap<String, device::PendingDevice>>,
    pending: Mutex<HashMap<String, Pending>>,
    locks: Mutex<HashMap<String, Weak<AsyncMutex<()>>>>,
}

impl Engine {
    pub(super) fn new() -> Self {
        Self {
            http: Client::builder()
                .timeout(Duration::from_secs(8))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .expect("build OAuth HTTP client"),
            devices: Mutex::default(),
            pending: Mutex::default(),
            locks: Mutex::default(),
        }
    }
    pub(super) async fn lock(&self, id: &str) -> OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self.locks.lock().unwrap();
            locks.retain(|_, l| l.strong_count() > 0);
            let lock = locks.get(id).and_then(Weak::upgrade).unwrap_or_default();
            locks.insert(id.to_owned(), Arc::downgrade(&lock));
            lock
        };
        lock.lock_owned().await
    }
    pub(super) fn cancel(&self, id: &str) {
        self.devices.lock().unwrap().remove(id);
        self.pending.lock().unwrap().retain(|_, p| p.server != id)
    }
    fn remember(&self, state: String, item: Pending) -> Result<()> {
        let mut pending = self.pending.lock().unwrap();
        pending.retain(|_, p| p.created.elapsed() < Duration::from_secs(600));
        if pending.len() >= 64 {
            return Err(error("Too many pending OAuth logins"));
        }
        pending.insert(state, item);
        Ok(())
    }
    fn consume(&self, id: &str, callback: OAuthCallback) -> Result<(Pending, String)> {
        let mut pending = self.pending.lock().unwrap();
        let invalid = || error("Invalid or expired OAuth state");
        let valid = |p: &Pending| p.server == id && p.created.elapsed() < Duration::from_secs(600);
        let (state, code) = match callback {
            OAuthCallback::Dashboard { state, code } => {
                if pending.get(&state).is_some_and(|p| p.loopback) {
                    return Err(invalid());
                }
                (state, code)
            }
            OAuthCallback::Loopback {
                state,
                callback_url,
            } => {
                let item = pending
                    .get(&state)
                    .filter(|p| p.loopback && valid(p))
                    .ok_or_else(invalid)?;
                let code = pasted_code(&callback_url, &item.redirect, &state)?;
                return Ok((pending.remove(&state).unwrap(), code));
            }
        };
        let item = pending.remove(&state).filter(valid).ok_or_else(invalid)?;
        if code.is_empty() {
            return Err(error("Missing OAuth authorization code"));
        }
        Ok((item, code))
    }
}

impl Record {
    fn client(&self) -> Result<&str> {
        self.manual_client_id
            .as_deref()
            .or(self.dcr_client_id.as_deref())
            .ok_or_else(|| error("Missing OAuth client"))
    }
    fn resource(&self) -> Result<&str> {
        self.resource
            .as_deref()
            .ok_or_else(|| error("Missing OAuth resource"))
    }
}

impl McpService {
    async fn record(&self, id: &str) -> Result<Record> {
        Record::load(&mut *self.db.acquire().await?, id).await
    }
    async fn persist(&self, id: &str, r: &Record, changes: SecretChanges) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        r.save(&mut tx, id).await?;
        changes.commit(tx).await
    }
    pub async fn oauth_start(
        &self,
        id: &str,
        redirect_uri: Option<String>,
        enable: bool,
        notify_target: Option<DeliveryTarget>,
        expected_updated_at: Option<&str>,
    ) -> Result<String> {
        let _guard = self.oauth.lock(id).await;
        let mut r = self.record(id).await?;
        let server = self.get(id).await?;
        server.check_version(expected_updated_at)?;
        let loopback = redirect_uri.is_none();
        let redirect_uri = match redirect_uri {
            Some(uri) => {
                redirect(&uri)?;
                uri
            }
            None if matches!(server.preset_id.as_deref(), None | Some("spaceship"))
                && server.auth_mode == AuthMode::OAuth =>
            {
                let port = 49152 + (Uuid::new_v4().as_u128() % 16384);
                format!("http://127.0.0.1:{port}/callback")
            }
            None => {
                return Err(error("Loopback sign-in is unavailable for this server"));
            }
        };
        let target = server.url.ok_or_else(|| error("Missing MCP URL"))?;
        let mut changes = SecretChanges::new(&self.dir);
        let (scope, client_changed) = self
            .oauth
            .discover(
                &mut r,
                &target,
                server.preset_id.as_deref(),
                &redirect_uri,
                &mut changes,
            )
            .await?;
        let mut url = endpoint(r.authorization_endpoint.as_deref().unwrap_or_default())?;
        if url.query_pairs().any(|(key, _)| {
            matches!(
                key.as_ref(),
                "response_type"
                    | "client_id"
                    | "redirect_uri"
                    | "state"
                    | "resource"
                    | "code_challenge"
                    | "code_challenge_method"
                    | "scope"
            )
        }) {
            return Err(error("Conflicting OAuth authorization parameters"));
        }
        let state = Uuid::new_v4().to_string();
        let verifier = URL_SAFE_NO_PAD
            .encode([*Uuid::new_v4().as_bytes(), *Uuid::new_v4().as_bytes()].concat());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        url.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", r.client()?),
            ("redirect_uri", &redirect_uri),
            ("state", &state),
            ("resource", r.resource()?),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ]);
        if !scope.is_empty() {
            url.query_pairs_mut().append_pair("scope", &scope);
        }
        self.persist(id, &r, changes).await?;
        if client_changed {
            self.oauth.cancel(id);
        }
        self.oauth.remember(
            state,
            Pending {
                loopback,
                enable,
                notify_target,
                server: id.into(),
                created: Instant::now(),
                redirect: redirect_uri,
                verifier,
                scope,
            },
        )?;
        Ok(url.into())
    }

    pub async fn oauth_callback(
        &self,
        id: &str,
        callback: OAuthCallback,
    ) -> Result<(McpServer, Option<DeliveryTarget>)> {
        let _guard = self.oauth.lock(id).await;
        let (pending, code) = self.oauth.consume(id, callback)?;
        let r = self.record(id).await?;
        let token = self
            .request_token(
                &r,
                &[
                    ("grant_type", "authorization_code"),
                    ("code", code.as_str()),
                    ("redirect_uri", &pending.redirect),
                    ("code_verifier", &pending.verifier),
                ],
            )
            .await
            .map_err(|_| error("OAuth code exchange failed"))?;
        self.finish_login(id, r, token, pending.scope).await?;
        let server = self.get(id).await?;
        let server = if pending.enable && !server.enabled && server.secrets_ready() {
            self.set_enabled(id, true).await?
        } else {
            server
        };
        Ok((server, pending.notify_target))
    }

    async fn finish_login(
        &self,
        id: &str,
        mut r: Record,
        token: tokens::Token,
        scope: String,
    ) -> Result<()> {
        let mut changes = SecretChanges::new(&self.dir);
        r.clear_tokens(&mut changes)?;
        r.granted_scope = (!scope.is_empty()).then_some(scope);
        r.authorized_at = Some(now());
        r.apply_token(token, &mut changes)?;
        self.persist(id, &r, changes).await?;
        self.oauth.cancel(id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_states_are_bounded_expiring_and_single_use() {
        let engine = Engine::new();
        let callback = |state: &str| OAuthCallback::Dashboard {
            state: state.into(),
            code: "code".into(),
        };
        let item = || Pending {
            loopback: false,
            enable: false,
            notify_target: Some(DeliveryTarget::bot("bot")),
            server: "a".into(),
            created: Instant::now(),
            verifier: String::new(),
            redirect: String::new(),
            scope: String::new(),
        };
        engine
            .remember(
                "old".into(),
                Pending {
                    created: Instant::now() - Duration::from_secs(600),
                    ..item()
                },
            )
            .unwrap();
        assert!(engine.consume("a", callback("old")).is_err());
        for n in 0..64 {
            engine.remember(n.to_string(), item()).unwrap();
        }
        assert!(engine.remember("overflow".into(), item()).is_err());
        assert!(engine.consume("b", callback("0")).is_err());
        assert!(engine.consume("a", callback("0")).is_err());
        assert_eq!(
            engine.consume("a", callback("1")).unwrap().0.notify_target,
            Some(DeliveryTarget::bot("bot"))
        );
        assert!(engine.consume("a", callback("1")).is_err());
    }

    #[test]
    fn loopback_rejects_ambiguous_callbacks_before_consuming_state() {
        let engine = Engine::new();
        let redirect = "http://127.0.0.1:53682/callback";
        engine
            .remember(
                "nonce".into(),
                Pending {
                    loopback: true,
                    enable: false,
                    notify_target: None,
                    server: "a".into(),
                    created: Instant::now(),
                    verifier: String::new(),
                    redirect: redirect.into(),
                    scope: String::new(),
                },
            )
            .unwrap();
        let reply = |raw: String| {
            engine.consume(
                "a",
                OAuthCallback::Loopback {
                    state: "nonce".into(),
                    callback_url: raw,
                },
            )
        };
        for raw in [
            "http://127.0.0.1:53682/callback?code=%ZZ&state=nonce",
            "http://127.0.0.1:53682/callback?code=%00&state=nonce",
            "http://127.0.0.1:53682/callback?code=%FF&state=nonce",
            "http://localhost:53682/callback?code=x&state=nonce",
            "http://127.0.0.1:53682/../callback?code=x&state=nonce",
            "http://127.0.0.1:53682/callback?code=x&state=nonce#extra",
            "http://127.0.0.1:53682/callback?code=x&state=nonce&state=nonce",
        ] {
            assert!(reply(raw.into()).is_err());
        }
        assert_eq!(
            reply(format!("{redirect}?state=nonce&code=a%2Bb"))
                .unwrap()
                .1,
            "a+b"
        );
    }

    #[test]
    fn redirect_is_an_exact_match() {
        for host in ["localhost", "127.0.0.1", "[::1]"] {
            assert!(
                redirect(&format!(
                    "http://{host}:1234/dashboard/settings/mcp/oauth/callback"
                ))
                .is_ok()
            );
        }
        for bad in [
            "http://localhost/dashboard/settings/mcp/oauth/callback",
            "http://localhost:123/dashboard/settings/mcp/oauth/callback?x",
            "http://localhost:123/dashboard/settings/mcp/oauth/callback#x",
            "http://localhost:123/dashboard/../dashboard/settings/mcp/oauth/callback",
            "http://localhost.evil:123/dashboard/settings/mcp/oauth/callback",
            "https://app.pontia.dev/settings/mcp/oauth/callback/",
            "https://app.pontia.dev@evil.example/settings/mcp/oauth/callback",
        ] {
            assert!(redirect(bad).is_err());
        }
        for bad in [
            "http://example.org",
            "http://127.0.0.2",
            "file:///tmp",
            "https://user@example.org",
            "https://example.org/#fragment",
        ] {
            assert!(endpoint(bad).is_err());
        }
    }
}
