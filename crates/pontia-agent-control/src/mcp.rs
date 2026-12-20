mod oauth;
pub use oauth::{AuthMode, DeviceLogin, DevicePollResult, OAuthCallback, OAuthInput, OAuthView};
mod resolve;
mod vault;

use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool, types::Json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use uuid::Uuid;
use vault::{SecretChanges, StoredValue};

pub use resolve::{ResolvedMcpServer, SessionMcpServers};

type Fields<T> = BTreeMap<String, T>;

#[derive(Clone, Copy, Serialize, Deserialize, sqlx::Type, PartialEq)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum Transport {
    Stdio,
    Http,
    Sse,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FieldInput {
    Plain { value: String },
    Secret { value: String },
    Placeholder,
    Keep,
    Clear,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveMcpServer {
    pub preset_id: Option<String>,
    pub auth_mode: Option<AuthMode>,
    pub oauth: Option<OAuthInput>,
    pub name: String,
    pub enabled: Option<bool>,
    pub transport: Transport,
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    pub url: Option<String>,
    #[serde(default)]
    pub env: Fields<FieldInput>,
    #[serde(default)]
    pub headers: Fields<FieldInput>,
    #[serde(default)]
    pub query_secrets: Fields<FieldInput>,
    #[serde(default, deserialize_with = "deserialize_scope")]
    pub workspace_ids: Option<Option<Vec<String>>>,
    #[serde(default, deserialize_with = "deserialize_scope")]
    pub clients: Option<Option<Vec<String>>>,
}

// Omission keeps the current scope. Only an explicit null selects all on update.
fn deserialize_scope<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<Vec<String>>>, D::Error> {
    Deserialize::deserialize(d).map(Some)
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct McpSecrets {
    env: Fields<String>,
    headers: Fields<String>,
    query_secrets: Fields<String>,
}

#[derive(sqlx::FromRow, Serialize)]
pub struct McpServer {
    pub preset_id: Option<String>,
    pub auth_mode: AuthMode,
    #[sqlx(skip)]
    pub oauth: Option<OAuthView>,
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub transport: Transport,
    pub command: Option<String>,
    #[sqlx(rename = "args_json", json(nullable))]
    pub args: Option<Vec<String>>,
    pub url: Option<String>,
    #[sqlx(rename = "env_json", json(nullable))]
    #[serde(serialize_with = "vault::redact")]
    env: Option<Fields<StoredValue>>,
    #[sqlx(rename = "headers_json", json(nullable))]
    #[serde(serialize_with = "vault::redact")]
    headers: Option<Fields<StoredValue>>,
    #[sqlx(skip)]
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "vault::redact"
    )]
    query_secrets: Option<Fields<StoredValue>>,
    #[sqlx(rename = "workspace_ids_json", json(nullable))]
    pub workspace_ids: Option<Vec<String>>,
    #[sqlx(rename = "clients_json", json(nullable))]
    pub clients: Option<Vec<String>>,
    pub created_at: String,
    pub updated_at: String,
}

impl McpServer {
    fn check_version(&self, expected: Option<&str>) -> Result<()> {
        if expected.is_some_and(|value| value != self.updated_at) {
            return Err(Error::Conflict {
                code: "mcp_changed",
                message: "MCP server changed. Review the updated configuration.".into(),
            });
        }
        Ok(())
    }

    fn fields(&self) -> impl Iterator<Item = &StoredValue> {
        [&self.env, &self.headers, &self.query_secrets]
            .into_iter()
            .flatten()
            .flat_map(|fields| fields.values())
    }

    pub fn secrets_ready(&self) -> bool {
        self.fields()
            .all(|field| !matches!(field, StoredValue::Secret { is_set: false, .. }))
    }

    fn require_draft(&self) -> Result<()> {
        if self.enabled
            || self.preset_id.is_some()
            || self.fields().any(|field| {
                matches!(
                    field,
                    StoredValue::Secret {
                        secret_id: Some(_),
                        ..
                    }
                )
            })
            || self.oauth.as_ref().is_some_and(|o| o.has_credentials)
        {
            return Err(Error::Conflict {
                code: "mcp_not_draft",
                message: "Only disabled custom MCP servers without credentials can be modified"
                    .into(),
            });
        }
        Ok(())
    }

    pub fn has_query_secret(&self, key: &str) -> bool {
        self.query_secrets
            .as_ref()
            .is_some_and(|fields| fields.contains_key(key))
    }
}

pub struct McpService {
    clients: BTreeSet<String>,
    db: SqlitePool,
    dir: PathBuf,
    oauth: oauth::Engine,
}

fn supported_transports(client: &str) -> &'static [Transport] {
    use Transport::*;
    match client {
        "claude-agent" | "acp" => &[Stdio, Http, Sse],
        "codex" | "pi" => &[Stdio, Http],
        _ => &[],
    }
}

fn matches_client(scope: &str, client: &str) -> bool {
    scope == client || (scope == "acp" && client.starts_with("acp/"))
}

fn clients_overlap(a: Option<&[String]>, b: Option<&[String]>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.iter().any(|x| {
            b.iter()
                .any(|y| matches_client(x, y) || matches_client(y, x))
        }),
        _ => true,
    }
}

fn overlaps(a: Option<&[String]>, b: Option<&[String]>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.iter().any(|v| b.contains(v)),
        _ => true,
    }
}

impl McpService {
    async fn validate_scope(
        &self,
        conn: &mut SqliteConnection,
        id: &str,
        name: &str,
        enabled: bool,
        workspaces: Option<&[String]>,
        clients: Option<&[String]>,
    ) -> Result<()> {
        if let Some(ids) = workspaces {
            if ids.is_empty() {
                return Err(Error::Domain(
                    "Select at least one workspace or all workspaces".into(),
                ));
            }
            let count: i64 = sqlx::query_scalar("SELECT count(*) FROM workspaces WHERE state='active' AND workspace_id IN (SELECT value FROM json_each(?))")
            .bind(Json(ids)).fetch_one(&mut *conn).await?;
            if count as usize != ids.len() {
                return Err(Error::Domain(
                    "Unknown, deleted or duplicate MCP workspace".into(),
                ));
            }
        }
        if let Some(clients) = clients
            && (clients.is_empty() || clients.iter().any(|c| !self.clients.contains(c)))
        {
            return Err(Error::Domain(
                "Select supported MCP clients or all clients".into(),
            ));
        }
        if enabled {
            let others = sqlx::query_as::<_, McpServer>(
                "SELECT * FROM mcp_servers WHERE enabled=1 AND name=? AND id<>?",
            )
            .bind(name)
            .bind(id)
            .fetch_all(conn)
            .await?;
            if others.iter().any(|other| {
                overlaps(workspaces, other.workspace_ids.as_deref())
                    && clients_overlap(clients, other.clients.as_deref())
            }) {
                return Err(Error::Conflict {
                    code: "mcp_scope_conflict",
                    message:
                        "Enabled MCP servers with this name overlap in both workspace and client"
                            .into(),
                });
            }
        }
        Ok(())
    }
}

impl SaveMcpServer {
    fn fields(&self) -> impl Iterator<Item = &FieldInput> {
        self.env
            .values()
            .chain(self.headers.values())
            .chain(self.query_secrets.values())
    }

    fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(Error::Domain("MCP name is required".into()));
        }
        match self.transport {
            Transport::Stdio => {
                if self.command.as_deref().is_none_or(|c| c.trim().is_empty())
                    || self.url.is_some()
                    || !self.headers.is_empty()
                    || !self.query_secrets.is_empty()
                {
                    return Err(Error::Domain(
                        "stdio requires a command and accepts only args and env".into(),
                    ));
                }
            }
            Transport::Http | Transport::Sse => {
                if self.command.is_some()
                    || !self.args.is_empty()
                    || !self.env.is_empty()
                    || self.headers.keys().any(|name| name.starts_with('?'))
                {
                    return Err(Error::Domain("Invalid remote MCP fields".into()));
                }
                let url = self
                    .url
                    .as_deref()
                    .and_then(|s| reqwest::Url::parse(s).ok())
                    .filter(|url| {
                        matches!(url.scheme(), "http" | "https")
                            && url.username().is_empty()
                            && url.password().is_none()
                    })
                    .ok_or_else(|| {
                        Error::Domain(
                            "Remote MCP requires an HTTP(S) URL without credentials".into(),
                        )
                    })?;
                for (name, field) in &self.query_secrets {
                    if url.scheme() != "https"
                        || name.trim().is_empty()
                        || matches!(field, FieldInput::Plain { .. })
                        || url.query_pairs().any(|(key, _)| key == name.as_str())
                    {
                        return Err(Error::Domain("Invalid MCP query secret or endpoint".into()));
                    }
                }
            }
        }
        Ok(())
    }
}

async fn load(conn: &mut SqliteConnection, id: &str) -> Result<McpServer> {
    let mut server: McpServer = sqlx::query_as("SELECT * FROM mcp_servers WHERE id=?")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| Error::NotFound("MCP server not found".into()))?;
    server.read_oauth(conn).await?;
    Ok(server)
}

impl McpService {
    pub(crate) fn new(
        db: SqlitePool,
        home: &std::path::Path,
        registry: &crate::clients::ClientRegistry,
    ) -> Self {
        let mut clients = BTreeSet::from(["acp".to_owned()]);
        for entry in registry.registrations() {
            let kind = entry.spec.client_type;
            if kind == "acp" {
                if let Some(config) = &entry.configuration {
                    clients.extend(config.keys().into_iter().map(|key| format!("acp/{key}")));
                }
            } else if !supported_transports(kind).is_empty() {
                clients.insert(kind.to_owned());
            }
        }
        Self {
            clients,
            db,
            oauth: oauth::Engine::new(),
            dir: home.join("mcp-secrets"),
        }
    }

    fn check_files(&self, server: &mut McpServer) {
        for fields in [&mut server.env, &mut server.headers].into_iter().flatten() {
            for value in fields.values_mut() {
                value.check_file(&self.dir);
            }
        }
    }

    fn view(&self, mut server: McpServer) -> McpServer {
        self.check_files(&mut server);
        if let Some(headers) = &mut server.headers {
            for (name, field) in headers.extract_if(.., |name, _| name.starts_with('?')) {
                server
                    .query_secrets
                    .get_or_insert_default()
                    .insert(name[1..].to_owned(), field);
            }
        }
        server
    }

    pub async fn list(&self) -> Result<Vec<McpServer>> {
        let mut tx = self.db.begin().await?;
        let mut servers =
            sqlx::query_as::<_, McpServer>("SELECT * FROM mcp_servers ORDER BY name,id")
                .fetch_all(&mut *tx)
                .await?;
        for server in &mut servers {
            server.read_oauth(&mut tx).await?;
        }
        tx.commit().await?;
        Ok(servers.into_iter().map(|s| self.view(s)).collect())
    }

    pub async fn get(&self, id: &str) -> Result<McpServer> {
        Ok(self.view(load(&mut *self.db.acquire().await?, id).await?))
    }

    pub async fn save(&self, id: Option<&str>, input: SaveMcpServer) -> Result<McpServer> {
        self.save_server(id, input, false).await
    }

    pub async fn save_draft(
        &self,
        id: Option<&str>,
        mut input: SaveMcpServer,
    ) -> Result<McpServer> {
        input.enabled = Some(false);
        if input.preset_id.is_some() {
            return Err(Error::Domain("Expected custom MCP server".into()));
        }
        if input
            .fields()
            .any(|f| matches!(f, FieldInput::Keep | FieldInput::Secret { .. }))
            || input
                .oauth
                .as_ref()
                .and_then(|o| o.client_secret.as_ref())
                .is_some_and(|s| !s.is_empty())
        {
            return Err(Error::Domain(
                "Use placeholders for MCP draft secrets".into(),
            ));
        }
        self.save_server(id, input, true).await
    }

    async fn save_server(
        &self,
        id: Option<&str>,
        input: SaveMcpServer,
        draft_only: bool,
    ) -> Result<McpServer> {
        input.validate()?;
        let _guard = match id {
            Some(id) => Some(self.oauth.lock(id).await),
            None => None,
        };
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let old = match id {
            Some(id) => Some(load(&mut tx, id).await?),
            None => None,
        };
        if draft_only && let Some(server) = &old {
            server.require_draft()?;
        }
        let id = id
            .map(str::to_owned)
            .unwrap_or_else(|| format!("mcp_{}", Uuid::now_v7()));
        let mode = input.validate_auth(old.as_ref())?;
        let reset = old.as_ref().is_some_and(|s| s.url != input.url);
        if old.as_ref().is_some_and(|s| {
            reset
                || s.command != input.command
                || s.args.as_deref().unwrap_or_default() != input.args
        }) && input.fields().any(|f| matches!(f, FieldInput::Keep))
        {
            return Err(Error::Domain(
                "Re-enter MCP secrets when changing the URL, command or arguments".into(),
            ));
        }
        let name = input.name.trim();
        let enabled = input
            .enabled
            .unwrap_or_else(|| old.as_ref().is_none_or(|s| s.enabled));
        let workspace_ids = input
            .workspace_ids
            .unwrap_or_else(|| old.as_ref().and_then(|s| s.workspace_ids.clone()));
        let clients = input
            .clients
            .unwrap_or_else(|| old.as_ref().and_then(|s| s.clients.clone()));
        self.validate_scope(
            &mut tx,
            &id,
            name,
            enabled,
            workspace_ids.as_deref(),
            clients.as_deref(),
        )
        .await?;
        let mut changes = SecretChanges::new(&self.dir);
        let env = changes.prepare(input.env, old.as_ref().and_then(|s| s.env.as_ref()))?;
        // '?' cannot start an HTTP header. Namespace query credentials in the same
        // vault reference map so replacement and deletion stay transactional.
        let mut fields = input.headers;
        for (name, field) in input.query_secrets {
            fields.insert(format!("?{name}"), field);
        }
        let headers = changes.prepare(fields, old.as_ref().and_then(|s| s.headers.as_ref()))?;
        sqlx::query(r#"INSERT INTO mcp_servers
            (preset_id,auth_mode,id,name,enabled,transport,command,args_json,url,env_json,headers_json,workspace_ids_json,clients_json,created_at,updated_at)
            VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now'),strftime('%Y-%m-%dT%H:%M:%fZ','now'))
            ON CONFLICT(id) DO UPDATE SET auth_mode=excluded.auth_mode,name=excluded.name,enabled=excluded.enabled,transport=excluded.transport,
            command=excluded.command,args_json=excluded.args_json,url=excluded.url,env_json=excluded.env_json,
            headers_json=excluded.headers_json,workspace_ids_json=excluded.workspace_ids_json,clients_json=excluded.clients_json,
            updated_at=excluded.updated_at"#)
            .bind(input.preset_id).bind(mode).bind(&id).bind(name).bind(enabled).bind(input.transport).bind(input.command)
            .bind(Json(input.args)).bind(input.url).bind(Json(env)).bind(Json(headers))
            .bind(workspace_ids.map(Json)).bind(clients.map(Json)).execute(&mut *tx).await?;
        oauth::configure(&mut tx, &id, mode, input.oauth, reset, &mut changes).await?;
        let saved = load(&mut tx, &id).await?;
        changes.commit(tx).await?;
        self.oauth.cancel(&id);
        Ok(self.view(saved))
    }

    pub async fn set_enabled(&self, id: &str, enabled: bool) -> Result<McpServer> {
        self.patch(id, Some(enabled), None, None).await
    }

    pub async fn patch(
        &self,
        id: &str,
        enabled: Option<bool>,
        secrets: Option<McpSecrets>,
        expected_updated_at: Option<&str>,
    ) -> Result<McpServer> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let mut server = load(&mut tx, id).await?;
        server.check_version(expected_updated_at)?;
        let enabled = enabled.unwrap_or(server.enabled);
        self.check_files(&mut server);
        let mut changes = SecretChanges::new(&self.dir);
        if let Some(mut values) = secrets {
            if values.headers.keys().any(|k| k.starts_with('?')) {
                return Err(Error::Domain("Invalid header".into()));
            }
            for (key, value) in values.query_secrets {
                values.headers.insert(format!("?{key}"), value);
            }
            changes.fill(&mut server.env, values.env)?;
            changes.fill(&mut server.headers, values.headers)?;
            sqlx::query("UPDATE mcp_servers SET env_json=?,headers_json=? WHERE id=?")
                .bind(server.env.as_ref().map(Json))
                .bind(server.headers.as_ref().map(Json))
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        if enabled {
            if !server.secrets_ready() {
                return Err(Error::Domain(
                    "Fill missing MCP secrets before enabling".into(),
                ));
            }
            self.validate_scope(
                &mut tx,
                id,
                &server.name,
                true,
                server.workspace_ids.as_deref(),
                server.clients.as_deref(),
            )
            .await?;
        }
        sqlx::query("UPDATE mcp_servers SET enabled=?, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?")
            .bind(enabled).bind(id).execute(&mut *tx).await?;
        let saved = load(&mut tx, id).await?;
        changes.commit(tx).await?;
        Ok(self.view(saved))
    }

    pub async fn delete(&self, id: &str) -> Result<()> {
        self.delete_server(id, false).await
    }

    pub async fn delete_draft(&self, id: &str) -> Result<()> {
        self.delete_server(id, true).await
    }

    async fn delete_server(&self, id: &str, draft_only: bool) -> Result<()> {
        let _guard = self.oauth.lock(id).await;
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let server = load(&mut tx, id).await?;
        let mut changes = SecretChanges::new(&self.dir);
        if draft_only {
            server.require_draft()?;
        }
        changes.prepare(Fields::new(), server.env.as_ref())?;
        changes.prepare(Fields::new(), server.headers.as_ref())?;
        oauth::configure(&mut tx, id, AuthMode::None, None, true, &mut changes).await?;
        sqlx::query("DELETE FROM mcp_servers WHERE id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        changes.commit(tx).await?;
        self.oauth.cancel(id);
        Ok(())
    }
}
