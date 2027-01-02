use super::{
    Device, RegistrationStatus, RemoteCommand, RemoteCommandKind, ServiceRestart, dashboard_url,
    registration_status, run,
};
use crate::login;
use pontia::lifecycle::RemoteServiceState;
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Duration,
};

pub(crate) async fn execute(
    command: RemoteCommand,
    vars: &HashMap<String, String>,
    apply: impl FnOnce() -> Result<RemoteServiceState, String>,
) -> Result<bool, String> {
    let json = command.json;
    let (operation, options) = match &command.command {
        RemoteCommandKind::Enable(args) => ("enable", &args.write),
        RemoteCommandKind::Edit(args) => ("edit", &args.write),
        RemoteCommandKind::RotateKey(args) => ("rotate-key", args),
        RemoteCommandKind::Disable(args) => ("disable", args),
        RemoteCommandKind::Edges | RemoteCommandKind::Status => {
            return match run(command, vars).await {
                Ok(_) => Ok(true),
                Err(error) if json => {
                    println!("{}", json!({"error":error}));
                    Ok(false)
                }
                Err(error) => Err(error),
            };
        }
    };
    let skip = options.no_restart;
    let result = match run(command, vars).await {
        Ok(result) => result,
        Err(error) if json => {
            println!(
                "{}",
                json!({
                    "operation":operation, "result":"failed", "saved":false,
                    "restart":"not_attempted", "error":error
                })
            );
            return Ok(false);
        }
        Err(error) => return Err(error),
    };
    let changed = !result.changes.is_empty();
    let (restart, pending, message) = match result.restart {
        ServiceRestart::NotRequired => ("not_required", false, ""),
        ServiceRestart::Required if skip => (
            "skipped",
            true,
            "Changes saved. Restart pontiad to apply them.",
        ),
        ServiceRestart::Required => match apply() {
            Ok(RemoteServiceState::Restarted) => (
                "restarted",
                false,
                "Service restarted. Remote connectivity has not been verified.",
            ),
            Ok(RemoteServiceState::Stopped) => (
                "stopped",
                true,
                "Service is stopped. Run `pontia up` to apply saved changes.",
            ),
            Ok(RemoteServiceState::Unmanaged) => (
                "unmanaged",
                true,
                "Restart the unmanaged pontiad manually to apply saved changes.",
            ),
            Err(error) => {
                let message = format!(
                    "Changes were saved, but the service could not apply them: {error}. Fix the service and restart pontiad."
                );
                if !json {
                    return Err(message);
                }
                println!(
                    "{}",
                    json!({
                        "operation":operation, "result":"apply_failed",
                        "changes":result.changes, "device":result.device.as_ref().map(device_fields),
                        "saved":true, "restart":"failed", "pending_apply":true, "error":message
                    })
                );
                return Ok(false);
            }
        },
    };
    if json {
        println!(
            "{}",
            json!({
                "operation":operation, "result":if changed {"changed"} else {"unchanged"},
                "changes":result.changes, "saved":changed, "restart":restart, "pending_apply":pending,
                "message":message, "device":result.device.as_ref().map(device_fields)
            })
        );
    } else if !message.is_empty() {
        println!("{message}");
    }
    Ok(true)
}

fn device_fields(device: &Device) -> Value {
    json!({
        "device_id":device.id, "name":device.name, "handle":device.handle,
        "url":dashboard_url(&device.handle), "edge_mode":device.edge_mode,
        "edge_id":device.edge_id, "edge_name":device.edge_name, "key_version":device.e2e_key_version
    })
}

#[derive(Deserialize)]
struct Tunnel {
    home: PathBuf,
    connected: bool,
    protocol: String,
}

async fn live_tunnel(vars: &HashMap<String, String>, home: &Path) -> Option<Tunnel> {
    let config = pontia_config::AppConfig::from_vars(vars).ok()?;
    let addr = pontia::lifecycle::local_health_addr(config.bind_addr);
    if !addr.ip().is_loopback() {
        return None;
    }
    let tunnel: Tunnel = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(1))
        .build()
        .ok()?
        .get(format!("http://{addr}/local/remote/status"))
        .bearer_auth(config.external_api_token?)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    (tunnel.home == home).then_some(tunnel)
}

pub(crate) async fn status_fields(vars: &HashMap<String, String>) -> Result<Value, String> {
    let home = login::pontia_home(vars)?;
    let registration = registration_status(vars).await?;
    let tunnel = live_tunnel(vars, &home).await;
    let (state, protocol) = match tunnel {
        Some(Tunnel {
            connected: true,
            protocol,
            ..
        }) => (
            "connected",
            match protocol.as_str() {
                "mux-v1" => "mux-v1",
                "h2-v1" => "h2-v1",
                _ => "unknown",
            },
        ),
        Some(_) => ("disconnected", "unknown"),
        None => ("unknown", "unknown"),
    };
    let mut fields = match registration {
        RegistrationStatus::Disabled => json!({"status":"disabled"}),
        RegistrationStatus::Missing { device_id } => {
            json!({"status":"missing","device_id":device_id})
        }
        RegistrationStatus::Registered { device, identity } => {
            let mut fields = device_fields(&device);
            fields["status"] = json!("registered");
            fields["identity_matches"] = json!(identity.ok());
            fields
        }
    };
    fields["home"] = json!(home);
    fields["tunnel_state"] = json!(state);
    fields["tunnel_protocol"] = json!(protocol);
    Ok(fields)
}

pub(super) async fn status(vars: &HashMap<String, String>, json: bool) -> Result<(), String> {
    let fields = status_fields(vars).await?;
    if json {
        println!("{fields}");
    } else {
        for (key, label) in [
            ("status", "Registration"),
            ("home", "Home"),
            ("device_id", "Device ID"),
            ("name", "Name"),
            ("handle", "Handle"),
            ("url", "Dashboard"),
            ("edge_mode", "Edge mode"),
            ("edge_id", "Edge ID"),
            ("edge_name", "Edge name"),
            ("identity_matches", "Identity matches"),
            ("key_version", "Key version"),
            ("tunnel_state", "Tunnel"),
            ("tunnel_protocol", "Tunnel protocol"),
        ] {
            if let Some(value) = fields.get(key) {
                match value {
                    Value::String(text) => println!("{label}: {text}"),
                    Value::Null => println!("{label}: unknown"),
                    _ => println!("{label}: {value}"),
                }
            }
        }
    }
    Ok(())
}
