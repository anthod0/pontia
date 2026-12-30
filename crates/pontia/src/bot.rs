mod args;
mod output;

use std::{env, time::Duration};

use crate::command_output::{print_data, send};
use pontia_runtime::SESSION_TOKEN_ENV;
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
        BotTool::Create(input) => ("create", json!(input), false),
        BotTool::Topic(topic) => {
            let (endpoint, input) = topic.request()?;
            (endpoint, input, false)
        }
        BotTool::Peer(peer) => {
            let (endpoint, input) = peer.request()?;
            (endpoint, input, false)
        }
        BotTool::Dreaming(input) => ("dreaming", json!(input), true),
        BotTool::Helper(input) => ("helper", input.into_request()?, true),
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
        BotTool::SessionMessages(input) => ("session-messages", input.query(), false),
        BotTool::SetDescription { description } => {
            ("description", json!({ "description": description }), false)
        }
        BotTool::Thread(args::ThreadCommand::Attach {
            thread,
            message_ids,
        }) => {
            for id in std::iter::once(&thread).chain(&message_ids) {
                pontia_bot::messages::validate_message_id(id)?;
            }
            if message_ids.iter().all(|id| id == &thread) {
                return Err("Attach at least one user message distinct from the target".into());
            }
            (
                "thread/attach",
                json!({"thread":thread,"message_ids":message_ids}),
                false,
            )
        }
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
    let token = env::var(SESSION_TOKEN_ENV).map_err(|_| format!("Missing {SESSION_TOKEN_ENV}"))?;
    let addr: SocketAddr = env::var(pontia_bot::identity::TOOL_ADDR_ENV)
        .map_err(|_| "Missing PONTIA_BOT_API_ADDR")?
        .parse()
        .map_err(|_| "Invalid PONTIA_BOT_API_ADDR")?;
    let request = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|err| err.to_string())?
        .post(format!("http://{addr}/local/bot/{endpoint}"))
        .bearer_auth(token)
        .json(&request);
    let data = send(request).await?;
    print_data(&data, command.json)?;
    if !command.json
        && let Some(next) = output::continuation(endpoint, &input, &data)
    {
        if endpoint == "session-messages" && input.get("item_id").is_some() {
            println!("Next chunk: {next}");
        } else if endpoint == "session-messages"
            || (endpoint == "helper" && input["action"] == "check")
        {
            println!("Next page: {next}");
        } else {
            println!("Next page:\n{next}");
        }
    }
    Ok(())
}
