use crate::peer::{Peer, SessionState, protocol_error};

use agent_client_protocol::UntypedMessage;
use pontia_agent_control::client_contract::raw_transcripts::{TimelineItem, TurnTimelineItem};
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize, Serialize)]
pub(crate) struct Pending {
    pub operation: String,
    pub request_id: Value,
}

pub(crate) async fn request(peer: &Peer, operation: String) -> Result<()> {
    let mut state = peer.state.lock().await;
    if !state
        .capabilities
        .as_ref()
        .is_some_and(|caps| caps.manual_compaction)
    {
        return Err(Error::Unsupported(
            "Manual compaction is unavailable".into(),
        ));
    }
    let request = peer.connection.prepare_request(
        UntypedMessage::new(
            state
                .agent
                .compaction
                .expect("negotiated compaction protocol")
                .hooks()
                .method,
            json!({"sessionId": state.native}),
        )
        .map_err(protocol_error)?,
    );
    let key = serde_json::to_string(request.id())?;
    state.compaction = Some(Pending {
        operation,
        request_id: serde_json::to_value(request.id())?,
    });
    state.refresh_capabilities();
    // The detached relay correlates native completion even if pontiad disconnects.
    let remember = peer.remember(&state, None);
    let sent = async move {
        remember.await?;
        request
            .on_receiving_result(async |_| Ok(()))
            .map_err(protocol_error)?;
        peer.receipts.wait(key).await
    }
    .await;
    if let Err(error) = &sent {
        peer.invalidate(&mut state, error);
    }
    sent
}

impl Peer {
    pub(crate) async fn finish_compaction(
        &self,
        state: &mut SessionState,
        operation: &str,
    ) -> Result<()> {
        if state
            .compaction
            .as_ref()
            .is_some_and(|pending| pending.operation == operation)
        {
            state.history_dirty = true;
            state.compaction = None;
            state.refresh_capabilities();
            self.remember(state, None).await?;
        }
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) struct Checkpoint {
    pub offset: usize,
    pub id: String,
    pub created_at: String,
}

impl Checkpoint {
    pub(crate) fn item(&self) -> TurnTimelineItem {
        TurnTimelineItem {
            turn_id: None,
            item: TimelineItem {
                item_id: format!(
                    "acp:{:020}:checkpoint:{}:{}",
                    self.offset, self.created_at, self.id
                ),
                kind: "context_compaction".into(),
                role: "system".into(),
                raw_kind: Some("compaction_checkpoint".into()),
                status: Some("completed".into()),
                occurred_at: Some(self.created_at.clone()),
                content_preview: String::new(),
                title: None,
                call_id: None,
                managed_tool_use: None,
            },
        }
    }
}

pub(crate) fn replay(state: &mut SessionState, method: &str, params: &Value) {
    if let Some(checkpoint) = state.agent.checkpoint()
        && method == checkpoint.method
        && state.current
        && state
            .native
            .as_ref()
            .is_some_and(|native| params["sessionId"].as_str() == Some(native.0.as_ref()))
        && let Some(replay) = &mut state.replay
    {
        replay.checkpoint(checkpoint, params);
    }
}
