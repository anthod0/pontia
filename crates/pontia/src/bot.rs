mod args;
mod output;

use std::{env, time::Duration};

use crate::command_output::{print_data, send};
use pontia_bot::identity::{TOOL_TOKEN_ENV, TOOL_TOKEN_HEADER};
use serde_json::json;
use std::net::SocketAddr;

pub(crate) use args::BotCommand;
use args::{BotTool, MemoryCommand};

pub(crate) async fn run(command: BotCommand) -> Result<(), String> {
    let session_id = env::var("PONTIA_SESSION_ID")
        .ok()
        .filter(|id| !id.trim().is_empty())
        .ok_or("Missing PONTIA_SESSION_ID; run bot tools inside a Pontia Session")?;
    let mut reason = None;
    let (endpoint, input, grouped) = match command.command {
        BotTool::Peer(peer) => {
            let (endpoint, input) = peer.request()?;
            (endpoint, input, false)
        }
        BotTool::Dreaming(input) => ("dreaming", json!(input), true),
        BotTool::Helper(input) => ("helper", json!(input), true),
        BotTool::Memory(input) => {
            let endpoint = match input.command {
                MemoryCommand::Retrieve { .. } => "helper",
                _ => "memory",
            };
            reason = input.reason;
            (endpoint, json!(input.command), true)
        }
        BotTool::Workspace(input) => ("workspace", json!(input), true),
        BotTool::ChatHistory(input) => ("chat-history", json!(input.into_query()), false),
        BotTool::SessionMessages(input) => ("session-messages", json!(input), false),
        BotTool::UpdateUser(input) => ("user", json!(input), false),
        BotTool::SetDescription { description } => {
            ("description", json!({ "description": description }), false)
        }
        BotTool::LinkMessage {
            message_id,
            related_to,
        } => (
            "link-message",
            json!({ "message_id": message_id, "related_to": related_to }),
            false,
        ),
        BotTool::Todo(command) => ("todo", json!(command), true),
        BotTool::SendToUser(input) => ("send-to-user", json!(input.into_request()?), false),
    };
    let mut request = if grouped {
        json!({"session_id": session_id, "command": input})
    } else {
        json!({"session_id": session_id, "input": input})
    };
    if endpoint == "memory" {
        request["reason"] = json!(reason);
    }
    let token_env = if endpoint.starts_with("peer/") {
        pontia_bot::conversation::peer::PEER_TOKEN_ENV
    } else {
        TOOL_TOKEN_ENV
    };
    let token = env::var(token_env).map_err(|_| format!("Missing {token_env}"))?;
    let addr: SocketAddr = env::var(pontia_bot::identity::TOOL_ADDR_ENV)
        .map_err(|_| "Missing PONTIA_BOT_API_ADDR")?
        .parse()
        .map_err(|_| "Invalid PONTIA_BOT_API_ADDR")?;
    let request = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|err| err.to_string())?
        .post(format!("http://{addr}/local/bot/{endpoint}"))
        .header(TOOL_TOKEN_HEADER, token)
        .json(&request);
    let data = send(request).await?;
    print_data(&data, command.json)?;
    if !command.json
        && let Some(next) = output::continuation(endpoint, &input, &data)
    {
        println!("Next page:\n{next}");
    }
    Ok(())
}
