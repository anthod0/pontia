use crate::peer::Peer;
use pontia_agent_control::{
    DeliveryError, EventIngestService,
    ipc::rpc::{MAX_FRAME_BYTES, RpcPeer},
};
use pontia_core::{Error, Result};
use pontia_runtime::{ProcessExit, ProcessFingerprint};
use serde_json::{Value, json};
use std::{io::Write, path::Path, process::Stdio, sync::Arc, time::Duration};

const CONTROL_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) struct Connection {
    pub rpc: Arc<RpcPeer>,
    pub host_id: String,
    pub process: ProcessFingerprint,
    pub exit_confirmed: tokio::sync::watch::Sender<Option<bool>>,
}

fn install_bot_files(bot: &Path) -> Result<()> {
    use pontia_agent_control::client_contract::install_launch_file;

    install_launch_file(
        bot,
        ".claude/check-write.mjs",
        include_bytes!("../assets/bot/check-write.mjs"),
    )?;
    install_launch_file(
        bot,
        ".claude/settings.json",
        include_bytes!("../assets/bot/settings.json"),
    )
}

pub(crate) async fn launch(
    peer: &Peer,
    root: &Path,
    script: &Path,
    environment: &std::collections::BTreeMap<String, String>,
    reasoning_effort: Option<&str>,
    events: &EventIngestService,
) -> Result<()> {
    let mode = events.store().queries().session_mode(&peer.session).await?;
    if mode == pontia_core::SessionMode::Bot {
        events.store().require_managed_launch_directory(&peer.cwd)?;
        install_bot_files(&peer.cwd)?;
    }
    let mut bootstrap = json!({
        "session_id": peer.session,
        "runtime_id": peer.runtime,
        "pontia_home": root,
        "launch": {"cwd": peer.cwd, "mode": mode},
    });
    if let Some(binding) = events
        .store()
        .instructions()
        .session_instructions(&peer.session)
        .await?
        && let Some(prompt) = binding.get("system_prompt").and_then(Value::as_str)
    {
        bootstrap["system_prompt"] = json!(prompt);
    }
    if let Some(model) = &peer.model {
        bootstrap["model"] = json!(model);
    }
    if let Some(effort) = reasoning_effort {
        bootstrap["reasoning_effort"] = json!(effort);
    }
    if let Some(resume) = &peer.resume {
        bootstrap["resume"] = json!(resume);
    }
    if let Some(native) = &peer.native_session_id {
        bootstrap["native_session_id"] = json!(native);
    }
    let servers = events.store().session_mcp_servers(&peer.session).await;
    if !servers.is_empty() {
        bootstrap["mcp_servers"] = servers
            .into_iter()
            .map(|server| server.sdk_config())
            .collect();
    }
    let (input, mut writer) = std::io::pipe()?;
    std::fs::create_dir_all(root.join("state"))?;
    let log = pontia_core::private_fs::append_log(&root.join("state/claude-host.log"))?;
    let mut command =
        pontia_runtime::detached_command(Path::new(&crate::setup::node()), "Pontia Claude host")?;
    command
        .arg(script)
        .current_dir(&peer.cwd)
        .envs(environment)
        .env("PONTIA_HOME", root)
        .env("PONTIA_SESSION_ID", &peer.session)
        .env("PONTIA_RUNTIME_INSTANCE_ID", &peer.runtime)
        .env("CLAUDE_CONFIG_DIR", &peer.config_dir)
        .stdin(input)
        .stdout(Stdio::null());
    let mut host = pontia_runtime::DiagnosedChild::spawn(command, log)?;
    let ready = tokio::time::timeout(CONTROL_TIMEOUT, async {
        tokio::task::spawn_blocking(move || writeln!(writer, "{bootstrap}"))
            .await
            .map_err(|_| Error::Unavailable("Claude bootstrap writer failed".into()))??;
        loop {
            if peer.connection().is_ok() {
                return Ok(());
            }
            if let Some(status) = host.try_wait()? {
                return Err(Error::Unavailable(format!(
                    "Claude Code host did not start (HOST_START_FAILED, {status})"
                )));
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        Err(Error::Unavailable(
            "Claude Code host startup timed out".into(),
        ))
    });
    if ready.is_err()
        && let Some(process) = ProcessFingerprint::capture(host.id())
    {
        let _ = pontia_runtime::GenericRuntimeManager.terminate_process(&process);
    }
    host.reap();
    ready
}

impl Connection {
    pub async fn status(rpc: &RpcPeer) -> Result<Value> {
        let response = rpc
            .request("host.status", json!({}), MAX_FRAME_BYTES, false)
            .await?;
        response
            .get("result")
            .cloned()
            .ok_or_else(|| Error::ControlUnknown("Claude host status unavailable".into()))
    }

    pub async fn request(&self, request: Value) -> Result<Value> {
        let response = self
            .rpc
            .request("host.command", request, 1024 * 1024, false)
            .await?;
        let response = &response["result"];
        match response["status"].as_str() {
            Some("accepted") => Ok(response.clone()),
            Some("rejected") if response["reason"] == "input_busy" => Err(Error::Conflict {
                code: "input_busy",
                message: "Claude Code input is still active".into(),
            }),
            Some("rejected") => Err(Error::StateConflict(
                "Claude Code rejected control request".into(),
            )),
            Some("unsupported") => Err(Error::Unsupported(
                "Claude Code operation unsupported".into(),
            )),
            _ => Err(Error::ControlUnknown(
                "Claude Code operation unconfirmed".into(),
            )),
        }
    }

    pub async fn deliver(&self, request: Value) -> std::result::Result<Value, DeliveryError> {
        let response = self
            .rpc
            .request("host.command", request, 1024 * 1024, false)
            .await
            .map_err(DeliveryError::from)?;
        delivery_response(&response["result"])
    }

    pub async fn exit_diagnostics(&self) -> Option<ProcessExit> {
        // The process can disappear before the reaper drains stderr. A host
        // inherited after a daemon restart has no local reaper.
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if let Some(exit) = pontia_runtime::process_exit(&self.process) {
                    return exit;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .ok()
    }

    pub async fn wait_exit(&self) -> Result<()> {
        let mut exit = self.exit_confirmed.subscribe();
        let confirmed = tokio::time::timeout(CONTROL_TIMEOUT, exit.wait_for(Option::is_some))
            .await
            .ok()
            .and_then(|result| result.ok())
            .is_some_and(|value| *value == Some(true));
        if confirmed {
            Ok(())
        } else {
            Err(Error::ControlUnknown(
                "Claude Code host closure unconfirmed".into(),
            ))
        }
    }
    pub fn stop(&self) {
        self.rpc.close();
    }

    pub async fn set_reasoning_effort(&self, reasoning_effort: &str) -> Result<()> {
        self.request(json!({"method":"set_reasoning_effort", "reasoning_effort":reasoning_effort}))
            .await
            .map(|_| ())
    }
}

fn delivery_response(response: &Value) -> std::result::Result<Value, DeliveryError> {
    let reason = || {
        response["reason"]
            .as_str()
            .unwrap_or("operation_unconfirmed")
            .to_owned()
    };
    match response["status"].as_str() {
        Some("accepted") => Ok(response.clone()),
        Some("unsupported") => Err(DeliveryError::Unsupported(reason())),
        Some("rejected") if response["reason"] == "execution_unavailable" => {
            Err(DeliveryError::Offline(reason()))
        }
        Some("rejected") => Err(DeliveryError::StateChanged(reason())),
        _ => Err(DeliveryError::Uncertain(reason())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn deliver(response: Value) -> std::result::Result<Value, DeliveryError> {
        let (client, server) = tokio::net::UnixStream::pair().unwrap();
        let (rpc, _) = RpcPeer::new(client);
        let (server, mut requests) = RpcPeer::new(server);
        let replying = tokio::spawn(async move {
            let request = requests.recv().await.unwrap();
            server.reply(request.id, response).await.unwrap();
        });
        let connection = Connection {
            rpc,
            host_id: "test-host".into(),
            exit_confirmed: Default::default(),
            process: ProcessFingerprint::capture(std::process::id()).unwrap(),
        };
        let result = connection.deliver(json!({"method":"interrupt"})).await;
        replying.await.unwrap();
        result
    }

    #[tokio::test]
    async fn delivery_boundary_preserves_the_four_delivery_outcomes() {
        assert!(deliver(json!({"status":"accepted"})).await.is_ok());
        assert!(matches!(
            deliver(json!({"status":"unsupported","reason":"unsupported_method"})).await,
            Err(DeliveryError::Unsupported(reason)) if reason == "unsupported_method"
        ));
        assert!(matches!(
            deliver(json!({"status":"rejected","reason":"execution_unavailable"})).await,
            Err(DeliveryError::Offline(reason)) if reason == "execution_unavailable"
        ));
        assert!(matches!(
            deliver(json!({"status":"rejected","reason":"no_matching_execution"})).await,
            Err(DeliveryError::StateChanged(reason)) if reason == "no_matching_execution"
        ));
        assert!(matches!(
            deliver(json!({"status":"unknown","reason":"operation_unconfirmed"})).await,
            Err(DeliveryError::Uncertain(reason)) if reason == "operation_unconfirmed"
        ));
    }
}
