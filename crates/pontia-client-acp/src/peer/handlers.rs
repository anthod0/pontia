use super::{LOG_TARGET, Peer, SessionState, protocol_error};
use crate::history::HistoryIssue;
use agent_client_protocol::{
    UntypedMessage,
    v1::schema::{PromptResponse, SessionNotification, SessionUpdate},
};
use pontia_agent_control::EventIngestService;
use pontia_core::Result;
use serde_json::Value;
use std::sync::{Arc, OnceLock, Weak};
use tokio::sync::Mutex;

pub(super) async fn notification(
    message: UntypedMessage,
    recovered_peer: &OnceLock<Weak<Peer>>,
    update_events: &EventIngestService,
    update_session: &str,
    update_runtime: &str,
    update_state: &Mutex<SessionState>,
) -> std::result::Result<(), agent_client_protocol::Error> {
    if message.method() == "pontia/recovered-result" {
        if let Some(peer) = recovered_peer.get().and_then(Weak::upgrade) {
            let result = if let Some(error) = message.params().get("error") {
                Err(serde_json::from_value(error.clone())?)
            } else {
                Ok(serde_json::from_value(message.params()["result"].clone())?)
            };
            if let Err(error) = finish(&peer, &message.params()["id"], result).await {
                tracing::warn!(target: LOG_TARGET, session=%update_session, %error, "Restored ACP prompt result rejected");
            }
        }
        return Ok(());
    }
    if message.method() == "_x.ai/session/update" {
        crate::compaction::replay(&mut *update_state.lock().await, message.params());
        return Ok(());
    }
    if message.method() != "session/update" {
        if let Some(peer) = recovered_peer.get().and_then(Weak::upgrade)
            && let Err(error) = peer
                .interjection_echo(message.method(), message.params())
                .await
        {
            tracing::warn!(target: LOG_TARGET, %error, "ACP interjection echo rejected");
        }
        return Ok(());
    }
    let notification: SessionNotification = match serde_json::from_value(message.params().clone()) {
        Ok(notification) => notification,
        Err(error) => {
            tracing::debug!(target: LOG_TARGET, session=%update_session, %error, "Ignoring unsupported ACP update");
            return Ok(());
        }
    };
    if let Err(error) = update(
        update_events,
        update_session,
        update_runtime,
        update_state,
        notification,
        &message.params()["update"],
    )
    .await
    {
        tracing::warn!(target: LOG_TARGET, session=%update_session, %error, "ACP update rejected");
    }
    Ok(())
}

async fn update(
    events: &EventIngestService,
    session: &str,
    runtime: &str,
    shared: &Mutex<SessionState>,
    notification: SessionNotification,
    update: &Value,
) -> Result<()> {
    let mut state = shared.lock().await;
    if !state.current {
        return Ok(());
    }
    if state.native.as_ref() != Some(&notification.session_id) {
        if state.replay.is_some() {
            state.history_error = Some(HistoryIssue::IdentityMismatch);
        }
        return Ok(());
    }
    if let SessionUpdate::AvailableCommandsUpdate(ref commands) = notification.update
        && state.agent.compaction == Some(crate::CompactionProtocol::Grok)
    {
        state.negotiated.compact_command = commands
            .available_commands
            .iter()
            .any(|cmd| cmd.name == "compact");
        state.refresh_capabilities();
        return Ok(());
    }
    if let SessionUpdate::ConfigOptionUpdate(config) = notification.update {
        if state.closing {
            return Ok(());
        }
        crate::models::replace(&mut state, config.config_options);
        return Ok(());
    }
    // Retain field presence: schema serialization omits empty collections and
    // JSON null, which are meaningful replacement/return values for live tools.
    let protocol = state.agent.interjection;
    let SessionState { replay, agent, .. } = &mut *state;
    if let Some(replay) = replay {
        if replay.update(agent, update).is_err() {
            state.history_error = Some(HistoryIssue::Invalid(
                "ACP history replay contains unsupported or unassociated message content",
            ));
        }
        return Ok(());
    }
    if agent.compaction == Some(crate::CompactionProtocol::Kiro)
        && let Some(info) = crate::kiro::info(update)
        && info["kind"] == "summarization_completed"
        && info["replay"] != true
    {
        state
            .history
            .push(crate::history::Message::kiro_checkpoint());
    }
    if state.active.is_none() {
        return Ok(());
    }
    if update["sessionUpdate"] != "user_message_chunk"
        && state.history_error.is_none()
        && !state.steering_history_pending
    {
        let _ = crate::history::collect(&mut state.history, update, protocol);
    }
    let prompt = state.active.as_mut().expect("checked active prompt");
    // Only known prompt activity is evidence of started; extension notifications,
    // config changes, usage and unrelated session metadata are not lifecycle facts.
    match update["sessionUpdate"].as_str() {
        Some(
            "agent_message_chunk"
            | "agent_thought_chunk"
            | "tool_call"
            | "tool_call_update"
            | "plan",
        ) => {}
        _ => return Ok(()),
    }
    if let Some(output) = events.live_output() {
        crate::live_output::publish(&output, session, runtime, prompt, update).await?;
    }
    Ok(())
}

pub(crate) async fn finish(
    peer: &Arc<Peer>,
    id: &Value,
    result: std::result::Result<PromptResponse, agent_client_protocol::Error>,
) -> Result<()> {
    let mut state = peer.state.lock().await;
    if !state.current || state.active.as_ref().map(|prompt| &prompt.request_id) != Some(id) {
        return Ok(());
    }
    if let Err(error) = result {
        if agent_client_protocol::is_incoming_transport_closed(&error) {
            let error = protocol_error(error);
            peer.disconnect(&mut state, &error);
            return Err(error);
        }
        if agent_client_protocol::is_connection_terminated(&error)
            || error.data.as_ref().and_then(|data| data["phase"].as_str())
                == Some("deserialization")
        {
            let error = protocol_error(error);
            peer.invalidate(&mut state, &error);
            return Err(error);
        }
        let prompt = state.active.as_ref().expect("checked active prompt");
        let turn = prompt.turn.clone();
        let started = prompt.started;
        let head = prompt.history_index;
        let tail = prompt.history_end;
        let message = format!("ACP prompt failed: {error}");
        drop(state);
        peer.fail_turn(turn, message, started, head, tail).await?;
    }
    Ok(())
}
