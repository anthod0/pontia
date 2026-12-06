use pontia_agent_control::{
    ClientControlStore,
    client_contract::{
        AgentClientCapabilities, ClientOperation, ClientSessionDetails, SessionCapabilityState,
    },
};
use pontia_core::domain::{EventType, SessionState};
use serde_json::json;

use super::AcpAdapter;
use crate::{
    capabilities::{self, AgentBounds},
    identity,
};

pub(super) fn capability_state<'a>(
    adapter: &'a AcpAdapter,
    session: &'a str,
    implementation: &'a AgentClientCapabilities,
) -> ClientOperation<'a, SessionCapabilityState> {
    Box::pin(async move {
        // ACP has no capability flag for usage reports. The persisted observation
        // remains evidence of support even when the peer is disconnected.
        let metadata = match adapter.store.get() {
            Some(store) => store.queries().session_metadata(session).await?,
            None => None,
        }
        .unwrap_or_default();
        let agent_id = metadata["acp_agent_id"].as_str();
        let usage = metadata["context_usage"]["confidence"].as_str();
        let peer = adapter.peer(session).await.ok();
        let state = match &peer {
            Some(peer) => Some(peer.state.lock().await),
            None => None,
        };
        let mut caps = capabilities::effective(
            state.as_ref().and_then(|state| state.capabilities.as_ref()),
            usage,
            implementation,
        );
        let bounds = if let Some(state) = state.as_ref() {
            let mut supported = state.agent.capabilities.clone();
            if let Some(live) = &state.capabilities {
                supported.reasoning_effort_control = live.reasoning_effort_control;
                supported.steer = live.steer;
                supported.manual_compaction &= state.negotiated.compact_command;
            }
            Some(supported)
        } else if let Some(id) = agent_id
            && let Ok(definition) = adapter.config.definition(id)
        {
            Some(AgentBounds::of(id, definition).capabilities)
        } else {
            None
        };
        if let Some(supported) = &bounds {
            caps.timeline = supported.timeline;
            caps.compaction_history = supported.compaction_history;
        }
        let ready = state.as_ref().is_some_and(|state| state.available());
        caps.manual_compaction &= ready;
        caps.reasoning_effort_control &= ready;
        Ok(SessionCapabilityState {
            supported: bounds.unwrap_or_else(|| implementation.clone()),
            available: caps,
        })
    })
}

pub(super) fn details<'a>(
    adapter: &'a AcpAdapter,
    store: ClientControlStore,
    session: &'a str,
) -> ClientOperation<'a, ClientSessionDetails> {
    Box::pin(async move {
        let queries = store.queries();
        let binding = store.bindings().binding_for_session(session).await?;
        let (agent_id, agent_info, system_prompt_injected) = match binding {
            Some(binding) => (
                Some(identity::decode(&binding.client_session_key)?[0].clone()),
                binding.metadata["agent_info"].clone(),
                Some(binding.metadata["system_prompt_injected"] == true),
            ),
            None => (
                queries
                    .session_metadata(session)
                    .await?
                    .ok_or_else(pontia_core::Error::missing_record)?["acp_agent_id"]
                    .as_str()
                    .map(str::to_owned),
                serde_json::Value::Null,
                None,
            ),
        };
        let name = agent_id.as_ref().map(|id| {
            adapter
                .config
                .agents
                .get(id)
                .map_or(id.as_str(), |agent| &agent.name)
        });
        let session_state = queries
            .session_state(session)
            .await?
            .ok_or_else(pontia_core::Error::missing_record)?;
        let runtime_state = queries
            .session_runtimes(session)
            .await?
            .into_iter()
            .find(|r| r.role == "acp")
            .map(|r| r.state);
        let peer = adapter.peers.lock().await.get(session).cloned();
        let (connection, in_memory_error) = match peer {
            Some(peer) => {
                let state = peer.state.lock().await;
                (
                    if state.current && state.ready {
                        "connected"
                    } else {
                        "reconnecting"
                    },
                    state.connection_error.clone(),
                )
            }
            None if session_state == SessionState::Exited => ("exited", None),
            None if session_state == SessionState::Error => ("failed", None),
            None => ("reconnecting", None),
        };
        let persisted_error = queries
            .latest_failure_after_event(
                session,
                EventType::RuntimeReady,
                &[EventType::RuntimeExited, EventType::SessionError],
            )
            .await?;
        let error = in_memory_error.or(persisted_error);
        let connection = if error.is_some() && connection != "connected" {
            if session_state == SessionState::Error
                || session_state == SessionState::Exited
                || runtime_state.as_deref() == Some("exited")
            {
                "failed"
            } else {
                "reconnecting"
            }
        } else {
            connection
        };
        Ok(ClientSessionDetails {
            data: json!({"agent_id":agent_id,"name":name,"agent_info":agent_info,"system_prompt_injected":system_prompt_injected,"connection":connection,"connection_error":error}),
        })
    })
}
