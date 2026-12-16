use clap::{Args, Subcommand};
use pontia_agent_control::agent_clients::AgentClientDetails;
use pontia_agent_control::client_contract::DetectionStatus;
use pontia_config::AppConfig;
use reqwest::Method;
use serde_json::{Value, json};

mod install;

const CLIENT_HELP: &str = "\
Local install and upgrade can run offline. Other management commands require a running service. Output is JSON, except for 'list' without --json.

For Client setup, see https://pontia.dev/docs/agent-clients.md\n";

#[derive(Debug, Args)]
#[command(after_help = CLIENT_HELP)]
pub struct ClientCommand {
    #[command(subcommand)]
    command: ClientCommandKind,
}

#[derive(Debug, Subcommand)]
enum ClientCommandKind {
    /// List all Agent Client entries
    List {
        /// Print the full entries as JSON
        #[arg(long)]
        json: bool,
    },
    /// Install a registered Agent Client locally
    Install(install::Options),
    /// Upgrade Codex locally or check client versions
    Upgrade(install::UpgradeOptions),
    /// Show one entry
    Show(Target),
    /// Allow new Sessions to use an entry
    Enable(Target),
    /// Stop new Sessions from using an entry
    Disable(Target),
    /// Delete an entry's saved settings, which also disables it
    Reset(Target),
}

#[derive(Debug, Args)]
struct Target {
    /// Entry short ID, e.g. pi or codex
    client: String,
}

pub struct ClientApi {
    http: reqwest::Client,
    base: reqwest::Url,
    token: Option<String>,
}

impl ClientApi {
    pub fn new(config: &AppConfig) -> Result<Self, String> {
        let addr = crate::lifecycle::local_health_addr(config.bind_addr);
        Ok(Self {
            http: reqwest::Client::new(),
            base: reqwest::Url::parse(&format!("http://{addr}/api/v1/agent-clients"))
                .map_err(|error| error.to_string())?,
            token: config.external_api_token.clone(),
        })
    }

    fn authorized(&self, method: Method, url: reqwest::Url) -> reqwest::RequestBuilder {
        let request = self.http.request(method, url);
        match &self.token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    }

    pub async fn shutdown(
        &self,
        action: &pontia_agent_control::runtime::shutdown::ShutdownRequest,
    ) -> Result<Option<reqwest::Response>, String> {
        let url = self
            .base
            .join("/local/shutdown")
            .map_err(|e| e.to_string())?;
        let response = self
            .authorized(Method::POST, url)
            .json(action)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = response.status();
        if status.is_success() {
            return Ok(Some(response));
        }
        let body: Value = response.json().await.map_err(|e| e.to_string())?;
        let message = body["error"]["message"]
            .as_str()
            .unwrap_or("Shutdown request failed");
        if status == reqwest::StatusCode::CONFLICT && body["error"]["code"] == "different_instance"
        {
            return Ok(None);
        }
        if body["error"]["code"] == "shutdown_failed" {
            return Err(message.into());
        }
        Err(format!("{status}: {message}"))
    }

    async fn request(
        &self,
        method: Method,
        segments: &[&str],
        body: Option<Value>,
    ) -> Result<Value, String> {
        let mut url = self.base.clone();
        if !segments.is_empty() {
            url.path_segments_mut()
                .map_err(|_| "Invalid API URL")?
                .extend(segments);
        }
        let mut request = self.authorized(method, url);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request
            .send()
            .await
            .map_err(|error| format!("Client management request failed: {error}"))?;
        let status = response.status();
        let envelope: Value = response
            .json()
            .await
            .map_err(|error| format!("Invalid service response: {error}"))?;
        if !status.is_success() {
            return Err(format!(
                "{status}: {}",
                envelope["error"]["message"]
                    .as_str()
                    .unwrap_or("Client management failed")
            ));
        }
        envelope
            .get("data")
            .cloned()
            .ok_or_else(|| "Service response has no data".into())
    }

    pub async fn list(&self) -> Result<Vec<AgentClientDetails>, String> {
        self.list_as().await
    }

    pub async fn list_as<T: serde::de::DeserializeOwned>(&self) -> Result<Vec<T>, String> {
        let data = self.request(Method::GET, &[], None).await?;
        serde_json::from_value(data["agent_clients"].clone()).map_err(|error| error.to_string())
    }

    async fn refresh_version(&self, client: &str, key: &str) -> Result<(), String> {
        self.request(Method::POST, &[client, key, "refresh"], None)
            .await?;
        Ok(())
    }

    pub async fn patch(&self, client: &str, key: &str, settings: Value) -> Result<Value, String> {
        self.request(Method::PATCH, &[client, key], Some(settings))
            .await
    }
}

pub async fn run(command: ClientCommand, config: &AppConfig) -> Result<String, String> {
    let api = ClientApi::new(config)?;
    let result = match command.command {
        ClientCommandKind::List { json } => {
            let entries = api.list().await?;
            if !json {
                return Ok(table(&entries));
            }
            let entries: Vec<_> = entries
                .iter()
                .map(|entry| ListedClient {
                    installed: installed(entry),
                    entry,
                })
                .collect();
            json!({"agent_clients": entries})
        }
        ClientCommandKind::Install(options) => {
            install::run(
                options,
                config.clone(),
                pontia_runtime::client_operations::Action::Install,
                Default::default(),
            )
            .await?
        }
        ClientCommandKind::Upgrade(options) => install::upgrade(options, config.clone()).await?,
        command => manage(&api, command).await?,
    };
    serde_json::to_string_pretty(&result).map_err(|error| error.to_string())
}

#[derive(serde::Serialize)]
struct ListedClient<'a> {
    #[serde(flatten)]
    entry: &'a AgentClientDetails,
    installed: bool,
}

fn installed(entry: &AgentClientDetails) -> bool {
    entry.detection.status == DetectionStatus::Detected
}

fn table(entries: &[AgentClientDetails]) -> String {
    let mut rows =
        vec![["CLIENT", "NAME", "TYPE", "STATUS", "INSTALLED", "VERSION"].map(String::from)];
    rows.extend(entries.iter().map(|entry| {
        [
            entry.short_id.clone(),
            entry.name.clone(),
            entry.client_type.clone(),
            if entry.enabled { "enabled" } else { "disabled" }.into(),
            if installed(entry) { "yes" } else { "no" }.into(),
            entry.version.clone().unwrap_or_else(|| "-".into()),
        ]
    }));
    let widths: Vec<usize> = (0..rows[0].len())
        .map(|column| {
            rows.iter()
                .map(|row| row[column].chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    rows.iter()
        .map(|row| {
            let line: Vec<String> = row
                .iter()
                .zip(&widths)
                .map(|(cell, width)| format!("{cell:<width$}"))
                .collect();
            line.join("  ").trim_end().to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

async fn manage(api: &ClientApi, command: ClientCommandKind) -> Result<Value, String> {
    let target = match &command {
        ClientCommandKind::List { .. }
        | ClientCommandKind::Install(_)
        | ClientCommandKind::Upgrade(_) => unreachable!(),
        ClientCommandKind::Show(target)
        | ClientCommandKind::Enable(target)
        | ClientCommandKind::Disable(target)
        | ClientCommandKind::Reset(target) => target,
    };
    let entries = api.list().await?;
    let entry = entries
        .iter()
        .find(|entry| target.client == entry.short_id)
        .ok_or_else(|| "Client not found; use pontia client list".to_string())?;
    let identity = &[entry.client_type.as_str(), entry.client_key.as_str()];
    match command {
        ClientCommandKind::Show(_) => api.request(Method::GET, identity, None).await,
        ClientCommandKind::Reset(_) => api.request(Method::DELETE, identity, None).await,
        ClientCommandKind::Enable(_) => {
            api.patch(
                &entry.client_type,
                &entry.client_key,
                json!({"enabled": true}),
            )
            .await
        }
        ClientCommandKind::Disable(_) => {
            api.patch(
                &entry.client_type,
                &entry.client_key,
                json!({"enabled": false}),
            )
            .await
        }
        ClientCommandKind::List { .. }
        | ClientCommandKind::Install(_)
        | ClientCommandKind::Upgrade(_) => unreachable!(),
    }
}
