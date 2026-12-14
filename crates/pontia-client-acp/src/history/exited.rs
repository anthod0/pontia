use std::{path::Path, sync::Mutex};

use agent_client_protocol::{
    Agent, UntypedMessage,
    schema::ProtocolVersion,
    v1::{ConnectionTo, schema::*},
};
use pontia_agent_control::client_contract::raw_transcripts::AgentBindingResolveRequest;
use pontia_core::{Error, Result, domain::SessionState};

use super::{Replay, unavailable};
use crate::{
    adapter::AcpAdapter,
    capabilities::{AgentBounds, Negotiated},
    instructions,
    restrictions::SessionPolicy,
};

pub(super) async fn load(
    adapter: &AcpAdapter,
    source: &AgentBindingResolveRequest,
) -> Result<Replay> {
    let store = adapter.store.get().ok_or_else(unavailable)?;
    let queries = store.queries();
    let state = queries
        .session_state(&source.session_id)
        .await?
        .ok_or_else(Error::missing_record)?;
    if state != SessionState::Exited {
        return Err(if state == SessionState::Error {
            Error::Conflict {
                code: "timeline_history_load_failed",
                message: "ACP session recovery failed".into(),
            }
        } else {
            super::pending("Waiting for ACP session connection")
        });
    }
    let binding = store
        .bindings()
        .binding_for_session(&source.session_id)
        .await?
        .filter(|binding| {
            binding.id == source.id && binding.client_session_key == source.client_session_key
        })
        .ok_or_else(super::identity_error)?;
    let [agent, native] = crate::identity::decode(&binding.client_session_key)?;
    let definition = adapter.config.definition(&agent)?;
    let cwd = Path::new(&binding.launch_cwd);
    if !cwd.is_dir() {
        return Err(Error::Conflict {
            code: "timeline_working_directory_unavailable",
            message: format!("ACP launch directory is unavailable: {}", cwd.display()),
        });
    }
    let mode = queries.session_mode(&source.session_id).await?;
    let workspace = definition.workspace();
    if mode == pontia_core::SessionMode::Bot
        && let Some(install) = workspace.install_bot
    {
        install(store, cwd)?;
    }
    let policy = SessionPolicy::resolve(definition, mode)?;
    let mut meta = policy.meta;
    let mut launch = crate::peer::resolve_command(&definition.launch, cwd)?;
    if let Some(configure) = workspace.configure {
        configure(
            store,
            adapter.root.get().ok_or_else(unavailable)?,
            cwd,
            mode,
            &mut launch,
        )?;
    }
    launch
        .env
        .extend(queries.runtime_environment(&source.session_id).await?);
    if mode == pontia_core::SessionMode::Bot
        && let Some(configure) = definition.vendor.configure_bot
    {
        configure(store, cwd, &mut launch).await?;
    } else if let Some(profile) = policy.profile {
        profile.configure_launch(&mut launch);
    }
    let mut load = LoadSessionRequest::new(SessionId::new(native), cwd.to_owned());
    let mut prefix = None;
    instructions::restore_load_meta(&mut meta, &binding.metadata, store, &source.session_id)
        .await?;
    if binding.metadata["system_prompt_injected"] == true
        && binding.metadata["new_session_instructions_meta_key"].is_null()
    {
        let text = instructions::bound_prompt(store, &source.session_id).await?;
        if binding.metadata["first_prompt_instructions"] == true {
            prefix = Some(crate::instructions::prompt_prefix(&text));
        } else {
            load.system_prompt = Some(SystemPrompt::new(vec![ContentBlock::Text(
                TextContent::new(text),
            )]));
        }
    }
    load.meta = (!meta.is_empty()).then_some(meta);
    let bounds = AgentBounds::of(&agent, definition);
    let mut replay = read(
        &launch,
        cwd,
        &bounds,
        load,
        store
            .session_mcp_servers_for_agent(&source.session_id, Some(&agent))
            .await,
    )
    .await
    .map_err(|error| match error {
        Error::Conflict { .. } => error,
        error => Error::Conflict {
            code: "timeline_history_load_failed",
            message: format!("ACP session/load failed: {error}"),
        },
    })?;
    replay.finish(prefix.as_deref());
    Ok(replay)
}

async fn read(
    launch: &crate::AcpLaunch,
    cwd: &Path,
    bounds: &AgentBounds,
    mut load: LoadSessionRequest,
    servers: Vec<pontia_agent_control::mcp::ResolvedMcpServer>,
) -> Result<Replay> {
    let collecting: Mutex<Option<Result<Replay>>> = Mutex::new(None);
    let native = load.session_id.clone();
    let completed = Mutex::new(None);
    let operation = crate::stdio::run(launch, cwd, "ACP history load timed out", |streams| async {
        agent_client_protocol::Client
            .v1()
            .on_receive_notification(
                async |message: UntypedMessage, _cx| {
                    let mut slot = collecting.lock().unwrap();
                    let Some(result) = slot.as_mut() else {
                        return Ok(());
                    };
                    if let Ok(history) = result {
                        let params = message.params();
                        match message.method() {
                            method
                                if (method == "session/update"
                                    || bounds.checkpoint().is_some_and(|c| method == c.method))
                                    && params["sessionId"].as_str() != Some(native.0.as_ref()) =>
                            {
                                *result = Err(super::identity_error())
                            }
                            "session/update" => {
                                if let Err(error) = history.update(bounds, &params["update"]) {
                                    *result = Err(error);
                                }
                            }
                            method => {
                                if let Some(c) = bounds.checkpoint()
                                    && c.method == method
                                {
                                    history.checkpoint(c, params)
                                }
                            }
                        }
                    }
                    Ok(())
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .connect_with(streams, async |cx: ConnectionTo<Agent>| {
                let init = cx
                    .send_request(bounds.initialize_request())
                    .block_task()
                    .await?;
                if init.protocol_version != ProtocolVersion::V1 {
                    return Ok(Err(unavailable()));
                }
                let negotiated = match Negotiated::from_initialize(&init, bounds) {
                    Ok(value) => value,
                    Err(error) => return Ok(Err(error)),
                };
                load.mcp_servers = negotiated.mcp_servers(servers);
                let has_mcp = !load.mcp_servers.is_empty();
                *collecting.lock().unwrap() = Some(Ok(Replay::default()));
                cx.send_request(load).block_task().await.map_err(|error| {
                    if has_mcp {
                        agent_client_protocol::Error::internal_error()
                    } else {
                        error
                    }
                })?;
                *completed.lock().unwrap() = collecting.lock().unwrap().take();
                let close = cx
                    .send_request(CloseSessionRequest::new(native.clone()))
                    .block_task();
                let _ = tokio::time::timeout(std::time::Duration::from_secs(1), close).await;
                Ok(Ok(()))
            })
            .await
    })
    .await;
    completed
        .into_inner()
        .unwrap()
        .unwrap_or_else(|| operation.and_then(|()| Err(unavailable())))
}
