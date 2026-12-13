use std::sync::Arc;

use agent_client_protocol::UntypedMessage;
use pontia_agent_control::{EventIngestService, control::InputReceipt, runtime::ControlTarget};
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::oneshot;

use crate::peer::{Peer, protocol_error};

#[derive(Serialize, Deserialize)]
pub(crate) struct Interjection {
    pub request_id: Value,
    pub turn: String,
    pub prompt: usize,
    pub digest: String,
    pub shown: bool,
}

pub(crate) fn text_digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

pub(crate) fn prompt_required() -> Error {
    Error::Conflict {
        code: "steer_requires_prompt",
        message: "Input must wait for the current prompt to finish".into(),
    }
}

pub(crate) fn method_unavailable() -> Error {
    Error::Conflict {
        code: "steer_method_unavailable",
        message: "The client does not implement the negotiated steering method".into(),
    }
}

pub(crate) fn response_error(error: agent_client_protocol::Error) -> Error {
    if error.code == agent_client_protocol::ErrorCode::METHOD_NOT_FOUND {
        method_unavailable()
    } else {
        protocol_error(error)
    }
}

pub(crate) async fn send(
    peer: &Arc<Peer>,
    events: &EventIngestService,
    target: &ControlTarget,
    turn: &str,
    input: &str,
) -> Result<InputReceipt> {
    let mut state = peer.state.lock().await;
    events.store().validate_target(target).await?;
    if !state.current || state.closing || !state.ready {
        return Err(Error::Unavailable("ACP connection unavailable".into()));
    }
    if !state.capabilities.as_ref().is_some_and(|caps| caps.steer)
        || state.active.as_ref().map(|prompt| prompt.turn.as_str()) != Some(turn)
    {
        return Err(prompt_required());
    }
    if state.negotiated.vendor_steer
        && let Some(steering) = state.agent.vendor.steering
    {
        return (steering.send)(peer, state, target, turn, input).await;
    }
    if let Some(send) = state.agent.vendor.prompt_steering {
        return send(peer, state, target, turn, input).await;
    }
    if state.negotiated.interject
        && let Some(protocol) = state.agent.interjection
    {
        return protocol.send(peer, state, target, turn, input).await;
    }
    let request = peer.connection.prepare_request(
        UntypedMessage::new(
            "_session/steering",
            json!({
                "sessionId": state.native,
                "prompt": [{"type": "text", "text": input}],
                "_meta": {"steering": {"idleBehavior": "promptRequired"}}
            }),
        )
        .map_err(crate::peer::submission_error)?,
    );
    let key = serde_json::to_string(request.id())?;
    let result_peer = peer.clone();
    let output = events.live_output();
    let session = target.session_id.clone();
    let runtime = peer.runtime.clone();
    let input = input.to_owned();
    let turn = turn.to_owned();
    let (send, receive) = oneshot::channel();
    request
        .on_receiving_result(async move |result| {
            let mut state = result_peer.state.lock().await;
            let result = match result {
                Err(error) if error.code == agent_client_protocol::ErrorCode::METHOD_NOT_FOUND => {
                    state.negotiated.steer = false;
                    state.refresh_capabilities();
                    result_peer
                        .remember(&state, None)
                        .await
                        .and(Err(method_unavailable()))
                }
                result => result.map_err(response_error).and_then(|response| {
                    match response["outcome"].as_str() {
                        Some("injected")
                            if state.current
                                && state
                                    .active
                                    .as_ref()
                                    .is_some_and(|prompt| prompt.turn == turn) =>
                        {
                            if state.history_error.is_none() {
                                crate::history::append(&mut state.history, "user", &input);
                            }
                            state
                                .active
                                .as_mut()
                                .expect("checked active prompt")
                                .history_end += input.len();
                            Ok(())
                        }
                        Some("promptRequired") => Err(prompt_required()),
                        Some("failed") => {
                            Err(Error::StateConflict("ACP steering was rejected".into()))
                        }
                        _ => Err(Error::ControlUnknown(
                            "ACP steering outcome could not be associated with the active Turn"
                                .into(),
                        )),
                    }
                }),
            };
            if result.is_ok()
                && let Some(output) = &output
            {
                let prompt = state.active.as_mut().expect("checked active prompt");
                // Live presentation is best effort; the injected input is already confirmed.
                if let Err(error) =
                    crate::live_output::user_input(output, &session, &runtime, prompt, &input).await
                {
                    tracing::warn!(%session, %error, "ACP live steering input rejected");
                }
            }
            if matches!(result, Err(Error::ControlUnknown(_))) {
                result_peer.invalidate(
                    &mut state,
                    result.as_ref().expect_err("checked control error"),
                );
            }
            let result = match result {
                Ok(()) => result_peer.remember(&state, None).await,
                Err(error) => Err(error),
            };
            let _ = send.send(result);
            Ok(())
        })
        .map_err(crate::peer::submission_error)?;
    if let Err(error) = peer.receipts.wait(key).await {
        peer.invalidate(&mut state, &error);
        return Err(error);
    }
    drop(state);
    receive
        .await
        .map_err(|_| Error::ControlUnknown("ACP steering response was lost".into()))??;
    Ok(InputReceipt {
        turn_pending: false,
        native_turn_id: None,
        runtime_id: target.runtime_id.clone(),
    })
}
