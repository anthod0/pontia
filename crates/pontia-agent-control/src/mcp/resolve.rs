use super::{AuthMode, Fields, McpServer, McpService, Transport, vault};
use pontia_core::{Result, SessionMode};
use std::{sync::Arc, time::Duration};

const REFRESH_BUDGET: Duration = Duration::from_secs(2);

#[derive(sqlx::FromRow)]
struct LaunchServer {
    #[sqlx(flatten)]
    server: McpServer,
    access_token_secret_id: Option<String>,
}

#[derive(Default)]
pub struct SessionMcpServers {
    pub servers: Vec<ResolvedMcpServer>,
    pub warnings: Vec<String>,
}

// These values contain credentials. Keep them out of Debug and Serialize.
pub struct ResolvedMcpServer {
    pub name: String,
    pub transport: Transport,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
    pub env: Fields<String>,
    pub headers: Fields<String>,
}

impl crate::ClientControlStore {
    pub async fn session_mcp_servers(&self, session: &str) -> Vec<ResolvedMcpServer> {
        self.session_mcp_servers_for_agent(session, None).await
    }

    pub async fn session_mcp_servers_for_agent(
        &self,
        session: &str,
        acp_agent_id: Option<&str>,
    ) -> Vec<ResolvedMcpServer> {
        let Some(service) = &self.mcp else {
            return Vec::new();
        };
        let scope = async {
            let (workspace, client): (Option<String>, String) = sqlx::query_as(
                "SELECT workspace_id,CASE WHEN client_type='acp'
                    THEN 'acp/' || coalesce(?, json_extract(metadata,'$.acp_agent_id')) ELSE client_type END
                    FROM sessions WHERE session_id=?",
            )
            .bind(acp_agent_id)
            .bind(session)
            .fetch_one(&self.pool)
            .await?;
            let mode = self.queries().session_mode(session).await?;
            Ok::<_, pontia_core::Error>((workspace, client, mode))
        }
        .await;
        let Ok((workspace, client, mode)) = scope else {
            tracing::warn!(
                session,
                "Cannot determine MCP scope, skipping external servers"
            );
            return Vec::new();
        };
        service
            .launch_servers(workspace.as_deref().unwrap_or_default(), &client, mode)
            .await
    }
}

impl ResolvedMcpServer {
    // Claude and Pi use the same named transport objects on their private channels.
    pub fn sdk_config(self) -> (String, serde_json::Value) {
        use serde_json::json;
        let config = match self.transport {
            Transport::Stdio => {
                json!({"type":"stdio","command":self.command,"args":self.args,"env":self.env})
            }
            Transport::Http | Transport::Sse => {
                json!({"type":self.transport,"url":self.url,"headers":self.headers})
            }
        };
        (self.name, config)
    }
}

fn matches_clients(scope: Option<&[String]>, client: &str) -> bool {
    scope.is_none_or(|values| values.iter().any(|v| super::matches_client(v, client)))
}

fn matches_scope(scope: Option<&[String]>, value: &str) -> bool {
    scope.is_none_or(|values| values.iter().any(|v| v == value))
}

#[derive(sqlx::FromRow)]
struct DueRefresh {
    id: String,
    updated_at: String,
    transport: Transport,
    #[sqlx(rename = "clients_json", json(nullable))]
    clients: Option<Vec<String>>,
}

impl McpService {
    pub async fn launch_servers(
        self: &Arc<Self>,
        workspace: &str,
        client: &str,
        mode: SessionMode,
    ) -> Vec<ResolvedMcpServer> {
        match self
            .resolve_session_mcp_servers(workspace, client, mode)
            .await
        {
            Ok(result) => {
                for warning in result.warnings {
                    tracing::warn!(client, "{warning}");
                }
                result.servers
            }
            Err(_) => {
                tracing::warn!(client, "Cannot resolve external MCP servers, skipping");
                Vec::new()
            }
        }
    }

    pub async fn resolve_session_mcp_servers(
        self: &Arc<Self>,
        workspace_id: &str,
        client: &str,
        mode: SessionMode,
    ) -> Result<SessionMcpServers> {
        let mut result = SessionMcpServers::default();
        if matches!(mode, SessionMode::Bot | SessionMode::Memory) {
            return Ok(result);
        }
        let client_type = if client.starts_with("acp/") {
            "acp"
        } else {
            client
        };
        let due = sqlx::query_as::<_, DueRefresh>(
            "SELECT s.id,o.updated_at,s.transport,s.clients_json FROM mcp_servers s JOIN mcp_server_oauth o ON s.id=o.server_id
             WHERE s.enabled=1 AND s.auth_mode='oauth' AND o.refresh_token_secret_id IS NOT NULL
             AND o.access_token_expires_at <= unixepoch()+120
             AND (s.workspace_ids_json IS NULL OR ? IN (SELECT value FROM json_each(s.workspace_ids_json)))",
        )
        .bind(workspace_id).fetch_all(&self.db).await?;
        // A cancelled Session launch must not abort a refresh after the provider rotates its token.
        let mut refreshes = Vec::new();
        for server in due {
            if matches_clients(server.clients.as_deref(), client)
                && super::supported_transports(client_type).contains(&server.transport)
            {
                let service = self.clone();
                refreshes.push(tokio::spawn(async move {
                    service.refresh(&server.id, &server.updated_at).await
                }));
            }
        }
        // Dropping the handles detaches slow requests so rotated tokens still get saved.
        if tokio::time::timeout(REFRESH_BUDGET, async {
            for refresh in refreshes {
                if !matches!(refresh.await, Ok(Ok(()))) {
                    result.warnings.push("MCP OAuth refresh unavailable".into());
                }
            }
        })
        .await
        .is_err()
        {
            result
                .warnings
                .push("MCP OAuth refresh continuing in background".into());
        }
        let servers = sqlx::query_as::<_, LaunchServer>(
            "SELECT s.*, o.access_token_secret_id FROM mcp_servers s
             LEFT JOIN mcp_server_oauth o ON s.id=o.server_id
                AND (o.access_token_expires_at IS NULL OR o.access_token_expires_at>unixepoch())
             WHERE s.enabled=1 ORDER BY s.name,s.id",
        )
        .fetch_all(&self.db)
        .await?;
        let dir = self.dir.clone();
        let workspace_id = workspace_id.to_owned();
        let client = client.to_owned();
        let client_type = client_type.to_owned();
        tokio::task::spawn_blocking(move || {
            for LaunchServer {
                server,
                access_token_secret_id,
            } in servers
            {
                if !matches_scope(server.workspace_ids.as_deref(), &workspace_id)
                    || !matches_clients(server.clients.as_deref(), &client)
                {
                    continue;
                }
                if !super::supported_transports(&client_type).contains(&server.transport) {
                    result.warnings.push(format!(
                        "Skipped MCP server {}: unsupported transport for {client_type}",
                        server.name
                    ));
                    continue;
                }
                let (Ok(env), Ok(mut headers)) = (
                    vault::resolve(&dir, server.env),
                    vault::resolve(&dir, server.headers),
                ) else {
                    result.warnings.push(format!(
                        "Skipped MCP server {}: secret unavailable",
                        server.name
                    ));
                    continue;
                };
                if server.auth_mode == AuthMode::OAuth {
                    let Some(token) = access_token_secret_id
                        .and_then(|k| vault::secret(&dir, &k).ok())
                        .filter(|v| !v.is_empty())
                    else {
                        result.warnings.push(format!(
                            "Skipped MCP server {}: OAuth authorization unavailable",
                            server.name
                        ));
                        continue;
                    };
                    headers.insert("Authorization".into(), format!("Bearer {token}"));
                }
                let mut url = server.url;
                if headers.keys().any(|name| name.starts_with('?')) {
                    let Ok(mut endpoint) = reqwest::Url::parse(url.as_deref().unwrap_or_default())
                    else {
                        result.warnings.push(format!(
                            "Skipped MCP server {}: invalid endpoint",
                            server.name
                        ));
                        continue;
                    };
                    for (name, value) in headers.extract_if(.., |name, _| name.starts_with('?')) {
                        endpoint.query_pairs_mut().append_pair(&name[1..], &value);
                    }
                    url = Some(endpoint.into());
                }
                result.servers.push(ResolvedMcpServer {
                    name: server.name,
                    transport: server.transport,
                    command: server.command,
                    args: server.args.unwrap_or_default(),
                    url,
                    env,
                    headers,
                });
            }
            result
        })
        .await
        .map_err(|e| std::io::Error::other(e).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn query_secrets_are_only_added_at_launch() {
        let root = tempfile::tempdir().unwrap();
        let db = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
            .await
            .unwrap();
        pontia_storage_sqlite::run_migrations(&db).await.unwrap();
        let service = Arc::new(McpService::new(db, root.path(), &Default::default()));
        let mut input = serde_json::json!({"name":"maps","transport":"http","url":"https://maps.example/mcp?format=0",
            "query_secrets":{"key":{"kind":"secret","value":"test&x=1+"}},
            "headers":{"Accept":{"kind":"plain","value":"text/event-stream"}}});
        let saved = service
            .save(None, serde_json::from_value(input.clone()).unwrap())
            .await
            .unwrap();
        let view = serde_json::to_value(&saved).unwrap();
        assert_eq!(view["url"], input["url"]);
        assert_eq!(view["query_secrets"]["key"]["is_set"], true);
        assert_eq!(view["headers"], input["headers"]);
        assert!(!view.to_string().contains("test&"));
        let stored: String = sqlx::query_scalar("SELECT url || headers_json FROM mcp_servers")
            .fetch_one(&service.db)
            .await
            .unwrap();
        assert!(!stored.contains("test&"));
        input["query_secrets"]["key"] = serde_json::json!({"kind":"keep"});
        service
            .save(
                Some(&saved.id),
                serde_json::from_value(input.clone()).unwrap(),
            )
            .await
            .unwrap();
        let result = service
            .resolve_session_mcp_servers("w", "pi", SessionMode::Default)
            .await
            .unwrap();
        assert!(result.warnings.is_empty());
        assert_eq!(result.servers[0].headers.len(), 1);
        assert_eq!(
            result.servers[0].url.as_deref(),
            Some("https://maps.example/mcp?format=0&key=test%26x%3D1%2B")
        );
        input["url"] = serde_json::json!("https://other.example/mcp");
        assert!(
            service
                .save(Some(&saved.id), serde_json::from_value(input).unwrap())
                .await
                .is_err()
        );
        service.delete(&saved.id).await.unwrap();
        assert_eq!(std::fs::read_dir(&service.dir).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn legacy_scope_covers_future_acp_agents_only() {
        let root = tempfile::tempdir().unwrap();
        let db = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
            .await
            .unwrap();
        pontia_storage_sqlite::run_migrations(&db).await.unwrap();
        let service = Arc::new(McpService::new(db, root.path(), &Default::default()));
        let input = serde_json::json!({"name":"legacy","transport":"stdio","command":"tool","clients":["acp"]});
        service
            .save(None, serde_json::from_value(input).unwrap())
            .await
            .unwrap();
        for (client, count) in [("acp/future", 1), ("codex", 0)] {
            let result = service
                .resolve_session_mcp_servers("w", client, SessionMode::Default)
                .await
                .unwrap();
            assert_eq!(result.servers.len(), count);
        }
    }

    #[tokio::test]
    async fn internal_modes_never_access_storage() {
        let root = tempfile::tempdir().unwrap();
        let db = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let service = Arc::new(McpService::new(db, root.path(), &Default::default()));
        for mode in [SessionMode::Bot, SessionMode::Memory] {
            let result = service
                .resolve_session_mcp_servers("w", "pi", mode)
                .await
                .unwrap();
            assert!(result.servers.is_empty() && result.warnings.is_empty());
        }
    }
}
