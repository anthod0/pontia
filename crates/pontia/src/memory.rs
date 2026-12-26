use clap::Subcommand;
use serde_json::{Value, json};

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Manage on-device semantic search
    #[command(subcommand)]
    Semantic(Action),
}

#[derive(Debug, Subcommand)]
pub enum Action {
    /// Show model, download, disk usage and indexing status
    Status,
    /// Enable semantic search and prepare local assets
    Enable,
    /// Stop semantic search and retain downloaded assets and vectors
    Disable,
    /// Start or resume indexing existing memories
    Backfill,
    /// Pause indexing existing memories
    Pause,
    /// Cancel backfill and keep completed embeddings
    Cancel,
    /// Disable semantic search and remove local models, runtime and vectors
    Purge,
}

pub async fn run(Command::Semantic(action): Command) -> Result<(), String> {
    use Action::*;
    let config = pontia_config::AppConfig::from_env().map_err(|e| e.to_string())?;
    let addr = pontia::lifecycle::local_health_addr(config.bind_addr);
    let base = format!("http://{addr}/api/v1");
    let semantic = format!("{base}/memories/semantic");
    let client = reqwest::Client::new();
    let send = |request: reqwest::RequestBuilder| async {
        let request = if let Some(token) = &config.external_api_token {
            request.bearer_auth(token)
        } else {
            request
        };
        let response = request.send().await.map_err(|e| e.to_string())?;
        let code = response.status();
        let body: Value = response.json().await.map_err(|e| e.to_string())?;
        if !code.is_success() {
            return Err(format!(
                "{code}: {}",
                body["error"]["message"]
                    .as_str()
                    .unwrap_or("Request failed")
            ));
        }
        Ok(body)
    };
    let status = || client.get(format!("{semantic}/status"));
    let request = match action {
        Status => status(),
        Enable | Disable => client
            .patch(format!("{base}/system/settings"))
            .json(&json!({"semantic_search": {"enabled": matches!(action, Enable)}})),
        Purge => client.post(format!("{semantic}/purge")),
        Backfill | Pause | Cancel => {
            let operation = match action {
                Pause => "pause",
                Cancel => "cancel",
                _ => match send(status()).await?["backfill"]["status"].as_str() {
                    Some("paused" | "failed") => "resume",
                    _ => "start",
                },
            };
            client
                .post(format!("{semantic}/backfill"))
                .json(&json!({"action": operation}))
        }
    };
    let body = send(request).await?;
    println!("{body:#}");
    if matches!(action, Status) {
        println!(
            "Powered by EmbeddingGemma-300M\nGemma Terms of Use  https://ai.google.dev/gemma/terms"
        );
    }
    Ok(())
}
