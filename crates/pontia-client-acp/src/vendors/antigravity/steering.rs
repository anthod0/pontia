use crate::{
    peer::{Peer, SessionState},
    steering::prompt_required,
};
use agent_client_protocol::v1::schema::{ContentBlock, PromptRequest, TextContent};
use pontia_agent_control::{control::InputReceipt, runtime::ControlTarget};
use pontia_core::{Error, Result};
use std::sync::Arc;
use tokio::sync::MutexGuard;

pub(super) async fn send(
    peer: &Arc<Peer>,
    mut state: MutexGuard<'_, SessionState>,
    target: &ControlTarget,
    turn: &str,
    input: &str,
) -> Result<InputReceipt> {
    let native = state.native.clone().ok_or_else(prompt_required)?;
    let request = peer.connection.prepare_request(PromptRequest::new(
        native,
        vec![ContentBlock::Text(TextContent::new(input))],
    ));
    let id = serde_json::to_value(request.id())?;
    let key = id.to_string();
    peer.receipts.steering_request(key.clone(), turn);
    let result_peer = peer.clone();
    let result_id = id.clone();
    request
        .on_receiving_result(async move |result| {
            if let Err(error) = crate::peer::finish(&result_peer, &result_id, result).await {
                tracing::warn!(%result_id, %error, "ACP steering prompt failed");
            }
            Ok(())
        })
        .map_err(crate::peer::submission_error)?;
    if let Err(error) = peer.receipts.wait(key).await {
        if matches!(error, Error::ControlUnknown(_)) {
            peer.invalidate(&mut state, &error);
        }
        return Err(error);
    }
    let prompt = state.active.as_mut().expect("checked active prompt");
    prompt.request_id = id;
    prompt.history_end += input.len();
    if let Some(output) = peer.events.live_output()
        && let Err(error) = crate::live_output::user_input(
            &output,
            &target.session_id,
            &peer.runtime,
            prompt,
            input,
        )
        .await
    {
        tracing::warn!(%turn, %error, "ACP live steering input rejected");
    }
    // agy may finish streaming its previous answer before consuming this input.
    // Only session/load gives the native position of the injected message.
    let start = prompt.history_index;
    state
        .steered_inputs
        .get_or_insert_with(|| (start, String::new()))
        .1
        .push_str(input);
    state.steering_history_pending = true;
    state.refresh_capabilities();
    Ok(InputReceipt {
        turn_pending: false,
        native_turn_id: None,
        runtime_id: target.runtime_id.clone(),
    })
}
