use super::{cursor::advance_cursor, report_error};
use crate::{
    api,
    failure::failure_info,
    live_output,
    shared::{Execution, Shared},
};
use pontia_agent_control::{
    EventIngestService, PontiaEvent, PontiaEventSource, PontiaEventType, ReportedFact,
    turns::NativeTurnObservation,
};
use pontia_core::{Result, domain::EventType};
use serde_json::{Value, json};
use std::sync::Arc;

pub(super) async fn delivered(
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
pub(super) async fn terminal(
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
    let execution = shared.executions.lock().await.get(native).cloned();
    let failed = kind == "session.execution.failed";
    let report_key = format!("opencode:{native}:{}", seq.unwrap_or(0));
    shared
        .tool_names
        .lock()
        .await
        .retain(|(session, _), _| session != native);
    let Some(execution) = execution.filter(|execution| execution.input_delivered) else {
        // A reconnect can replay a terminal fact committed just before the cursor advanced.
        if failed
            && events
                .store()
                .queries()
                .find_by_report_key(session, EventType::TurnFailed, &report_key)
                .await?
                .is_none()
        {
            report_session_error(events, session, &data["error"], seq).await?;
        }
        shared.executions.lock().await.remove(native);
        return Ok(());
    };
    let terminal = match kind {
        "session.execution.succeeded" => EventType::TurnCompleted,
        "session.execution.failed" => EventType::TurnFailed,
        _ => EventType::TurnInterrupted,
    };
    let messages = match client.messages(native).await {
        Ok(messages) => messages,
        Err(error) if failed => {
            tracing::warn!(native, %error, "OpenCode failed turn history unavailable");
            Vec::new()
        }
        Err(error) => return Err(error),
    };
    let output = last_assistant_text(&messages);
    let history_anchor = execution
        .input_message_id
        .as_deref()
        .and_then(|input| terminal_history_anchor(&messages, input));
    let failure = if failed {
        json!(failure_info(&data["error"]))
    } else {
        json!({"message":data["reason"].as_str()})
    };
    if let Some(output) = output {
        events
            .report_fact(ReportedFact {
                session_id: session.into(),
                turn_id: execution.turn_id.clone(),
                report_key: Some(report_key.clone()),
                fact_type: EventType::TurnOutput,
                data: json!({
                    "native_turn_id":execution.native_turn_id,
                    "output":{"summary":output},
                }),
            })
            .await
            .map_err(report_error)?;
    }
    events
        .report_fact(ReportedFact {
            session_id: session.into(),
            turn_id: execution.turn_id,
            report_key: Some(report_key),
            fact_type: terminal,
            data: json!({
                "native_turn_id":execution.native_turn_id,
                "opencode_history_anchor":history_anchor,
                "native_completed_at":event["created"],
                "observation":"opencode",
                "failure":failure,
            }),
        })
        .await
        .map_err(report_error)?;
    shared.executions.lock().await.remove(native);
    Ok(())
}

pub(super) async fn report_session_error(
    events: &EventIngestService,
    session: &str,
    error: &Value,
    seq: Option<u64>,
) -> Result<()> {
    if let Some(seq) = seq
        && events
            .store()
            .queries()
            .latest_event(session, EventType::SessionError)
            .await?
            .is_some_and(|payload| payload["opencode_log_seq"].as_u64() == Some(seq))
    {
        return Ok(());
    }
    events
        .ingest_pontia_event(PontiaEvent::new(
            session,
            None,
            PontiaEventSource::SystemMonitor,
            "opencode",
            PontiaEventType::SessionError,
            json!({"failure":failure_info(error), "opencode_log_seq":seq}),
        ))
        .await?;
    Ok(())
}

pub(super) async fn rehydrate_execution(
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
