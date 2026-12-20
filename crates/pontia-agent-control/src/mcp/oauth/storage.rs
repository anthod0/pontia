use super::*;
use crate::mcp::{SaveMcpServer, Transport};
use sqlx::SqliteConnection;

#[derive(Clone, Copy, Serialize, Deserialize, sqlx::Type, PartialEq)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum AuthMode {
    None,
    OAuth,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct OAuthInput {
    client_id: Option<String>,
    pub(in crate::mcp) client_secret: Option<String>,
    scopes: Option<Vec<String>>,
}

#[derive(Serialize)]
pub struct OAuthView {
    #[serde(skip)]
    pub(in crate::mcp) has_credentials: bool,
    status: &'static str,
    expires_at: Option<i64>,
    authorized_at: Option<i64>,
    has_refresh_token: bool,
    granted_scope: Option<String>,
    client_mode: &'static str,
    manual_client_id: Option<String>,
    manual_client_secret_is_set: bool,
    scopes: Vec<String>,
    last_error: Option<String>,
}

impl SaveMcpServer {
    pub(in crate::mcp) fn validate_auth(&self, old: Option<&McpServer>) -> Result<AuthMode> {
        let mode = self.auth_mode.unwrap_or_else(|| {
            if self.transport == Transport::Stdio {
                AuthMode::None
            } else {
                old.map_or(AuthMode::None, |s| s.auth_mode)
            }
        });
        if mode == AuthMode::OAuth {
            endpoint(self.url.as_deref().unwrap_or_default())?;
            if self
                .headers
                .keys()
                .any(|k| k.trim().eq_ignore_ascii_case("authorization"))
            {
                return Err(error("OAuth manages the Authorization header"));
            }
        } else if self.oauth.is_some() {
            return Err(error("OAuth configuration requires OAuth mode"));
        }
        Ok(mode)
    }
}

impl McpServer {
    pub fn is_connected(&self) -> bool {
        self.auth_mode == AuthMode::None
            || self
                .oauth
                .as_ref()
                .is_some_and(|oauth| matches!(oauth.status, "connected" | "expiring"))
    }

    pub fn uses_device_client(&self, client_id: &str) -> bool {
        self.oauth.as_ref().is_some_and(|oauth| {
            oauth.manual_client_id.as_deref() == Some(client_id)
                && !oauth.manual_client_secret_is_set
                && oauth.scopes.is_empty()
        })
    }

    pub(in crate::mcp) async fn read_oauth(&mut self, conn: &mut SqliteConnection) -> Result<()> {
        if self.auth_mode == AuthMode::OAuth {
            let r = Record::load(conn, &self.id).await?;
            let now = now();
            self.oauth = Some(OAuthView {
                has_credentials: r.access_token_secret_id.is_some()
                    || r.refresh_token_secret_id.is_some()
                    || r.manual_client_secret_id.is_some()
                    || r.dcr_client_secret_id.is_some(),
                status: if r.access_token_secret_id.is_none() {
                    if r.last_refresh_error.is_some() {
                        "reauth_required"
                    } else {
                        "unauthenticated"
                    }
                } else if r.refresh_token_secret_id.is_some() && r.last_refresh_error.is_none() {
                    "connected"
                } else if r.access_token_expires_at.is_some_and(|e| e <= now) {
                    "expired"
                } else if r.access_token_expires_at.is_some_and(|e| e <= now + 120) {
                    "expiring"
                } else {
                    "connected"
                },
                expires_at: r.access_token_expires_at,
                authorized_at: r.authorized_at,
                has_refresh_token: r.refresh_token_secret_id.is_some(),
                client_mode: if r.manual_client_id.is_some() {
                    "manual"
                } else if r.is_cimd() {
                    "cimd"
                } else {
                    "dcr"
                },
                granted_scope: r.granted_scope,
                manual_client_id: r.manual_client_id,
                manual_client_secret_is_set: r.manual_client_secret_id.is_some(),
                scopes: r.scopes,
                last_error: r.last_refresh_error,
            });
        }
        Ok(())
    }
}
#[derive(Default, sqlx::FromRow)]
pub(super) struct Record {
    pub(super) manual_client_id: Option<String>,
    pub(super) manual_client_secret_id: Option<String>,
    #[sqlx(json)]
    pub(super) scopes: Vec<String>,
    pub(super) resource: Option<String>,
    pub(super) authorization_server: Option<String>,
    pub(super) authorization_endpoint: Option<String>,
    pub(super) token_endpoint: Option<String>,
    pub(super) registration_endpoint: Option<String>,
    pub(super) revocation_endpoint: Option<String>,
    pub(super) token_endpoint_auth_method: Option<String>,
    pub(super) dcr_client_id: Option<String>,
    pub(super) dcr_client_secret_id: Option<String>,
    pub(super) dcr_client_secret_expires_at: Option<i64>,
    pub(super) dcr_redirect_uri: Option<String>,
    pub(super) access_token_secret_id: Option<String>,
    pub(super) refresh_token_secret_id: Option<String>,
    pub(super) token_type: Option<String>,
    pub(super) granted_scope: Option<String>,
    pub(super) access_token_expires_at: Option<i64>,
    pub(super) authorized_at: Option<i64>,
    pub(super) last_refresh_error: Option<String>,
    pub(super) updated_at: String,
}
impl Record {
    pub(super) fn is_cimd(&self) -> bool {
        self.dcr_client_id.as_deref() == Some(discovery::CIMD_ID)
    }

    pub(super) async fn save(&self, conn: &mut SqliteConnection, id: &str) -> Result<()> {
        sqlx::query(
            "INSERT OR REPLACE INTO mcp_server_oauth (
                server_id, manual_client_id, manual_client_secret_id, scopes, resource,
                authorization_server, authorization_endpoint, token_endpoint,
                registration_endpoint, revocation_endpoint, token_endpoint_auth_method,
                dcr_client_id, dcr_client_secret_id, dcr_client_secret_expires_at, dcr_redirect_uri,
                access_token_secret_id, refresh_token_secret_id, token_type, granted_scope,
                access_token_expires_at, authorized_at, last_refresh_error, updated_at
            ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        )
        .bind(id)
        .bind(&self.manual_client_id)
        .bind(&self.manual_client_secret_id)
        .bind(sqlx::types::Json(&self.scopes))
        .bind(&self.resource)
        .bind(&self.authorization_server)
        .bind(&self.authorization_endpoint)
        .bind(&self.token_endpoint)
        .bind(&self.registration_endpoint)
        .bind(&self.revocation_endpoint)
        .bind(&self.token_endpoint_auth_method)
        .bind(&self.dcr_client_id)
        .bind(&self.dcr_client_secret_id)
        .bind(self.dcr_client_secret_expires_at)
        .bind(&self.dcr_redirect_uri)
        .bind(&self.access_token_secret_id)
        .bind(&self.refresh_token_secret_id)
        .bind(&self.token_type)
        .bind(&self.granted_scope)
        .bind(self.access_token_expires_at)
        .bind(self.authorized_at)
        .bind(&self.last_refresh_error)
        .bind(
            time::OffsetDateTime::now_utc()
                .unix_timestamp_nanos()
                .to_string(),
        )
        .execute(conn)
        .await?;
        Ok(())
    }
    pub(super) async fn load(conn: &mut SqliteConnection, id: &str) -> Result<Self> {
        sqlx::query_as("SELECT * FROM mcp_server_oauth WHERE server_id=?")
            .bind(id)
            .fetch_optional(conn)
            .await?
            .ok_or_else(|| error("MCP OAuth is not configured"))
    }
    pub(super) fn clear_tokens(&mut self, c: &mut SecretChanges) -> Result<()> {
        c.replace(&mut self.access_token_secret_id, None)?;
        c.replace(&mut self.refresh_token_secret_id, None)?;
        self.token_type = None;
        self.granted_scope = None;
        self.access_token_expires_at = None;
        self.authorized_at = None;
        self.last_refresh_error = None;
        Ok(())
    }
    pub(super) fn clear_client(&mut self, c: &mut SecretChanges) -> Result<()> {
        self.clear_tokens(c)?;
        c.replace(&mut self.dcr_client_secret_id, None)?;
        self.dcr_client_id = None;
        self.dcr_client_secret_expires_at = None;
        self.dcr_redirect_uri = None;
        Ok(())
    }
}

pub(in crate::mcp) async fn configure(
    conn: &mut SqliteConnection,
    id: &str,
    mode: AuthMode,
    input: Option<OAuthInput>,
    reset: bool,
    c: &mut SecretChanges,
) -> Result<()> {
    let mut r = sqlx::query_as::<_, Record>("SELECT * FROM mcp_server_oauth WHERE server_id=?")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .unwrap_or_default();
    if reset || mode == AuthMode::None {
        r.clear_client(c)?;
        c.replace(&mut r.manual_client_secret_id, None)?;
        sqlx::query("DELETE FROM mcp_server_oauth WHERE server_id=?")
            .bind(id)
            .execute(&mut *conn)
            .await?;
        if mode == AuthMode::None {
            return Ok(());
        }
        r = Record::default();
    }
    if let Some(input) = input {
        if let Some(client) = input.client_id {
            let client = (!client.trim().is_empty()).then(|| client.trim().to_owned());
            if client != r.manual_client_id {
                r.clear_client(c)?;
                c.replace(&mut r.manual_client_secret_id, None)?;
                r.manual_client_id = client;
            }
        }
        if let Some(secret) = input.client_secret {
            if r.manual_client_id.is_none() && !secret.is_empty() {
                return Err(error("Client secret requires a client ID"));
            }
            r.clear_tokens(c)?;
            r.authorization_server = None;
            c.replace(
                &mut r.manual_client_secret_id,
                (!secret.is_empty()).then_some(secret),
            )?;
        }
        if let Some(scopes) = input.scopes
            && scopes != r.scopes
        {
            if scopes.iter().any(|s| {
                s.is_empty() || !s.bytes().all(|b| matches!(b,0x21|0x23..=0x5b|0x5d..=0x7e))
            }) {
                return Err(error("Invalid OAuth scope"));
            }
            r.clear_client(c)?;
            r.scopes = scopes;
        }
    }
    r.save(conn, id).await
}
