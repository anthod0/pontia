use super::*;
use pontia_agent_control::mcp::{McpServer, Transport};
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Deserialize)]
struct Preset {
    url: String,
    auth: AuthMode,
    query: Option<String>,
    client: Option<String>,
}

static PRESETS: LazyLock<BTreeMap<String, Preset>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../../apps/dashboard/src/pages/mcp/catalog/connections.json"
    ))
    .expect("built-in MCP catalog")
});

impl Preset {
    fn matches(&self, server: &McpServer, url: &str) -> bool {
        server.transport == Transport::Http
            && server.auth_mode == self.auth
            && url.trim_end_matches('/') == self.url.trim_end_matches('/')
            && self
                .query
                .as_ref()
                .is_none_or(|key| server.has_query_secret(key))
            && self.client.as_ref().is_none_or(|client| {
                server.url.as_deref() == Some(&self.url) && server.uses_device_client(client)
            })
    }
}

pub(super) fn preset_id(server: &McpServer) -> Option<&'static str> {
    if let Some(id) = &server.preset_id {
        return PRESETS.get_key_value(id).map(|(key, _)| key.as_str());
    }
    let url = reqwest::Url::parse(server.url.as_deref()?).ok()?;
    PRESETS
        .iter()
        .find(|(_, p)| p.matches(server, url.as_str()))
        .map(|(key, _)| key.as_str())
}

pub(crate) async fn catalog(State(app): State<AppState>) -> Result<Response, ApiError> {
    let servers = app.control().mcp_servers().list().await?;
    let mut installed = std::collections::HashMap::new();
    for server in servers {
        let Some(id) = preset_id(&server) else {
            continue;
        };
        let connected = server.enabled && server.secrets_ready() && server.is_connected();
        if server.preset_id.is_some() {
            installed.insert(id, connected);
        } else {
            installed.entry(id).or_insert(connected);
        }
    }
    let rows = PRESETS
        .keys()
        .map(|id| {
            (
                id,
                if installed.get(id.as_str()) == Some(&true) {
                    "connected"
                } else {
                    "available"
                },
            )
        })
        .collect::<Vec<_>>();
    Ok(ok(json!(rows)).into_response())
}
