use crate::command_output::{local_credentials, send};
use std::time::Duration;

#[derive(Debug, clap::Subcommand)]
pub(super) enum Command {
    /// List built-in MCP apps and their connection status
    Catalog,
}

pub(super) async fn catalog() -> Result<(), String> {
    let config = pontia_config::AppConfig::from_env().map_err(|e| e.to_string())?;
    let (addr, token) = local_credentials(&config)?;
    let data = send(
        reqwest::Client::new()
            .get(format!("http://{addr}/local/mcp/catalog"))
            .timeout(Duration::from_secs(30))
            .bearer_auth(token),
    )
    .await?;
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
