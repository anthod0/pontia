use super::{
    cursor::advance_cursor,
    execution::{delivered, report_session_error, terminal},
    report_error,
};
use crate::{
    adoption, api, live_output,
    shared::{ActiveCompaction, Execution, Shared},
};
use pontia_agent_control::{EventIngestService, ReportedFact};
use pontia_core::{Error, Result, domain::EventType};
use serde_json::{Value, json};
use std::sync::Arc;

pub(super) async fn process_event(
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
                        adoption::resume_terminal_session(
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
        "error" | "session.error" => {
            let error = data.get("error").unwrap_or(data);
            if let Some(native) = native {
                if let Some(binding) = events
                    .store()
                    .bindings()
                    .binding_for_client_session("opencode", native)
                    .await?
                {
                    report_session_error(events, &binding.session_id, error, seq).await?;
                }
            } else {
                return Err(Error::Unavailable(
                    crate::failure::failure_info(error).summary,
                ));
            }
        }
        "session.step.failed" | "session.retry.scheduled" => {
            let failure = crate::failure::failure_info(&data["error"]);
            tracing::warn!(
                kind,
                native,
                code = failure.code,
                message = failure.summary,
                "OpenCode execution diagnostic"
            );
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
