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

struct Pending {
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
    fn consume(&self, id: &str, state: &str) -> Result<Pending> {
        self.pending
            .lock()
            .unwrap()
            .remove(state)
            .filter(|p| p.server == id && p.created.elapsed() < Duration::from_secs(600))
            .ok_or_else(|| error("Invalid or expired OAuth state"))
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
        redirect_uri: String,
        notify_target: Option<DeliveryTarget>,
    ) -> Result<String> {
        redirect(&redirect_uri)?;
        let _guard = self.oauth.lock(id).await;
        let mut r = self.record(id).await?;
        let server = self.get(id).await?;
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
        state: &str,
        code: &str,
    ) -> Result<(McpServer, Option<DeliveryTarget>)> {
        let _guard = self.oauth.lock(id).await;
        let pending = self.oauth.consume(id, state)?;
        if code.is_empty() {
            return Err(error("Missing OAuth authorization code"));
        }
        let r = self.record(id).await?;
        let token = self
            .request_token(
                &r,
                &[
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("redirect_uri", &pending.redirect),
                    ("code_verifier", &pending.verifier),
                ],
            )
            .await
            .map_err(|_| error("OAuth code exchange failed"))?;
        self.finish_login(id, r, token, pending.scope).await?;
        Ok((self.get(id).await?, pending.notify_target))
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
        let item = || Pending {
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
        assert!(engine.consume("a", "old").is_err());
        for n in 0..64 {
            engine.remember(n.to_string(), item()).unwrap();
        }
        assert!(engine.remember("overflow".into(), item()).is_err());
        assert!(engine.consume("b", "0").is_err());
        assert!(engine.consume("a", "0").is_err());
        assert_eq!(
            engine.consume("a", "1").unwrap().notify_target,
            Some(DeliveryTarget::bot("bot"))
        );
        assert!(engine.consume("a", "1").is_err());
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
