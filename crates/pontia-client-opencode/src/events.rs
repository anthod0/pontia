use crate::{
    adoption, api, live_output,
    service::{RecoveryState, ServiceManager},
    shared::Shared,
    shared::{ActiveCompaction, Execution},
};
use futures_util::StreamExt;
use pontia_agent_control::{
    ClientServiceContext, ControlChange, EventIngestService, ReportedFact,
    turns::NativeTurnObservation,
};
use pontia_core::{Error, Result, domain::EventType};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::sync::{mpsc, watch};

const EVENT_BUFFER: usize = 128;

pub struct Bus {
    state: ClientServiceContext,
    shared: Arc<Shared>,
}

impl Bus {
    pub fn new(state: ClientServiceContext, shared: Arc<Shared>) -> Self {
        Self { state, shared }
    }

    pub async fn run(self, mut shutdown: watch::Receiver<bool>) -> Result<()> {
        let mut event_delay = Duration::from_millis(250);
        let mut recovery = RecoveryState::default();
        loop {
            if *shutdown.borrow() {
                return Ok(());
            }
            if !crate::service::is_needed(&self.state).await? {
                return Ok(());
            }
            let manager = self.shared.manager_at(Some(self.state.pontia_home()))?;
            let was_degraded = recovery.degraded;
            let service = if recovery.degraded {
                match manager.discover().await {
                    Ok(Some(service)) => Ok(service),
                    Ok(None) => Err(Error::Unavailable(
                        "OpenCode service remains unavailable".into(),
                    )),
                    Err(error) => Err(error),
                }
            } else {
                manager.ensure().await
            };
            let service = match service {
                Ok(service) => {
                    recovery.recovered();
                    if was_degraded {
                        event_delay = Duration::from_millis(250);
                    }
                    service
                }
                Err(error) => {
                    let delay = recovery.failed();
                    if recovery.degraded {
                        self.shared.health.set_unavailable();
                    } else {
                        self.shared.health.set_reconnecting();
                    }
                    tracing::warn!(%error, "OpenCode event service unavailable");
                    tokio::select! {
                        _ = shutdown.changed() => continue,
                        _ = tokio::time::sleep(delay) => {}
                    }
                    continue;
                }
            };
            let connected_at = tokio::time::Instant::now();
            match self.connection(&manager, &service, &mut shutdown).await {
                Ok(()) if *shutdown.borrow() => return Ok(()),
                Ok(()) => {}
                Err(error) => tracing::warn!(%error, "OpenCode event connection lost"),
            }
            crate::interactions::await_reconnect(&self.shared).await;
            self.shared.health.set_reconnecting();
            tokio::select! {
                _ = shutdown.changed() => {}
                _ = tokio::time::sleep(event_delay) => {}
            }
            event_delay = if connected_at.elapsed() >= Duration::from_secs(30) {
                Duration::from_millis(250)
            } else {
                (event_delay * 2).min(Duration::from_secs(10))
            };
        }
    }

    async fn connection(
        &self,
        manager: &ServiceManager,
        service: &crate::service::DiscoveredService,
        shutdown: &mut watch::Receiver<bool>,
    ) -> Result<()> {
        let response = service
            .client
            .event_stream()
            .await
            .map_err(|error| Error::Unavailable(error.to_string()))?;
        let (processor_errors, mut processor_error) = mpsc::unbounded_channel();
        let (start_processing, processing_started) = watch::channel(false);
        let mut reader = tokio::spawn(pump_event_sse(
            response,
            self.state.event_ingest_service(),
            self.shared.clone(),
            service.client.clone(),
            service.instance_id.clone(),
            processor_errors,
            processing_started,
        ));
        if let Err(error) = self.reconcile(service).await {
            reader.abort();
            return Err(error);
        }
        start_processing
            .send(true)
            .map_err(|_| Error::Unavailable("OpenCode event reader stopped".into()))?;
        self.shared.health.set_healthy();
        let mut control_changes = self.state.control_changes().subscribe();
        let mut health_check = tokio::time::interval(Duration::from_secs(30));
        health_check.tick().await;
        loop {
            tokio::select! {
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        reader.abort();
                        return Ok(());
                    }
                }
                _ = health_check.tick() => {
                    if !crate::service::is_needed(&self.state).await? {
                        reader.abort();
                        return Ok(());
                    }
                    let current = match manager.discover().await {
                        Ok(Some(current)) => current,
                        Ok(None) => {
                            reader.abort();
                            return Err(Error::Unavailable("OpenCode service is unavailable".into()));
                        }
                        Err(error) => {
                            reader.abort();
                            return Err(error);
                        }
                    };
                    if current.instance_id != service.instance_id {
                        reader.abort();
                        return Err(Error::Unavailable("OpenCode service was replaced".into()));
                    }
                }
                error = processor_error.recv() => {
                    reader.abort();
                    return Err(error.unwrap_or_else(|| Error::Unavailable("OpenCode event processor stopped".into())));
                }
                result = &mut reader => {
                    return result.map_err(|error| Error::Unavailable(error.to_string()))?;
                }
                change = control_changes.recv() => {
                    match change {
                        Ok(ControlChange::WorkspaceRegistered { canonical_path, .. }) => {
                            self.discover_newly_matched(service, Some(&canonical_path)).await?;
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            self.discover_newly_matched(service, None).await?;
                        }
                        Ok(ControlChange::AgentClientConfigurationChanged { client_type }) if client_type == "opencode" => {
                            reader.abort();
                            return Ok(());
                        }
                        Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Closed) => {}
                    }
                }
            }
        }
    }

    async fn reconcile(&self, service: &crate::service::DiscoveredService) -> Result<()> {
        let events = self.state.event_ingest_service();
        let active = service.client.active_sessions().await?;
        for native in active.keys() {
            let info = service.client.session(native).await?;
            adoption::adopt(
                &events,
                &self.shared,
                &service.client,
                &service.instance_id,
                native,
                info,
                None,
            )
            .await?;
        }
        for item in self
            .state
            .queries()
            .list_active_shutdown_sessions("opencode")
            .await?
        {
            let Some(binding) = events
                .store()
                .bindings()
                .binding_for_session(&item.session_id)
                .await?
            else {
                continue;
            };
            let metadata = events
                .store()
                .queries()
                .session_metadata(&item.session_id)
                .await?
                .unwrap_or_default();
            let replaced = metadata["opencode_server_instance"]
                .as_str()
                .is_some_and(|previous| previous != service.instance_id);
            crate::session::replay_environment(
                &events.store(),
                &item.session_id,
                &binding.client_session_key,
                &service.client,
                false,
            )
            .await?;
            if active.contains_key(&binding.client_session_key) {
                rehydrate_execution(
                    &events,
                    &self.shared,
                    &item.session_id,
                    &binding.client_session_key,
                )
                .await?;
            }
            catch_up(
                &events,
                &self.shared,
                &service.client,
                &item.session_id,
                &binding.client_session_key,
            )
            .await?;
            if replaced
                && !active.contains_key(&binding.client_session_key)
                && let Some((turn_id, payload)) = events
                    .store()
                    .queries()
                    .active_turn_started_event(&item.session_id)
                    .await?
            {
                events
                    .report_fact(ReportedFact {
                        session_id: item.session_id.clone(),
                        turn_id: Some(turn_id),
                        report_key: Some(format!(
                            "opencode:{}:service-restarted",
                            binding.client_session_key
                        )),
                        fact_type: EventType::TurnInterrupted,
                        data: json!({
                            "native_turn_id":payload["native_turn_id"],
                            "failure":{"message":"opencode_service_restarted"},
                        }),
                    })
                    .await
                    .map_err(report_error)?;
            }
            events
                .store()
                .metadata()
                .update_key(&item.session_id, "opencode_server_instance", |_| {
                    Ok(json!(service.instance_id))
                })
                .await?;
        }
        self.shared
            .negative_adoptions
            .lock()
            .await
            .retain(|native, _| active.contains_key(native));
        crate::interactions::reconcile(&events, &self.shared, &service.client).await?;
        Ok(())
    }

    async fn discover_newly_matched(
        &self,
        service: &crate::service::DiscoveredService,
        workspace: Option<&str>,
    ) -> Result<()> {
        let candidates: Vec<String> = {
            let mut negative = self.shared.negative_adoptions.lock().await;
            let candidates = negative
                .iter()
                .filter(|(_, reason)| {
                    workspace.is_none_or(|workspace| reason.as_str() == workspace)
                })
                .map(|(native, _)| native.clone())
                .collect::<Vec<_>>();
            for native in &candidates {
                negative.remove(native);
            }
            candidates
        };
        if candidates.is_empty() {
            return Ok(());
        }
        let active = service.client.active_sessions().await?;
        let events = self.state.event_ingest_service();
        for native in candidates {
            if active.contains_key(&native) {
                adoption::adopt(
                    &events,
                    &self.shared,
                    &service.client,
                    &service.instance_id,
                    &native,
                    None,
                    None,
                )
                .await?;
            }
        }
        Ok(())
    }
}

pub async fn catch_up(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    client: &api::Client,
    session: &str,
    native: &str,
) -> Result<()> {
    let metadata = events
        .store()
        .queries()
        .session_metadata(session)
        .await?
        .unwrap_or_default();
    let cursor = metadata["opencode_log_seq"].as_u64().unwrap_or(0);
    let response = client
        .log_stream(native, cursor)
        .await
        .map_err(|error| Error::Unavailable(error.to_string()))?;
    let instance = shared
        .manager()?
        .instance_id()
        .unwrap_or_else(|| "opencode_unknown".into());
    let (sender, mut receiver) = mpsc::channel(EVENT_BUFFER);
    let reader = tokio::spawn(pump_sse(response, sender));
    while let Some(event) = receiver.recv().await {
        if event["type"] == "log.synced" {
            if let Some(seq) = event["seq"].as_u64()
                && let Err(error) = advance_cursor(events, session, seq).await
            {
                reader.abort();
                return Err(error);
            }
            reader.abort();
            return Ok(());
        }
        if let Err(error) = process_event(events, shared, client, &instance, event).await {
            reader.abort();
            return Err(error);
        }
    }
    reader
        .await
        .map_err(|error| Error::Unavailable(error.to_string()))??;
    Err(Error::Unavailable(
        "OpenCode log ended before log.synced".into(),
    ))
}

async fn process_event(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    client: &api::Client,
    instance: &str,
    event: Value,
) -> Result<()> {
    let kind = event["type"].as_str().unwrap_or_default();
    let data = &event["data"];
    let native = data["sessionID"]
        .as_str()
        .or_else(|| data["form"]["sessionID"].as_str())
        .or_else(|| {
            event
                .pointer("/durable/aggregateID")
                .and_then(Value::as_str)
        });
    let seq = event.pointer("/durable/seq").and_then(Value::as_u64);
    if let (Some(native), Some(seq)) = (native, seq)
        && let Some(binding) = events
            .store()
            .bindings()
            .binding_for_client_session("opencode", native)
            .await?
        && events
            .store()
            .queries()
            .session_metadata(&binding.session_id)
            .await?
            .and_then(|metadata| metadata["opencode_log_seq"].as_u64())
            .is_some_and(|cursor| seq <= cursor)
    {
        return Ok(());
    }
    let _operation = match native {
        Some(native) => Some(shared.lock_session(native).await),
        None => None,
    };
    match kind {
        "session.created" => {
            if let Some(native) = native {
                adoption::adopt_locked(events, shared, client, instance, native, None, None)
                    .await?;
            }
        }
        "session.forked" => {
            if let (Some(native), Some(parent)) = (native, data["parentID"].as_str()) {
                let parent_binding = events
                    .store()
                    .bindings()
                    .binding_for_client_session("opencode", parent)
                    .await?;
                let parent_is_pontia = if let Some(binding) = &parent_binding {
                    events
                        .store()
                        .queries()
                        .session_metadata(&binding.session_id)
                        .await?
                        .is_some_and(|metadata| metadata["opencode_origin"] == "pontia")
                } else {
                    false
                };
                let fork = parent_binding
                    .as_ref()
                    .map(|binding| adoption::ForkAdoption {
                        parent_native: parent,
                        parent_session: &binding.session_id,
                        turn_id: None,
                        boundary: data["boundary"].as_str(),
                        pontia_created: parent_is_pontia,
                    });
                adoption::adopt_locked(events, shared, client, instance, native, None, fork)
                    .await?;
            }
        }
        "session.execution.started" | "session.inbox.delivered" => {
            if let Some(native) = native {
                shared.negative_adoptions.lock().await.remove(native);
                let session = match events
                    .store()
                    .bindings()
                    .binding_for_client_session("opencode", native)
                    .await?
                {
                    Some(binding) => Some(binding.session_id),
                    None => {
                        adoption::adopt_locked(events, shared, client, instance, native, None, None)
                            .await?
                    }
                };
                if let Some(session) = session {
                    if kind == "session.execution.started" {
                        let info = client.session(native).await?.unwrap_or_default();
                        adoption::resume_exited(
                            events,
                            &session,
                            native,
                            info["location"]["directory"].as_str().unwrap_or_default(),
                            instance,
                        )
                        .await?;
                        let native_turn_id = format!("exec:{}", seq.unwrap_or(0));
                        shared.executions.lock().await.insert(
                            native.into(),
                            Execution {
                                native_turn_id,
                                stream_id: format!("{native}:{}", seq.unwrap_or(0)),
                                turn_id: None,
                                input_summary: None,
                                input_delivered: false,
                                input_message_id: None,
                                started_at: event["created"].clone(),
                            },
                        );
                    } else {
                        delivered(events, shared, client, &session, native, data, seq).await?;
                    }
                }
            }
        }
        "session.execution.succeeded"
        | "session.execution.failed"
        | "session.execution.interrupted" => {
            if let Some(native) = native
                && let Some(binding) = events
                    .store()
                    .bindings()
                    .binding_for_client_session("opencode", native)
                    .await?
            {
                terminal(
                    events,
                    shared,
                    client,
                    &binding.session_id,
                    native,
                    kind,
                    data,
                    seq,
                    &event,
                )
                .await?;
            }
        }
        "session.deleted" => {
            if let Some(native) = native
                && let Some(binding) = events
                    .store()
                    .bindings()
                    .binding_for_client_session("opencode", native)
                    .await?
            {
                let session = binding.session_id.clone();
                events
                    .report_fact(ReportedFact {
                        session_id: binding.session_id,
                        turn_id: None,
                        report_key: seq.map(|seq| format!("opencode:{native}:{seq}")),
                        fact_type: EventType::SessionExited,
                        data: json!({"reason":"native_session_deleted"}),
                    })
                    .await
                    .map_err(report_error)?;
                crate::interactions::expire_pontia_session(shared, &session).await?;
            }
            if let Some(native) = native {
                crate::interactions::expire_session(shared, native).await?;
                shared.usage.lock().await.remove(native);
                shared.pending_compactions.lock().await.remove(native);
                shared.active_compactions.lock().await.remove(native);
            }
        }
        "permission.asked" => {
            crate::interactions::observe_permission(events, shared, client, data.clone()).await?;
        }
        "permission.replied" => {
            if let (Some(native), Some(request)) =
                (data["sessionID"].as_str(), data["requestID"].as_str())
            {
                crate::interactions::settle_permission(shared, native, request).await?;
            }
        }
        "form.created" => {
            crate::interactions::observe_form(events, shared, client, data["form"].clone()).await?;
        }
        "form.replied" | "form.cancelled" => {
            if let (Some(native), Some(form)) = (data["sessionID"].as_str(), data["id"].as_str()) {
                crate::interactions::settle_form(shared, native, form).await?;
            }
        }
        "session.renamed" => {
            if let Some(native) = native
                && let Some(binding) = events
                    .store()
                    .bindings()
                    .binding_for_client_session("opencode", native)
                    .await?
            {
                events
                    .report_fact(ReportedFact {
                        session_id: binding.session_id,
                        turn_id: None,
                        report_key: seq.map(|seq| format!("opencode:{native}:{seq}")),
                        fact_type: EventType::SessionTitleUpdated,
                        data: json!({"title":data["title"]}),
                    })
                    .await
                    .map_err(report_error)?;
            }
        }
        "session.model.selected" => {
            if let Some(native) = native
                && let Some(binding) = events
                    .store()
                    .bindings()
                    .binding_for_client_session("opencode", native)
                    .await?
            {
                report_model(events, &binding.session_id, native, data, seq).await?;
            }
        }
        "session.usage.updated" => {
            if let Some(native) = native
                && events
                    .store()
                    .bindings()
                    .binding_for_client_session("opencode", native)
                    .await?
                    .is_some()
            {
                shared.usage.lock().await.insert(
                    native.into(),
                    json!({"cost":data["cost"],"tokens":data["tokens"]}),
                );
            }
        }
        "session.step.ended" => {
            if let Some(native) = native
                && let Some(binding) = events
                    .store()
                    .bindings()
                    .binding_for_client_session("opencode", native)
                    .await?
            {
                report_context_usage(
                    events,
                    shared,
                    client,
                    &binding.session_id,
                    native,
                    data,
                    seq,
                )
                .await?;
            }
        }
        "session.compaction.started" | "session.compaction.ended" | "session.compaction.failed" => {
            if let Some(native) = native
                && let Some(binding) = events
                    .store()
                    .bindings()
                    .binding_for_client_session("opencode", native)
                    .await?
            {
                report_compaction(
                    events,
                    shared,
                    &binding.session_id,
                    native,
                    kind,
                    data,
                    seq,
                    &event,
                )
                .await?;
            }
        }
        "session.revert.committed" => {
            if let Some(native) = native
                && let Some(binding) = events
                    .store()
                    .bindings()
                    .binding_for_client_session("opencode", native)
                    .await?
            {
                events.history_changed(&binding.session_id);
            }
        }
        "session.text.started"
        | "session.text.delta"
        | "session.text.ended"
        | "session.reasoning.started"
        | "session.reasoning.delta"
        | "session.reasoning.ended"
        | "session.tool.input.started"
        | "session.tool.input.delta"
        | "session.tool.input.ended"
        | "session.tool.called"
        | "session.tool.progress"
        | "session.tool.success"
        | "session.tool.failed" => {
            if let Some(native) = native
                && let Some(binding) = events
                    .store()
                    .bindings()
                    .binding_for_client_session("opencode", native)
                    .await?
            {
                live_output::publish_event(events, shared, &binding.session_id, native, kind, data)
                    .await?;
            }
        }
        _ => {}
    }
    if let (Some(native), Some(seq)) = (native, seq)
        && let Some(binding) = events
            .store()
            .bindings()
            .binding_for_client_session("opencode", native)
            .await?
    {
        advance_cursor(events, &binding.session_id, seq).await?;
    }
    Ok(())
}

async fn report_model(
    events: &EventIngestService,
    session: &str,
    native: &str,
    data: &Value,
    seq: Option<u64>,
) -> Result<()> {
    let provider = data["model"]["providerID"]
        .as_str()
        .ok_or_else(|| Error::Domain("OpenCode model event has no provider".into()))?;
    let model = data["model"]["id"]
        .as_str()
        .ok_or_else(|| Error::Domain("OpenCode model event has no model".into()))?;
    let key = seq.map(|seq| format!("opencode:{native}:{seq}"));
    events
        .report_fact(ReportedFact {
            session_id: session.into(),
            turn_id: None,
            report_key: key.clone(),
            fact_type: EventType::SessionModelUpdated,
            data: json!({"model":format!("{provider}/{model}")}),
        })
        .await
        .map_err(report_error)?;
    events
        .report_fact(ReportedFact {
            session_id: session.into(),
            turn_id: None,
            report_key: key.map(|key| format!("{key}:variant")),
            fact_type: EventType::SessionReasoningEffortUpdated,
            data: json!({"reasoning_effort":data["model"].get("variant").cloned().unwrap_or(Value::Null)}),
        })
        .await
        .map_err(report_error)?;
    Ok(())
}

async fn report_context_usage(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    client: &api::Client,
    session: &str,
    native: &str,
    data: &Value,
    seq: Option<u64>,
) -> Result<()> {
    let stored_model = events
        .store()
        .queries()
        .session_metadata(session)
        .await?
        .and_then(|metadata| metadata["model"].as_str().map(str::to_owned));
    let model = match stored_model {
        Some(model) => model,
        None => {
            let Some(native_session) = client.session(native).await? else {
                return Ok(());
            };
            match crate::models::model_ref(&native_session["model"]) {
                Some(model) => model,
                None => {
                    let Some(directory) = native_session["location"]["directory"].as_str() else {
                        return Ok(());
                    };
                    let default = client.default_model(directory).await?;
                    let Some(model) = crate::models::model_ref(&default) else {
                        return Ok(());
                    };
                    model
                }
            }
        }
    };
    let Some(max) = crate::models::context_limit(shared, client, native, &model).await? else {
        return Ok(());
    };
    let tokens = &data["tokens"];
    let Some(input) = tokens["input"].as_u64() else {
        return Ok(());
    };
    let Some(output) = tokens["output"].as_u64() else {
        return Ok(());
    };
    let Some(cache_read) = tokens["cache"]["read"].as_u64() else {
        return Ok(());
    };
    let Some(cache_write) = tokens["cache"]["write"].as_u64() else {
        return Ok(());
    };
    let cache = cache_read.saturating_add(cache_write);
    let used = input.saturating_add(cache);
    events
        .report_fact(ReportedFact {
            session_id: session.into(),
            turn_id: None,
            report_key: seq.map(|seq| format!("opencode:{native}:{seq}")),
            fact_type: EventType::SessionContextUsageUpdated,
            data: json!({
                "model":model,
                "context_usage":{
                    "used_tokens":used,
                    "max_tokens":max,
                    "remaining_tokens":max.saturating_sub(used),
                    "usage_ratio":(used as f64 / max as f64).min(1.0),
                    "input_tokens":input,
                    "output_tokens":output,
                    "cache_tokens":cache,
                    "confidence":"exact",
                },
            }),
        })
        .await
        .map_err(report_error)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn report_compaction(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    session: &str,
    native: &str,
    kind: &str,
    data: &Value,
    seq: Option<u64>,
    event: &Value,
) -> Result<()> {
    let trigger = if data["reason"] == "manual" {
        "manual"
    } else {
        "threshold"
    };
    let generated = || {
        format!(
            "opencode:{native}:{}",
            seq.map_or_else(|| event["id"].to_string(), |seq| seq.to_string())
        )
    };
    let (fact_type, operation, payload) = match kind {
        "session.compaction.started" => {
            let operation = if trigger == "manual" {
                shared
                    .pending_compactions
                    .lock()
                    .await
                    .remove(native)
                    .unwrap_or_else(generated)
            } else {
                generated()
            };
            shared.active_compactions.lock().await.insert(
                native.into(),
                ActiveCompaction {
                    operation_id: operation.clone(),
                    trigger,
                },
            );
            (EventType::SessionCompactionStarted, operation, json!({}))
        }
        "session.compaction.ended" => {
            let active = shared.active_compactions.lock().await.remove(native);
            let operation = active
                .as_ref()
                .map(|active| active.operation_id.clone())
                .unwrap_or_else(generated);
            let trigger = active.as_ref().map_or(trigger, |active| active.trigger);
            (
                EventType::SessionCompactionCompleted,
                operation,
                json!({
                    "trigger":trigger,
                    "native_compaction_id":event["id"],
                    "tokens_before":null,
                    "tokens_after":null,
                }),
            )
        }
        _ => {
            let active = shared.active_compactions.lock().await.remove(native);
            let operation = active
                .as_ref()
                .map(|active| active.operation_id.clone())
                .unwrap_or_else(generated);
            let trigger = active.as_ref().map_or(trigger, |active| active.trigger);
            (
                EventType::SessionCompactionFailed,
                operation,
                json!({
                    "trigger":trigger,
                    "aborted":false,
                    "error_message":data["error"]["message"].as_str(),
                }),
            )
        }
    };
    let mut payload = payload;
    payload["operation_id"] = json!(operation);
    if payload.get("trigger").is_none() {
        payload["trigger"] = json!(trigger);
    }
    events
        .report_fact(ReportedFact {
            session_id: session.into(),
            turn_id: None,
            report_key: seq.map(|seq| format!("opencode:{native}:{seq}")),
            fact_type,
            data: payload,
        })
        .await
        .map_err(report_error)?;
    Ok(())
}

async fn delivered(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    client: &api::Client,
    session: &str,
    native: &str,
    data: &Value,
    seq: Option<u64>,
) -> Result<()> {
    let Some(message) = data["inboxID"].as_str() else {
        return Ok(());
    };
    let pending = shared
        .pending
        .lock()
        .await
        .remove(&(native.into(), message.into()));
    let summary = match pending.as_ref() {
        Some(pending) => Some(pending.text.clone()),
        None => message_text(client, native, message).await?,
    };
    rehydrate_execution(events, shared, session, native).await?;
    let execution = {
        let mut executions = shared.executions.lock().await;
        let Some(execution) = executions.get_mut(native) else {
            return Ok(());
        };
        execution.input_summary = summary.clone();
        execution.input_delivered = true;
        execution.input_message_id = Some(message.into());
        execution.clone()
    };
    let turn_id = if pending.is_some() {
        events
            .report_fact(ReportedFact {
                session_id: session.into(),
                turn_id: None,
                report_key: Some(format!("opencode:{native}:{message}:start")),
                fact_type: EventType::TurnStarted,
                data: json!({
                    "native_turn_id":execution.native_turn_id,
                    "opencode_history_anchor":message,
                    "input":{"summary":summary.clone()},
                    "metadata":{"observation":"opencode","native_started_at":execution.started_at},
                }),
            })
            .await
            .map_err(report_error)?
            .turn_id
    } else {
        events
            .native_turns()
            .observe_turn(
                session,
                None,
                NativeTurnObservation {
                    native_turn_id: execution.native_turn_id.clone(),
                    input_summary: summary.clone(),
                    output_summary: None,
                    terminal: Ok(None),
                    started_at: execution.started_at.clone(),
                    completed_at: Value::Null,
                    failure: None,
                    origin: "opencode".into(),
                },
            )
            .await?;
        events
            .native_turns()
            .running_turn_id(session, &execution.native_turn_id)
            .await?
    };
    let mut executions = shared.executions.lock().await;
    if let Some(current) = executions.get_mut(native)
        && current.native_turn_id == execution.native_turn_id
    {
        current.turn_id = turn_id;
    }
    drop(executions);
    if let Some(summary) = summary {
        live_output::publish_user_input(events, shared, session, native, message, &summary).await?;
    }
    if let Some(seq) = seq {
        advance_cursor(events, session, seq).await?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn terminal(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    client: &api::Client,
    session: &str,
    native: &str,
    kind: &str,
    data: &Value,
    seq: Option<u64>,
    event: &Value,
) -> Result<()> {
    rehydrate_execution(events, shared, session, native).await?;
    let Some(execution) = shared.executions.lock().await.remove(native) else {
        return Ok(());
    };
    shared
        .tool_names
        .lock()
        .await
        .retain(|(session, _), _| session != native);
    if !execution.input_delivered {
        return Ok(());
    }
    let terminal = match kind {
        "session.execution.succeeded" => EventType::TurnCompleted,
        "session.execution.failed" => EventType::TurnFailed,
        _ => EventType::TurnInterrupted,
    };
    let messages = client.messages(native).await?;
    let output = last_assistant_text(&messages);
    let history_anchor = execution
        .input_message_id
        .as_deref()
        .and_then(|input| terminal_history_anchor(&messages, input));
    let failure = if kind == "session.execution.failed" {
        data["error"]["message"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| Some(data["error"].to_string()))
    } else {
        data["reason"].as_str().map(str::to_owned)
    };
    if let Some(turn_id) = execution.turn_id {
        let report_key = format!("opencode:{native}:{}", seq.unwrap_or(0));
        if let Some(output) = output {
            events
                .report_fact(ReportedFact {
                    session_id: session.into(),
                    turn_id: Some(turn_id.clone()),
                    report_key: Some(report_key.clone()),
                    fact_type: EventType::TurnOutput,
                    data: json!({"native_turn_id":execution.native_turn_id,"output":{"summary":output}}),
                })
                .await
                .map_err(report_error)?;
        }
        events
            .report_fact(ReportedFact {
                session_id: session.into(),
                turn_id: Some(turn_id),
                report_key: Some(report_key),
                fact_type: terminal,
                data: json!({
                    "native_turn_id":execution.native_turn_id,
                    "opencode_history_anchor":history_anchor,
                    "native_completed_at":event["created"],
                    "observation":"opencode",
                    "failure":{"message":failure},
                }),
            })
            .await
            .map_err(report_error)?;
    } else {
        events
            .native_turns()
            .observe_turn(
                session,
                None,
                NativeTurnObservation {
                    native_turn_id: execution.native_turn_id,
                    input_summary: execution.input_summary,
                    output_summary: output,
                    terminal: Ok(Some(terminal)),
                    started_at: execution.started_at,
                    completed_at: event["created"].clone(),
                    failure,
                    origin: "opencode".into(),
                },
            )
            .await?;
    }
    Ok(())
}

async fn rehydrate_execution(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    session: &str,
    native: &str,
) -> Result<()> {
    if shared.executions.lock().await.contains_key(native) {
        return Ok(());
    }
    let Some((turn_id, payload)) = events
        .store()
        .queries()
        .active_turn_started_event(session)
        .await?
    else {
        return Ok(());
    };
    let Some(native_turn_id) = payload["native_turn_id"].as_str() else {
        return Ok(());
    };
    let input_message_id = payload["opencode_history_anchor"]
        .as_str()
        .map(str::to_owned);
    shared
        .executions
        .lock()
        .await
        .entry(native.into())
        .or_insert_with(|| Execution {
            native_turn_id: native_turn_id.into(),
            stream_id: format!("{native}:{native_turn_id}"),
            turn_id: Some(turn_id),
            input_summary: payload["input"]["summary"].as_str().map(str::to_owned),
            input_delivered: true,
            input_message_id,
            started_at: payload["metadata"]["native_started_at"].clone(),
        });
    Ok(())
}

async fn message_text(client: &api::Client, native: &str, message: &str) -> Result<Option<String>> {
    Ok(client
        .messages(native)
        .await?
        .into_iter()
        .find(|item| item["id"] == message)
        .and_then(|item| item["text"].as_str().map(str::to_owned)))
}

fn last_assistant_text(messages: &[Value]) -> Option<String> {
    messages
        .iter()
        .rev()
        .find(|item| item["type"] == "assistant")
        .map(|item| {
            item["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|part| part["type"] == "text")
                .filter_map(|part| part["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .filter(|text| !text.is_empty())
}

fn terminal_history_anchor<'a>(messages: &'a [Value], input: &str) -> Option<&'a str> {
    let start = messages.iter().position(|message| message["id"] == input)?;
    messages[start + 1..]
        .iter()
        .find(|message| message["type"] == "idle")?["id"]
        .as_str()
}

async fn advance_cursor(events: &EventIngestService, session: &str, seq: u64) -> Result<()> {
    events
        .store()
        .metadata()
        .update_key(session, "opencode_log_seq", |previous| {
            Ok(json!(
                previous
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0)
                    .max(seq)
            ))
        })
        .await
}

async fn pump_sse(response: reqwest::Response, sender: mpsc::Sender<Value>) -> Result<()> {
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| Error::Unavailable(error.to_string()))?;
        buffer.extend_from_slice(&chunk);
        while let Some(frame) = take_sse_frame(&mut buffer)? {
            let data = frame
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(str::trim_start)
                .collect::<Vec<_>>()
                .join("\n");
            if data.is_empty() {
                continue;
            }
            let event: Value = serde_json::from_str(&data)
                .map_err(|error| Error::Domain(format!("invalid OpenCode SSE event: {error}")))?;
            sender
                .try_send(event)
                .map_err(|_| Error::Unavailable("OpenCode event consumer fell behind".into()))?;
        }
    }
    Ok(())
}

async fn pump_event_sse(
    response: reqwest::Response,
    events: EventIngestService,
    shared: Arc<Shared>,
    client: api::Client,
    instance: String,
    processor_errors: mpsc::UnboundedSender<Error>,
    processing_started: watch::Receiver<bool>,
) -> Result<()> {
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::new();
    let mut sessions: HashMap<String, mpsc::Sender<Value>> = HashMap::new();
    let mut processors = tokio::task::JoinSet::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| Error::Unavailable(error.to_string()))?;
        buffer.extend_from_slice(&chunk);
        while let Some(frame) = take_sse_frame(&mut buffer)? {
            let data = frame
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(str::trim_start)
                .collect::<Vec<_>>()
                .join("\n");
            if data.is_empty() {
                continue;
            }
            let event: Value = serde_json::from_str(&data)
                .map_err(|error| Error::Domain(format!("invalid OpenCode SSE event: {error}")))?;
            let deleted = event["type"] == "session.deleted";
            let session = event["data"]["sessionID"]
                .as_str()
                .or_else(|| event["data"]["form"]["sessionID"].as_str())
                .or_else(|| {
                    event
                        .pointer("/durable/aggregateID")
                        .and_then(Value::as_str)
                })
                .unwrap_or("__service__")
                .to_owned();
            while let Some(result) = processors.try_join_next() {
                result.map_err(|error| Error::Unavailable(error.to_string()))?;
            }
            sessions.retain(|_, sender| !sender.is_closed());
            if !sessions.contains_key(&session) {
                let (sender, mut receiver) = mpsc::channel(EVENT_BUFFER);
                let events = events.clone();
                let shared = shared.clone();
                let client = client.clone();
                let instance = instance.clone();
                let processor_errors = processor_errors.clone();
                let mut processing_started = processing_started.clone();
                processors.spawn(async move {
                    while !*processing_started.borrow() {
                        if processing_started.changed().await.is_err() {
                            return;
                        }
                    }
                    while let Some(event) = receiver.recv().await {
                        if let Err(error) =
                            process_event(&events, &shared, &client, &instance, event).await
                        {
                            let _ = processor_errors.send(error);
                            return;
                        }
                    }
                });
                sessions.insert(session.clone(), sender);
            }
            let sender = sessions
                .get(&session)
                .expect("OpenCode event processor initialized");
            sender
                .try_send(event)
                .map_err(|_| Error::Unavailable("OpenCode event consumer fell behind".into()))?;
            if deleted {
                sessions.remove(&session);
            }
        }
    }
    // Finish accepted events before reconnecting against their durable cursors.
    drop(sessions);
    while let Some(result) = processors.join_next().await {
        result.map_err(|error| Error::Unavailable(error.to_string()))?;
    }
    Ok(())
}

fn take_sse_frame(buffer: &mut Vec<u8>) -> Result<Option<String>> {
    let lf = buffer
        .windows(2)
        .position(|window| window == b"\n\n")
        .map(|at| (at, 2));
    let crlf = buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|at| (at, 4));
    let Some((boundary, delimiter)) = (match (lf, crlf) {
        (Some(left), Some(right)) => Some(if left.0 <= right.0 { left } else { right }),
        (Some(found), None) | (None, Some(found)) => Some(found),
        (None, None) => None,
    }) else {
        return Ok(None);
    };
    let bytes = buffer.drain(..boundary + delimiter).collect::<Vec<_>>();
    let frame = String::from_utf8(bytes)
        .map_err(|error| Error::Domain(format!("invalid UTF-8 in OpenCode SSE event: {error}")))?;
    Ok(Some(frame.replace("\r\n", "\n")))
}

fn report_error(error: pontia_agent_control::EventReportError) -> Error {
    match error {
        pontia_agent_control::EventReportError::InvalidFact(message) => Error::Domain(message),
        pontia_agent_control::EventReportError::Ingestion(error) => error,
    }
}
