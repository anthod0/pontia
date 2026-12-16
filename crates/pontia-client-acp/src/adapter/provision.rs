use std::{path::Path, sync::atomic::Ordering};

use pontia_agent_control::{
    EventIngestService, PontiaEventType,
    client_contract::{ClientConfiguration, ClientOperation, SessionCreationOption},
};
use pontia_core::{Error, domain::SessionState};
use pontia_runtime::RuntimeStartRequest;
use serde_json::json;

use super::{AcpAdapter, unavailable};
use crate::{capabilities::AgentBounds, identity, peer};

pub(super) fn creation_options(
    adapter: &AcpAdapter,
) -> ClientOperation<'_, Option<Vec<SessionCreationOption>>> {
    Box::pin(async move {
        let mut options = Vec::new();
        let mut versions: std::collections::BTreeMap<_, _> =
            if let Some(store) = adapter.store.get() {
                store
                    .queries()
                    .enabled_client_versions("acp")
                    .await?
                    .into_iter()
                    .collect()
            } else {
                Default::default()
            };
        for id in adapter.config.agents.ids() {
            let Some(version) = versions.remove(id) else {
                continue;
            };
            let agent = adapter.config.agents.get(id).unwrap();
            options.push(SessionCreationOption {
                supports_yolo: adapter
                    .config
                    .supports_mode(id, pontia_core::SessionMode::Yolo),
                model_catalog_key: Some(id.into()),
                id: serde_json::to_string(&["acp", id])?,
                name: agent.name.clone(),
                client_type: "acp".into(),
                metadata: json!({"acp_agent_id": id}),
                client_key: id.into(),
                version,
            });
        }
        Ok(Some(options))
    })
}

pub(super) fn provision<'a>(
    adapter: &'a AcpAdapter,
    events: EventIngestService,
    root: &'a Path,
    request: RuntimeStartRequest,
) -> ClientOperation<'a, Option<pontia_runtime::RuntimeStartResult>> {
    Box::pin(async move {
        if adapter.stopped.load(Ordering::Acquire) {
            return Err(unavailable());
        }
        let root = std::path::absolute(root)?;
        let _ = adapter.root.set(root.clone());
        let store = events.store();
        let queries = store.queries();
        let metadata = queries
            .session_metadata(&request.session_id)
            .await?
            .ok_or_else(pontia_core::Error::missing_record)?;
        let bindings = store.bindings();
        let binding = bindings.binding_for_session(&request.session_id).await?;
        let bound_identity = binding
            .as_ref()
            .map(|binding| identity::decode(&binding.client_session_key))
            .transpose()?;
        let selected = bound_identity
            .as_ref()
            .map(|identity| identity[0].as_str())
            .or_else(|| metadata["acp_agent_id"].as_str())
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                Error::Domain("metadata.acp_agent_id must be a nonempty string".into())
            })?;
        let definition = adapter.config.definition(selected)?;
        let peers = adapter.peers.lock().await;
        if adapter.stopped.load(Ordering::Acquire) {
            return Err(unavailable());
        }
        if peers.contains_key(&request.session_id) {
            return Err(Error::StateConflict(
                "ACP Session already has a peer".into(),
            ));
        }
        let runtimes = queries.session_runtimes(&request.session_id).await?;
        let runtime = match runtimes.as_slice() {
            [] if binding.is_some() => {
                return Err(Error::StateConflict(
                    "ACP recovery requires its existing runtime".into(),
                ));
            }
            [] => request
                .runtime_id
                .clone()
                .ok_or_else(|| Error::Domain("ACP runtime identity is required".into()))?,
            [runtime] => runtime.runtime_id.clone(),
            _ => {
                return Err(Error::StateConflict(
                    "ACP Session has multiple runtimes".into(),
                ));
            }
        };
        let cwd = binding
            .as_ref()
            .map(|binding| binding.launch_cwd.clone())
            .or(request.workspace)
            .map(std::path::PathBuf::from)
            .map(Ok)
            .unwrap_or_else(std::env::current_dir)?;
        let mut launch = definition.launch.clone();
        let workspace = definition.workspace();
        if request.mode == pontia_core::SessionMode::Bot
            && let Some(install) = workspace.install_bot
        {
            install(&store, &cwd)?;
        }
        if request.mode == pontia_core::SessionMode::Memory {
            let files = workspace.files;
            if !files.is_empty() {
                store.require_managed_launch_directory(&cwd)?;
                for file in files {
                    file.install(&cwd)?;
                }
            }
        }
        if let Some(configure) = workspace.configure {
            configure(&store, &root, &cwd, request.mode, &mut launch)?;
        }
        peer::runtime_event(
            &events,
            &request.session_id,
            &runtime,
            PontiaEventType::RuntimeStarting,
            json!({"start_command":peer::start_command(&launch)}),
        )
        .await?;
        let mut config = match peer::resolve_command(&launch, &cwd) {
            Ok(config) => config,
            Err(error) => {
                peer::runtime_event(
                    &events,
                    &request.session_id,
                    &runtime,
                    PontiaEventType::RuntimeExited,
                    json!({"reason":"executable_unavailable","failure":{"message":error.to_string()}}),
                )
                .await?;
                return Err(error);
            }
        };
        config.env.extend(request.environment);
        if request.mode == pontia_core::SessionMode::Memory
            && let Some(crate::InternalExecution::AgentProfile(profile)) =
                definition.internal_execution
        {
            profile.configure_launch(&mut config);
        }
        drop(peers);
        if request.mode == pontia_core::SessionMode::Bot
            && let Some(configure) = definition.vendor.configure_bot
            && let Err(error) = configure(&store, &cwd, &mut config).await
        {
            peer::runtime_event(
                &events,
                &request.session_id,
                &runtime,
                PontiaEventType::RuntimeExited,
                json!({"reason":"bot_guard_unavailable","failure":{"message":error.to_string()}}),
            )
            .await?;
            return Err(error);
        }
        if selected == "grok"
            && binding.is_none()
            && let Some(model) = request.model.as_deref()
            && let Err(error) = crate::vendors::grok::preflight(&config, &cwd, model).await
        {
            peer::runtime_event(
                &events,
                &request.session_id,
                &runtime,
                PontiaEventType::RuntimeExited,
                json!({"reason":"startup_failed","failure":{"message":error.to_string()}}),
            )
            .await?;
            return Err(error);
        }
        let model_windows = if let Some(windows) = definition.vendor.model_windows {
            windows(&config, &cwd)
                .await
                .unwrap_or_else(|error| {
                    tracing::warn!(target: super::LOG_TARGET, %error, "ACP context window sizes unavailable");
                    Default::default()
                })
        } else {
            Default::default()
        };
        let peer = match adapter
            .launch(&root, &request.session_id, &runtime, &cwd, config)
            .await
        {
            Ok(peer) => peer,
            Err(error) => {
                peer::runtime_event(
                    &events,
                    &request.session_id,
                    &runtime,
                    PontiaEventType::RuntimeExited,
                    json!({"reason":"spawn_failed","failure":{"message":error.to_string()}}),
                )
                .await?;
                return Err(error);
            }
        };
        let setup = async {
            {
                let mut state = peer.state.lock().await;
                state.agent = AgentBounds::of(selected, definition);
                state.model_windows = model_windows;
            }
            let (native, metadata) = peer.initialize(
                &cwd,
                bound_identity.as_ref().map(|identity| identity[1].as_str()),
                binding.as_ref().map(|binding| &binding.metadata),
                definition.new_session_instructions_meta_key.as_deref(),
                request.model.as_deref(),
            ).await?;
            crate::models::select(&peer, request.model.as_deref(), request.reasoning_effort.as_deref(), binding.is_some()).await?;
            let key = identity::encode(selected, &native.to_string())?;
            let mut state = peer.state.lock().await;
            if !state.current || adapter.stopped.load(Ordering::Acquire) {
                return Err(unavailable());
            }
            let session_state = queries.session_state(&request.session_id).await?.ok_or_else(pontia_core::Error::missing_record)?;
            if session_state == SessionState::Exited { return Err(Error::StateConflict("ACP Session exited during recovery".into())); }
            state.native = Some(native);
            state.blocked = binding.is_some() && queries.session_has_active_turn(&request.session_id).await?;
            state.ready = true;
            let params = json!({"context":crate::connection::context(&state),
                "setup":crate::relay::Observation::Setup {binding:key, metadata, model:state.current_model.clone(),reasoning_effort:crate::models::effort(&state.config_options),cwd:cwd.display().to_string()}});
            drop(state);
            Ok(params)
        }
        .await;
        let params = match setup {
            Ok(params) => params,
            Err(error) => {
                if let Err(termination_error) = peer.terminate_failed(&error).await {
                    tracing::warn!(target: super::LOG_TARGET, session=%request.session_id, %termination_error, "ACP failed startup cleanup failed");
                }
                return Err(error);
            }
        };
        if let Err(error) = peer.relay.call("relay.setup", params).await {
            // A lost receipt can leave the immutable setup in the original relay's FIFO.
            // Inspect that relay after reattachment without reissuing native setup commands.
            loop {
                if adapter.stopped.load(Ordering::Acquire)
                    || peer.relay.process.observe() == pontia_runtime::ProcessObservation::Exited
                {
                    return Err(error);
                }
                let current = adapter.peers.lock().await.get(&request.session_id).cloned();
                if let Some(current) = current {
                    if current.relay.process != peer.relay.process {
                        return Err(error);
                    }
                    if let Ok(status) = current.relay.call("relay.status", json!({})).await {
                        match status["setup_status"].as_str() {
                            Some("confirmed") => {
                                current.state.lock().await.refresh_capabilities();
                                break;
                            }
                            Some("pending") => {}
                            _ => return Err(error),
                        }
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
        peer.state.lock().await.refresh_capabilities();
        Ok(None)
    })
}
