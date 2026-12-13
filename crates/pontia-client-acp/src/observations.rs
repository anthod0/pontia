use crate::{
    peer::{Peer, fact, runtime_event},
    relay::{Observation, Report},
};
use pontia_agent_control::{PontiaEventType, UpsertAgentBindingRequest};
use pontia_core::{Error, Result, domain::EventType};
use serde_json::json;
use std::sync::Arc;

impl Peer {
    pub(crate) async fn apply_report(self: &Arc<Self>, report: Report) -> Result<()> {
        let events = &self.events;
        let session = &self.session;
        let runtime = &self.runtime;
        match report.observation {
            Observation::SteeringInjected(crate::vendors::SteeringReport::Injected {
                request,
                turn,
                text,
                history_end,
            }) => {
                let mut state = self.state.lock().await;
                let waiting = state
                    .steering_receipts
                    .get(&request)
                    .is_some_and(|w| !w.is_closed());
                if let Some(prompt) = state.active.as_mut().filter(|p| p.turn == turn) {
                    if prompt.history_end < history_end {
                        prompt.history_end = history_end;
                        if waiting
                            && let Some(output) = events.live_output()
                            && let Err(error) = crate::live_output::user_input(
                                &output, session, runtime, prompt, &text,
                            )
                            .await
                        {
                            tracing::warn!(%session, %error, "ACP live steering input rejected");
                        }
                    }
                    state.steering_history_pending = true;
                    state.refresh_capabilities();
                    self.remember(&state, None).await?;
                    if let Some(waiter) = state.steering_receipts.remove(&request) {
                        let _ = waiter.send(Ok(()));
                    }
                }
            }
            Observation::PromotionPending { native } => {
                let mut state = self.state.lock().await;
                state.promoted = Some(native);
                state.refresh_capabilities();
                self.remember(&state, None).await?;
            }
            Observation::PromotionStarted {
                native,
                digest: _,
                summary,
                index,
            } => {
                let key = format!("acp:promoted:{native}");
                let result = fact(
                    events,
                    session,
                    runtime,
                    None,
                    EventType::TurnStarted,
                    key,
                    json!({"acp_history_anchor":{"prompt":index},"input":{"summary":summary}}),
                )
                .await?;
                let turn = result
                    .turn_id
                    .ok_or_else(|| Error::Domain("Missing observed Turn identity".into()))?;
                let mut state = self.state.lock().await;
                state.active = Some(crate::peer::Prompt {
                    turn,
                    prompt_index: Some(index),
                    request_id: serde_json::Value::Null,
                    started: true,
                    sequence: 0,
                    raw_results: Default::default(),
                    tool_states: Default::default(),
                    thought: None,
                    cancelled: false,
                    history_index: 0,
                    history_end: 0,
                });
                state.promoted = Some(native);
                state.refresh_capabilities();
                self.remember(&state, None).await?;
            }
            Observation::PromotionFinished {
                native,
                reason,
                index,
            } => {
                let turn = events
                    .store()
                    .queries()
                    .find_by_report_key(
                        session,
                        EventType::TurnStarted,
                        &format!("acp:promoted:{native}"),
                    )
                    .await?
                    .and_then(|event| event.turn_id)
                    .ok_or_else(Error::missing_record)?;
                self.state.lock().await.promoted = None;
                self.finish_turn(turn, reason, json!({"prompt":index+1}))
                    .await?;
            }
            Observation::Setup {
                binding,
                metadata,
                model,
                reasoning_effort,
                cwd,
            } => {
                events
                    .store()
                    .bindings()
                    .upsert_binding(UpsertAgentBindingRequest {
                        session_id: session.clone(),
                        client_type: "acp".into(),
                        launch_cwd: cwd.clone(),
                        client_session_key: binding.clone(),
                        client_session_file: None,
                        metadata: metadata.clone(),
                    })
                    .await?;
                self.relay
                    .call("relay.bind", json!({"client_session_key":binding}))
                    .await?;
                if let Some(model) = model {
                    crate::models::report(events, session, runtime, &model, report.key.clone())
                        .await?;
                }
                crate::models::report_effort(
                    events,
                    session,
                    runtime,
                    reasoning_effort,
                    report.key.clone(),
                )
                .await?;
                let record = events
                    .store()
                    .queries()
                    .session_runtime(runtime)
                    .await?
                    .ok_or_else(Error::missing_record)?;
                if record.state != "running" {
                    runtime_event(
                        events,
                        session,
                        runtime,
                        PontiaEventType::RuntimeReady,
                        json!({}),
                    )
                    .await?;
                }
                fact(
                    events, session, runtime, None, EventType::SessionReady, report.key,
                    json!({"client_session_key": binding, "launch_cwd": cwd, "binding_metadata": metadata}),
                ).await?;
            }
            Observation::CompactionStarted { operation, manual } => {
                fact(
                    events,
                    session,
                    runtime,
                    None,
                    EventType::SessionCompactionStarted,
                    format!("acp:compaction_started:{operation}"),
                    json!({"operation_id":operation,"trigger":if manual {"manual"} else {"unknown"}}),
                )
                .await?;
            }
            Observation::Compacted {
                operation,
                manual,
                native_compaction_id,
                tokens_before,
                tokens_after,
            } => {
                // A reader observing the committed fact must also see the finished native operation.
                let mut state = self.state.lock().await;
                if state.agent.checkpoint().is_some() {
                    // The peer delivers checkpoint identity and time only during replay.
                    state.checkpoints_need_replay = true;
                }
                fact(
                    events,
                    session,
                    runtime,
                    None,
                    EventType::SessionCompactionCompleted,
                    format!("acp:compacted:{operation}"),
                    json!({"operation_id":operation,"trigger":if manual {"manual"} else {"unknown"},
                        "native_compaction_id":native_compaction_id,
                        "tokens_before":tokens_before,"tokens_after":tokens_after}),
                )
                .await?;
                if manual {
                    self.finish_compaction(&mut state, &operation).await?;
                }
            }
            Observation::CompactionFailed {
                operation,
                manual,
                aborted,
                message,
            } => {
                let mut state = self.state.lock().await;
                fact(events, session, runtime, None, EventType::SessionCompactionFailed,
                    format!("acp:compaction_failed:{operation}"),
                    json!({"operation_id":operation,"trigger":if manual {"manual"} else {"unknown"},"aborted":aborted,"error_message":message})).await?;
                if manual {
                    self.finish_compaction(&mut state, &operation).await?;
                }
            }
            Observation::Usage { used, size } => {
                if size == 0 {
                    return Err(Error::Domain("ACP usage capacity is zero".into()));
                }
                let usage = json!({
                    "used_tokens": used,
                    "max_tokens": size,
                    "remaining_tokens": size.saturating_sub(used),
                    "usage_ratio": (used as f64 / size as f64).min(1.0),
                    "confidence": "exact",
                });
                fact(
                    events,
                    session,
                    runtime,
                    None,
                    EventType::SessionContextUsageUpdated,
                    report.key,
                    json!({"context_usage": usage}),
                )
                .await?;
            }
            Observation::UsageEstimate { ratio, size } => {
                let used = size.map(|size| (ratio * size as f64).round() as u64);
                fact(events, session, runtime, None, EventType::SessionContextUsageUpdated,
                    report.key, json!({"context_usage":{
                        "usage_ratio": ratio, "confidence": "estimated", "max_tokens": size,
                        "used_tokens": used, "remaining_tokens": size.zip(used).map(|(size, used)| size - used)
                    }})).await?;
            }
            Observation::Model { model } => {
                crate::models::report(events, session, runtime, &model, report.key).await?;
            }
            Observation::ReasoningEffort { effort } => {
                crate::models::report_effort(events, session, runtime, effort, report.key).await?;
            }
            Observation::Started { turn, anchor } => {
                fact(
                    events,
                    session,
                    runtime,
                    Some(&turn),
                    EventType::TurnStarted,
                    format!("acp:{turn}:turn.started"),
                    json!({"acp_history_anchor":anchor}),
                )
                .await?;
                if let Some(prompt) = self
                    .state
                    .lock()
                    .await
                    .active
                    .as_mut()
                    .filter(|p| p.turn == turn)
                {
                    prompt.started = true;
                }
            }
            Observation::Finished {
                turn,
                anchor,
                reason,
            } => {
                self.finish_turn(turn, reason, anchor).await?;
            }
            Observation::PromptFailed {
                turn,
                anchor,
                failure,
            } => {
                self.finish_turn_as(
                    turn,
                    EventType::TurnFailed,
                    crate::failure::rpc_payload(&failure),
                    anchor,
                    false,
                )
                .await?;
            }
            Observation::Delivered {
                registration,
                digest,
            } => {
                self.interactions
                    .settle(session, &registration, &digest, &report.key, "delivered")
                    .await?;
            }
            Observation::Cancelled {
                registration,
                digest,
            } => {
                if let Some((stored, original)) = self
                    .interactions
                    .registration(session, &registration)
                    .await?
                {
                    if digest != original {
                        return Err(Error::StateConflict(
                            "ACP cancellation identity changed".into(),
                        ));
                    }
                    self.interactions
                        .expire(session, &stored.interaction_id)
                        .await?;
                    self.state
                        .lock()
                        .await
                        .permissions
                        .remove(&stored.interaction_id);
                }
            }
            Observation::Permission { .. } => {
                return Err(Error::Domain(
                    "Permission requires its native responder".into(),
                ));
            }
        }
        Ok(())
    }

    async fn finish_turn(
        self: &Arc<Self>,
        turn: String,
        reason: String,
        anchor: serde_json::Value,
    ) -> Result<()> {
        let (kind, failure) = match reason.as_str() {
            "end_turn" => (EventType::TurnCompleted, None),
            "cancelled" => (EventType::TurnInterrupted, None),
            _ => (
                EventType::TurnFailed,
                Some(crate::failure::stopped(&reason)),
            ),
        };
        let mut data = json!({"stopReason":reason});
        if let Some(failure) = failure {
            data["failure"] = json!(failure);
        }
        self.finish_turn_as(turn, kind, data, anchor, true).await
    }

    pub(crate) async fn fail_turn(
        self: &Arc<Self>,
        turn: String,
        failure: agent_client_protocol::Error,
        started: bool,
        head: usize,
        tail: usize,
    ) -> Result<()> {
        if !started {
            fact(
                &self.events,
                &self.session,
                &self.runtime,
                Some(&turn),
                EventType::TurnStarted,
                format!("acp:{turn}:turn.started"),
                json!({"acp_history_anchor":head}),
            )
            .await?;
        }
        // A response error is ordered after every update for this prompt, so the
        // resident snapshot is already complete and must remain readable.
        self.finish_turn_as(
            turn,
            EventType::TurnFailed,
            crate::failure::rpc_payload(&failure),
            json!(tail),
            false,
        )
        .await
    }

    async fn finish_turn_as(
        self: &Arc<Self>,
        turn: String,
        kind: EventType,
        mut data: serde_json::Value,
        anchor: serde_json::Value,
        reload_history: bool,
    ) -> Result<()> {
        let events = &self.events;
        let session = &self.session;
        let runtime = &self.runtime;
        {
            let mut state = self.state.lock().await;
            if state.active.as_ref().is_some_and(|p| p.turn == turn) {
                for (_, waiter) in state.steering_receipts.drain() {
                    let _ = waiter.send(Err(Error::StateConflict(
                        "ACP Turn ended before steering was injected".into(),
                    )));
                }
            }
        }
        data["acp_history_anchor"] = anchor;
        fact(
            events,
            session,
            runtime,
            Some(&turn),
            kind,
            format!("acp:{turn}:{kind}"),
            data,
        )
        .await?;
        let mut state = self.state.lock().await;
        if state.active.as_ref().is_some_and(|p| p.turn == turn) {
            state.history_dirty |= reload_history;
            let reattached = matches!(
                state.history_error,
                Some(crate::history::HistoryIssue::ReattachedPrompt)
            );
            state.active = None;
            self.remember(&state, None).await?;
            let permissions = std::mem::take(&mut state.permissions);
            state.refresh_capabilities();
            drop(state);
            if reattached {
                self.reload_history();
            }
            crate::interactions::expire(&self.interactions, session, permissions, None).await?;
        }
        if let Some(writer) = events.timeline_cache_writer() {
            let session = session.clone();
            tokio::spawn(async move { writer.flush(&session, Some(&turn)).await });
        }
        Ok(())
    }
}
