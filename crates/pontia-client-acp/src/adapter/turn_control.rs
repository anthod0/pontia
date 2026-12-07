use agent_client_protocol::v1::schema::{
    CancelNotification, ContentBlock, PromptRequest, TextContent,
};
use pontia_agent_control::{
    EventIngestService,
    client_contract::{DeliveryError, DeliveryOperation, InputPayload},
    control::InputReceipt,
    runtime::ControlTarget,
};
use pontia_core::{Error, Result};

use super::{AcpAdapter, unavailable};
use crate::peer::{self, Prompt};

pub(super) fn start_turn<'a>(
    adapter: &'a AcpAdapter,
    events: EventIngestService,
    target: &'a ControlTarget,
    payload: &'a InputPayload,
) -> DeliveryOperation<'a, InputReceipt> {
    Box::pin(async move {
        let result: Result<InputReceipt> = async {
            let input = payload.text.as_str();
            let peer = adapter.peer(&target.session_id).await?;
            let reload = {
                let state = peer.state.lock().await;
                state.current
                    && state.active.is_none()
                    && (state.history_error.is_some()
                        || state.steering_history_pending
                        || !state.interjections.is_empty())
            };
            if reload {
                peer.load().await.map_err(|error| match error {
                    Error::Conflict {
                        code:
                            "timeline_history_invalid"
                            | "timeline_source_identity_mismatch"
                            | "timeline_source_retryable",
                        message,
                    } => Error::Unavailable(message),
                    error => error,
                })?;
            }
            let mut state = peer.state.lock().await;
            if let Some(profile) = peer.policy.profile
                && state.verified_model.is_none()
            {
                let native = state.native.clone().ok_or_else(unavailable)?;
                drop(state);
                if let Err(error) = profile.verify(&peer, &native).await {
                    peer.terminate().await?;
                    return Err(error);
                }
                state = peer.state.lock().await;
            }
            if peer.policy.profile.is_some()
                && (state.verified_model.is_none()
                    || state.current_model.is_some()
                        && state.current_model != state.verified_model)
            {
                drop(state);
                peer.terminate().await?;
                return Err(Error::StateConflict(
                    "ACP Session model changed during verification".into(),
                ));
            }
            events.store().validate_target(target).await?;
            let turn = events
                .store()
                .queries()
                .active_turn(&target.session_id)
                .await?
                .ok_or_else(|| {
                    Error::StateConflict(
                        "ACP start target changed before prompt submission".into(),
                    )
                })?
                .turn_id;
            if !state.current || state.closing || state.capabilities.is_none() {
                return Err(unavailable());
            }
            if state.blocked
                || state.promoted.is_some()
                || state.compaction.is_some()
                || state.replay.is_some()
                || state.active.is_some()
            {
                return Err(Error::Conflict {
                    code: "input_busy",
                    message: "ACP prompt is still active".into(),
                });
            }
            let native = state.native.clone().ok_or_else(unavailable)?;
            let prefix = state.prompt_prefix.as_ref().filter(|_| {
                state.system_prompt.is_none()
                    && !state
                        .history
                        .iter()
                        .rev()
                        .take_while(|message| message.role != "context_compaction")
                        .any(|message| message.role == "user")
            });
            let wire_input = match prefix {
                Some(prefix) => format!("{prefix}{input}"),
                None => input.to_owned(),
            };
            let history_index = crate::history::user_bytes(&state.history);
            let prompt_index = state.negotiated.interject.then(|| {
                state
                    .history
                    .iter()
                    .filter_map(|m| m.prompt)
                    .max()
                    .map_or(0, |i| i + 1)
            });
            if let Some(index) = prompt_index {
                state.history.push(crate::history::Message {
                    role: "user",
                    text: input.into(),
                    prompt: Some(index),
                    ..Default::default()
                });
            } else {
                crate::history::append(&mut state.history, "user", input);
            }
            let sent = peer.connection.prepare_request(PromptRequest::new(
                native,
                vec![ContentBlock::Text(TextContent::new(wire_input))],
            ));
            state.active = Some(Prompt {
                request_id: serde_json::to_value(sent.id())?,
                turn,
                started: false,
                sequence: 0,
                raw_results: Default::default(),
                shell_calls: Default::default(),
                thought: None,
                cancelled: false,
                prompt_index,
                history_index,
                history_end: history_index + input.len(),
            });
            peer.remember(&state, None).await?;
            let key = serde_json::to_string(sent.id())?;
            let session = target.session_id.clone();
            let id = serde_json::to_value(sent.id())?;
            let result_peer = peer.clone();
            sent.on_receiving_result(async move |result| {
                if let Err(error) = peer::finish(&result_peer, &id, result).await {
                    tracing::warn!(target: super::LOG_TARGET, %session, %id, %error, "ACP prompt result unavailable");
                }
                Ok(())
            })
            .map_err(peer::submission_error)?;
            if let Err(error) = peer.receipts.wait(key).await {
                peer.invalidate(&mut state, &error);
                return Err(error);
            }
            state.refresh_capabilities();
            drop(state);
            Ok(InputReceipt {
                turn_pending: false,
                native_turn_id: None,
                runtime_id: target.runtime_id.clone(),
            })
        }
        .await;
        result.map_err(DeliveryError::from)
    })
}

pub(super) fn steer<'a>(
    adapter: &'a AcpAdapter,
    events: EventIngestService,
    target: &'a ControlTarget,
    payload: &'a InputPayload,
) -> DeliveryOperation<'a, InputReceipt> {
    Box::pin(async move {
        let result: Result<InputReceipt> = async {
            let peer = adapter.peer(&target.session_id).await?;
            let turn = peer
                .state
                .lock()
                .await
                .active
                .as_ref()
                .map(|prompt| prompt.turn.clone())
                .ok_or_else(|| {
                    Error::StateConflict("ACP active prompt changed before steer".into())
                })?;
            crate::steering::send(&peer, &events, target, &turn, &payload.text).await
        }
        .await;
        result.map_err(delivery_error)
    })
}

pub(super) fn interrupt<'a>(
    adapter: &'a AcpAdapter,
    events: EventIngestService,
    target: &'a ControlTarget,
) -> DeliveryOperation<'a> {
    Box::pin(async move {
        let result: Result<()> = async {
            let peer = adapter.peer(&target.session_id).await?;
            let mut state = peer.state.lock().await;
            events.store().validate_target(target).await?;
            if !state.current || state.closing {
                return Err(unavailable());
            }
            if state.active.is_none() {
                return Err(Error::StateConflict(
                    "ACP active prompt changed before interrupt".into(),
                ));
            }
            let native = state.native.clone().ok_or_else(unavailable)?;
            peer.connection
                .send_notification(CancelNotification::new(native))
                .map_err(peer::submission_error)?;
            state
                .active
                .as_mut()
                .expect("checked active prompt")
                .cancelled = true;
            if let Err(error) = peer.remember(&state, None).await {
                return Err(Error::ControlUnknown(format!(
                    "ACP interrupt state could not be persisted after submission: {error}"
                )));
            }
            let permissions = std::mem::take(&mut state.permissions);
            drop(state);
            let sent = peer.receipts.wait("session/cancel".into()).await;
            let expired = crate::interactions::expire(
                &peer.interactions,
                &target.session_id,
                permissions,
                Some(&peer.receipts),
            )
            .await
            .map_err(|error| {
                Error::ControlUnknown(format!(
                    "ACP interrupt was delivered but interaction cleanup failed: {error}"
                ))
            });
            sent.and(expired)
        }
        .await;
        result.map_err(DeliveryError::from)
    })
}

fn delivery_error(error: Error) -> DeliveryError {
    match error {
        Error::Conflict {
            code: "steer_requires_prompt" | "steer_method_unavailable",
            message,
        } => DeliveryError::Unsupported(message),
        error => DeliveryError::from(error),
    }
}
