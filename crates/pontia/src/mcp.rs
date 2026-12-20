use crate::command_output::{local_credentials, print_data, send};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Debug, clap::Subcommand)]
pub(super) enum Command {
    /// List built-in MCP apps and their connection status
    Catalog,
    List {
        #[arg(long)]
        json: bool,
    },
    Get {
        id: String,
        #[arg(long)]
        json: bool,
    },
    /// Create a server. Bot sessions always create disabled drafts.
    Create(Server),
    /// Replace the configuration of an MCP server.
    Update {
        id: String,
        #[command(flatten)]
        server: Server,
    },
    Delete {
        id: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, clap::Args)]
pub(super) struct Server {
    #[arg(long)]
    name: String,
    #[arg(long,value_parser=["http","sse","stdio"])]
    transport: String,
    #[arg(long)]
    url: Option<String>,
    #[arg(long)]
    command: Option<String>,
    #[arg(long, allow_hyphen_values = true)]
    arg: Vec<String>,
    #[arg(long,value_parser=["none","oauth"])]
    auth: Option<String>,
    #[arg(long)]
    oauth_client_id: Option<String>,
    #[arg(long)]
    oauth_scope: Vec<String>,
    #[arg(long, value_name = "KEY=VALUE")]
    env: Vec<String>,
    #[arg(long, value_name = "KEY")]
    secret_env: Vec<String>,
    #[arg(long, value_name = "KEY=VALUE")]
    header: Vec<String>,
    #[arg(long, value_name = "KEY")]
    secret_header: Vec<String>,
    #[arg(long, value_name = "KEY")]
    secret_query: Vec<String>,
    #[arg(long)]
    workspace: Vec<String>,
    #[arg(long)]
    client: Vec<String>,
    #[arg(long)]
    json: bool,
}

fn fields(plain: &[String], slots: &[String]) -> Result<Value, String> {
    let mut fields = serde_json::Map::new();
    for item in plain {
        let (key, value) = item.split_once('=').ok_or("Expected KEY=VALUE")?;
        fields.insert(key.into(), json!({"kind":"plain","value":value}));
    }
    for key in slots {
        if key.contains('=') || fields.contains_key(key) {
            return Err("Specify only a unique secret field name".into());
        }
        fields.insert(key.clone(), json!({"kind":"placeholder"}));
    }
    Ok(Value::Object(fields))
}

impl Server {
    fn body(&self) -> Result<Value, String> {
        let mut body = json!({
            "name":self.name, "transport":self.transport, "url":self.url,
            "command":self.command, "args":self.arg, "auth_mode":self.auth,
            "env":fields(&self.env,&self.secret_env)?,
            "headers":fields(&self.header,&self.secret_header)?,
            "query_secrets":fields(&[],&self.secret_query)?
        });
        if self.oauth_client_id.is_some() || !self.oauth_scope.is_empty() {
            body["oauth"] = json!({"client_id":self.oauth_client_id,"scopes":self.oauth_scope});
        }
        if !self.workspace.is_empty() {
            body["workspace_ids"] = json!(self.workspace);
        }
        if !self.client.is_empty() {
            body["clients"] = json!(self.client);
        }
        if !self.secret_env.is_empty()
            || !self.secret_header.is_empty()
            || !self.secret_query.is_empty()
        {
            body["enabled"] = json!(false);
        }
        Ok(body)
    }
}

pub(super) async fn run(command: Command) -> Result<(), String> {
    let config = pontia_config::AppConfig::from_env().map_err(|e| e.to_string())?;
    let (addr, token) = local_credentials(&config)?;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}/local/mcp/servers");
    let item = |id: &str| -> Result<String, String> {
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err("Invalid MCP server id".into());
        }
        Ok(format!("{base}/{id}"))
    };
    let (request, json) = match command {
        Command::Catalog => {
            return catalog(
                client
                    .get(format!("http://{addr}/local/mcp/catalog"))
                    .bearer_auth(token),
            )
            .await;
        }
        Command::List { json } => (client.get(&base), json),
        Command::Get { id, json } => (client.get(item(&id)?), json),
        Command::Create(server) => (client.post(&base).json(&server.body()?), server.json),
        Command::Update { id, server } => {
            (client.put(item(&id)?).json(&server.body()?), server.json)
        }
        Command::Delete { id, json } => (client.delete(item(&id)?), json),
    };
    let mut data = send(request.timeout(Duration::from_secs(30)).bearer_auth(token)).await?;
    if let Some(id) = data["mcp_server"]["id"].as_str() {
        data["connect_app"] = json!(match data["mcp_server"]["preset_id"].as_str() {
            Some(preset) => format!("mcp:{preset}"),
            None => format!("mcp-server:{id}"),
        });
    }
    print_data(&data, json)
}

async fn catalog(request: reqwest::RequestBuilder) -> Result<(), String> {
    let data = send(request.timeout(Duration::from_secs(30))).await?;
    let rows: Vec<(String, String)> = serde_json::from_value(data).map_err(|e| e.to_string())?;
    for (id, status) in rows {
        println!("mcp:{id} {status}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    #[test]
    fn catalog_accepts_no_filters() {
        assert!(crate::Cli::try_parse_from(["pontia", "mcp", "catalog"]).is_ok());
        assert!(
            crate::Cli::try_parse_from(["pontia", "mcp", "catalog", "--query", "mail"]).is_err()
        );
    }
}
