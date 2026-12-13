use crate::{
    InterjectionProtocol,
    relay::Observation,
    steering::{Interjection, method_unavailable, response_error, text_digest},
};
use crate::{
    peer::{Peer, SessionState},
    steering::prompt_required,
};
use agent_client_protocol::UntypedMessage;
use pontia_agent_control::{control::InputReceipt, runtime::ControlTarget};
use pontia_core::{Error, Result};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::MutexGuard;
use tokio::sync::oneshot;

impl InterjectionProtocol {
    pub(crate) async fn send(
        &self,
        peer: &Arc<Peer>,
        mut state: MutexGuard<'_, SessionState>,
        target: &ControlTarget,
        turn: &str,
        input: &str,
    ) -> Result<InputReceipt> {
        let id = pontia_core::ids::new_dispatch_id().to_string();
        let request = peer.connection.prepare_request(
            UntypedMessage::new(
                self.method,
                json!({"sessionId":state.native,"interjectionId":id,"text":input}),
            )
            .map_err(crate::peer::submission_error)?,
        );
        let key = serde_json::to_string(request.id())?;
        let prompt = state
            .active
            .as_ref()
            .and_then(|p| p.prompt_index)
            .ok_or_else(prompt_required)?;
        state.interjections.insert(
            id.clone(),
            Interjection {
                request_id: serde_json::to_value(request.id())?,
                turn: turn.into(),
                digest: text_digest(input),
                prompt,
                shown: false,
            },
        );
        if let Err(error) = peer.remember(&state, None).await {
            state.interjections.remove(&id);
            return Err(error);
        }
        let result_peer = peer.clone();
        let (send, receive) = oneshot::channel();
        request
            .on_receiving_result(async move |result| {
                let outcome = match result {
                    Ok(value)
                        if value.pointer("/result/status").and_then(Value::as_str)
                            == Some("queued") =>
                    {
                        Ok(())
                    }
                    Err(error)
                        if error.code == agent_client_protocol::ErrorCode::METHOD_NOT_FOUND =>
                    {
                        let mut state = result_peer.state.lock().await;
                        state.negotiated.interject = false;
                        state.interjections.remove(&id);
                        state.refresh_capabilities();
                        result_peer
                            .remember(&state, None)
                            .await
                            .and(Err(method_unavailable()))
                    }
                    Err(error) => Err(response_error(error)),
                    Ok(_) => Err(Error::ControlUnknown(
                        "ACP interjection receipt has unknown status".into(),
                    )),
                };
                let _ = send.send(outcome);
                Ok(())
            })
            .map_err(crate::peer::submission_error)?;
        peer.receipts.wait(key).await?;
        drop(state);
        tokio::time::timeout(std::time::Duration::from_secs(30), receive)
            .await
            .map_err(|_| Error::ControlUnknown("ACP interjection receipt timed out".into()))?
            .map_err(|_| Error::ControlUnknown("ACP interjection response was lost".into()))??;
        Ok(InputReceipt {
            turn_pending: true,
            native_turn_id: None,
            runtime_id: target.runtime_id.clone(),
        })
    }
}
impl Peer {
    pub(crate) async fn reconcile_interjections(
        &self,
        state: &mut crate::peer::SessionState,
    ) -> Result<()> {
        state.interjections.clear();
        self.remember(state, None).await
    }

    pub(crate) async fn interjection_echo(&self, method: &str, params: &Value) -> Result<()> {
        let mut state = self.state.lock().await;
        if !state.current
            || !state.agent.interjection.is_some_and(|p| p.echo == method)
            || state.native.as_ref().map(|s| s.0.as_ref()) != params["sessionId"].as_str()
        {
            return Ok(());
        }
        let Some(id) = params["interjectionId"].as_str() else {
            return Ok(());
        };
        let Some(entry) = state.interjections.get_mut(id) else {
            return Ok(());
        };
        let Some(text) = params["text"].as_str() else {
            return Ok(());
        };
        if entry.shown || text_digest(text) != entry.digest {
            return Ok(());
        }
        entry.shown = true;
        let turn = entry.turn.clone();
        if let Some(prompt) = state.active.as_mut().filter(|p| p.turn == turn)
            && let Some(output) = self.events.live_output()
        {
            crate::live_output::user_input(&output, &self.session, &self.runtime, prompt, text)
                .await?;
        }
        self.remember(&state, None).await
    }
}

struct Promotion {
    id: String,
    digest: String,
    summary: String,
    index: usize,
    started: bool,
}

#[derive(Default)]
pub(crate) struct Promotions {
    promotion: Option<Promotion>,
    next_index: usize,
    original_terminal: Option<(String, String)>,
    original_native: Option<String>,
}

#[derive(Default)]
pub(crate) struct Events {
    pub finish_original: Option<String>,
    pub observations: Vec<Observation>,
}

impl Promotions {
    pub(crate) fn observe(&mut self, context: &Value, frame: &Value) -> Events {
        let mut events = Events::default();
        let params = &frame["params"];
        let method = &frame["method"];
        let protocol = &context["protocol"];
        if params["sessionId"] != context["native"] || params["_meta"]["isReplay"] == true {
            return events;
        }
        if method == &protocol["queue"]
            && params["runningKind"] == "prompt"
            && let (Some(id), Some(text), Some(prefix)) = (
                params["runningPromptId"].as_str(),
                params["runningText"].as_str(),
                protocol["promoted_prefix"].as_str(),
            )
        {
            if !id.starts_with(prefix) {
                self.original_native = Some(id.into());
                self.original_terminal = None;
                if let Some(index) = context["active"]["prompt_index"].as_u64() {
                    self.next_index = index as usize + 1;
                }
            } else if self.promotion.as_ref().is_none_or(|p| p.id != id) {
                let index = self.next_index;
                self.next_index += 1;
                self.promotion = Some(Promotion {
                    id: id.into(),
                    digest: crate::steering::text_digest(text),
                    summary: text.chars().take(200).collect(),
                    index,
                    started: false,
                });
                events
                    .observations
                    .push(Observation::PromotionPending { native: id.into() });
            }
            return events;
        }
        let update = &params["update"];
        let terminal =
            method == &protocol["terminal"] && update["sessionUpdate"] == "turn_completed";
        if terminal
            && update["prompt_id"]
                .as_str()
                .is_some_and(|id| Some(id) == self.original_native.as_deref())
            && let (Some(turn), Some(reason)) = (
                context["active"]["turn"].as_str(),
                update["stop_reason"].as_str(),
            )
        {
            self.original_terminal = Some((turn.into(), reason.into()));
            return events;
        }
        let Some(Promotion {
            id,
            digest,
            summary,
            index,
            started,
        }) = self.promotion.as_mut()
        else {
            return events;
        };
        let activity = method == "session/update"
            && params["_meta"]["promptId"] == *id
            && matches!(
                update["sessionUpdate"].as_str(),
                Some(
                    "agent_message_chunk"
                        | "agent_thought_chunk"
                        | "tool_call"
                        | "tool_call_update"
                        | "plan"
                )
            );
        let completed = terminal && update["prompt_id"] == *id;
        if !activity && !completed {
            return events;
        }
        let native = id.clone();
        let index = *index;
        if !*started {
            *started = true;
            let digest = digest.clone();
            let summary = summary.clone();
            if let Some((turn, reason)) = self.original_terminal.take()
                && context["active"]["turn"] == turn
            {
                events.finish_original = Some(reason);
            }
            events.observations.push(Observation::PromotionStarted {
                native: native.clone(),
                digest,
                summary,
                index,
            });
        }
        if completed && let Some(reason) = update["stop_reason"].as_str() {
            events.observations.push(Observation::PromotionFinished {
                native,
                reason: reason.into(),
                index,
            });
            self.promotion = None;
        }
        events
    }
}
