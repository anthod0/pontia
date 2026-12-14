use super::{Fields, McpServer, McpService, Transport, vault};
use pontia_core::{Result, SessionMode};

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

fn matches_scope(scope: Option<&[String]>, value: &str) -> bool {
    scope.is_none_or(|values| values.iter().any(|v| v == value))
}

impl McpService {
    pub async fn resolve_session_mcp_servers(
        &self,
        workspace_id: &str,
        client_type: &str,
        mode: SessionMode,
    ) -> Result<SessionMcpServers> {
        let mut result = SessionMcpServers::default();
        if matches!(mode, SessionMode::Bot | SessionMode::Restricted) {
            return Ok(result);
        }
        // Serialize with edits so the row and its secret files describe the same revision.
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let servers = sqlx::query_as::<_, McpServer>(
            "SELECT * FROM mcp_servers WHERE enabled=1 ORDER BY name,id",
        )
        .fetch_all(&mut *tx)
        .await?;
        for server in servers {
            if !matches_scope(server.workspace_ids.as_deref(), workspace_id)
                || !matches_scope(server.clients.as_deref(), client_type)
            {
                continue;
            }
            if !super::supported_transports(client_type).contains(&server.transport) {
                result.warnings.push(format!(
                    "Skipped MCP server {}: unsupported transport for {client_type}",
                    server.name
                ));
                continue;
            }
            let (Ok(env), Ok(headers)) = (
                vault::resolve(&self.dir, server.env),
                vault::resolve(&self.dir, server.headers),
            ) else {
                result.warnings.push(format!(
                    "Skipped MCP server {}: secret unavailable",
                    server.name
                ));
                continue;
            };
            result.servers.push(ResolvedMcpServer {
                name: server.name,
                transport: server.transport,
                command: server.command,
                args: server.args.unwrap_or_default(),
                url: server.url,
                env,
                headers,
            });
        }
        tx.commit().await?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn restricted_modes_never_access_storage() {
        let root = tempfile::tempdir().unwrap();
        let db = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
        let service = McpService {
            db,
            dir: root.path().join("mcp-secrets"),
        };
        for mode in [SessionMode::Bot, SessionMode::Restricted] {
            let result = service
                .resolve_session_mcp_servers("w", "pi", mode)
                .await
                .unwrap();
            assert!(result.servers.is_empty() && result.warnings.is_empty());
        }
    }
}
