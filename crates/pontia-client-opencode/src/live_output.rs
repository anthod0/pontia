use crate::shared::Shared;
use pontia_agent_control::{
    EventIngestService, LiveOutputBatch, LiveOutputIdentity, LiveOutputItem, LiveOutputProducer,
    LiveOutputPublishOutcome, LiveOutputSnapshotReplacement, LiveOutputSource, LiveOutputUpdate,
    LiveReasoningBound, LiveToolOutcome, LiveToolPhase, LiveToolResult, LiveToolStatus,
};
use pontia_core::{Error, Result};
use serde_json::Value;
use std::sync::Arc;

pub(crate) async fn publish_event(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    session: &str,
    native: &str,
    kind: &str,
    data: &Value,
) -> Result<()> {
    if kind == "session.tool.input.started" {
        let (Some(call_id), Some(name)) = (data["id"].as_str(), data["name"].as_str()) else {
            return Err(invalidated());
        };
        shared
            .tool_names
            .lock()
            .await
            .insert((native.into(), call_id.into()), name.into());
        return Ok(());
    }
    if matches!(
        kind,
        "session.tool.input.delta" | "session.tool.input.ended"
    ) {
        return Ok(());
    }
    let Some(producer) = producer(shared, session, native).await else {
        return Ok(());
    };
    let Some(output) = events.live_output() else {
        return Err(invalidated());
    };
    ensure_stream(&output, &producer).await?;
    match kind {
        "session.text.started" => {
            start_item(&output, producer, text_id("text", data)?, false).await
        }
        "session.text.delta" => {
            let delta = string(data, "delta")?;
            if delta.is_empty() {
                return Ok(());
            }
            publish_updates(
                &output,
                producer,
                vec![LiveOutputUpdate::AssistantTextDelta {
                    item_id: text_id("text", data)?,
                    delta: delta.into(),
                }],
            )
            .await
        }
        "session.text.ended" => {
            replace_text(&output, producer, text_id("text", data)?, data, false).await
        }
        "session.reasoning.started" => {
            start_item(&output, producer, text_id("reasoning", data)?, true).await
        }
        "session.reasoning.delta" => {
            let delta = string(data, "delta")?;
            if delta.is_empty() {
                return Ok(());
            }
            publish_reasoning(&output, producer, text_id("reasoning", data)?, delta).await
        }
        "session.reasoning.ended" => {
            replace_text(&output, producer, text_id("reasoning", data)?, data, true).await
        }
        "session.tool.called" => {
            let call_id = string(data, "id")?;
            let snapshot = snapshot(&output, &producer)?;
            if snapshot.items.iter().any(
                |item| matches!(item, LiveOutputItem::ToolCall { call_id: id, .. } if id == call_id),
            ) {
                return Ok(());
            }
            let name = shared
                .tool_names
                .lock()
                .await
                .get(&(native.into(), call_id.into()))
                .cloned()
                .ok_or_else(invalidated)?;
            let arguments = Value::Object(
                data["input"]
                    .as_object()
                    .cloned()
                    .ok_or_else(|| Error::Domain("OpenCode tool call has invalid input".into()))?,
            );
            publish_updates(
                &output,
                producer,
                vec![
                    LiveOutputUpdate::ToolCall {
                        item_id: format!("tool:{call_id}"),
                        call_id: call_id.into(),
                        tool_name: name.clone(),
                        managed_tool_use: crate::tool_use::from_call(&name, &arguments),
                        arguments,
                    },
                    LiveOutputUpdate::ToolStatusUpdated {
                        call_id: call_id.into(),
                        status: LiveToolStatus {
                            phase: LiveToolPhase::Running,
                            outcome: None,
                        },
                    },
                ],
            )
            .await
        }
        "session.tool.progress" => {
            publish_updates(
                &output,
                producer,
                vec![LiveOutputUpdate::ToolStatusUpdated {
                    call_id: string(data, "id")?.into(),
                    status: LiveToolStatus {
                        phase: LiveToolPhase::Running,
                        outcome: None,
                    },
                }],
            )
            .await
        }
        "session.tool.success" | "session.tool.failed" => {
            let call_id = string(data, "id")?;
            let failed = kind == "session.tool.failed";
            let result = LiveToolResult {
                content: tool_content(data, !failed)?,
                error: if failed {
                    Some(
                        data.get("error")
                            .filter(|error| !error.is_null())
                            .cloned()
                            .ok_or_else(|| {
                                Error::Domain("OpenCode tool failure has no error".into())
                            })?,
                    )
                } else {
                    None
                },
                truncated: false,
            };
            publish_updates(
                &output,
                producer,
                vec![
                    LiveOutputUpdate::ToolStatusUpdated {
                        call_id: call_id.into(),
                        status: LiveToolStatus {
                            phase: LiveToolPhase::Ended,
                            outcome: Some(if failed {
                                LiveToolOutcome::Failed
                            } else {
                                LiveToolOutcome::Succeeded
                            }),
                        },
                    },
                    LiveOutputUpdate::ToolResult {
                        call_id: call_id.into(),
                        result,
                    },
                ],
            )
            .await
        }
        _ => Ok(()),
    }
}

pub(crate) async fn publish_user_input(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    session: &str,
    native: &str,
    message: &str,
    text: &str,
) -> Result<()> {
    let Some(producer) = producer(shared, session, native).await else {
        return Ok(());
    };
    let Some(output) = events.live_output() else {
        return Err(invalidated());
    };
    ensure_stream(&output, &producer).await?;
    let item_id = format!("input:{message}");
    if snapshot(&output, &producer)?
        .items
        .iter()
        .any(|item| item.item_id() == item_id)
    {
        return Ok(());
    }
    publish_updates(
        &output,
        producer,
        vec![LiveOutputUpdate::UserInput {
            item_id,
            text: text.into(),
        }],
    )
    .await
}

async fn producer(shared: &Arc<Shared>, session: &str, native: &str) -> Option<LiveOutputProducer> {
    let execution = shared.executions.lock().await.get(native).cloned()?;
    Some(LiveOutputProducer {
        identity: LiveOutputIdentity {
            session_id: session.into(),
            turn_id: execution.turn_id?,
            stream_id: execution.stream_id,
        },
        source: LiveOutputSource::SharedBackend,
    })
}

async fn ensure_stream(
    output: &pontia_agent_control::LiveOutputService,
    producer: &LiveOutputProducer,
) -> Result<()> {
    if output
        .snapshot(&producer.identity.session_id, &producer.identity.turn_id)
        .is_none()
    {
        accept(
            output
                .replace_snapshot(LiveOutputSnapshotReplacement {
                    producer: producer.clone(),
                    sequence: 1,
                    items: vec![],
                })
                .await?,
        )?;
    }
    Ok(())
}

async fn publish_reasoning(
    output: &pontia_agent_control::LiveOutputService,
    producer: LiveOutputProducer,
    item_id: String,
    delta: &str,
) -> Result<()> {
    let snapshot = snapshot(output, &producer)?;
    match (LiveOutputUpdate::ReasoningDelta {
        item_id,
        delta: delta.into(),
        truncated: false,
    })
    .bound_reasoning(&snapshot.items)
    {
        LiveReasoningBound::Update(update) => publish_updates(output, producer, vec![update]).await,
        LiveReasoningBound::Snapshot(items) => {
            replace_snapshot(output, producer, snapshot.sequence + 1, items).await
        }
        LiveReasoningBound::Drop => Ok(()),
    }
}

async fn start_item(
    output: &pontia_agent_control::LiveOutputService,
    producer: LiveOutputProducer,
    item_id: String,
    reasoning: bool,
) -> Result<()> {
    let snapshot = snapshot(output, &producer)?;
    if snapshot.items.iter().any(|item| item.item_id() == item_id) {
        return Ok(());
    }
    let mut items = snapshot.items;
    items.push(if reasoning {
        LiveOutputItem::Reasoning {
            item_id,
            text: String::new(),
            truncated: false,
        }
    } else {
        LiveOutputItem::AssistantText {
            item_id,
            text: String::new(),
        }
    });
    replace_snapshot(output, producer, snapshot.sequence + 1, items).await
}

async fn publish_updates(
    output: &pontia_agent_control::LiveOutputService,
    producer: LiveOutputProducer,
    updates: Vec<LiveOutputUpdate>,
) -> Result<()> {
    let snapshot = snapshot(output, &producer)?;
    let updates = updates
        .into_iter()
        .map(|update| update.bound_tool_content(&snapshot.items))
        .collect();
    accept(
        output
            .publish_batch(LiveOutputBatch {
                producer,
                first_sequence: snapshot.sequence + 1,
                updates,
            })
            .await?,
    )
}

async fn replace_text(
    output: &pontia_agent_control::LiveOutputService,
    producer: LiveOutputProducer,
    item_id: String,
    data: &Value,
    reasoning: bool,
) -> Result<()> {
    let snapshot = snapshot(output, &producer)?;
    let mut items = snapshot.items;
    items.retain(|item| item.item_id() != item_id);
    if reasoning {
        match (LiveOutputUpdate::ReasoningDelta {
            item_id,
            delta: string(data, "text")?.into(),
            truncated: false,
        })
        .bound_reasoning(&items)
        {
            LiveReasoningBound::Update(update) => {
                let LiveOutputUpdate::ReasoningDelta {
                    item_id,
                    delta,
                    truncated,
                } = update
                else {
                    unreachable!()
                };
                items.push(LiveOutputItem::Reasoning {
                    item_id,
                    text: delta,
                    truncated,
                });
            }
            LiveReasoningBound::Snapshot(replacement) => items = replacement,
            LiveReasoningBound::Drop => {}
        }
    } else {
        items.push(LiveOutputItem::AssistantText {
            item_id,
            text: string(data, "text")?.into(),
        });
    }
    replace_snapshot(output, producer, snapshot.sequence + 1, items).await
}

async fn replace_snapshot(
    output: &pontia_agent_control::LiveOutputService,
    producer: LiveOutputProducer,
    sequence: u64,
    items: Vec<LiveOutputItem>,
) -> Result<()> {
    accept(
        output
            .replace_snapshot(LiveOutputSnapshotReplacement {
                producer,
                sequence,
                items,
            })
            .await?,
    )
}

fn snapshot(
    output: &pontia_agent_control::LiveOutputService,
    producer: &LiveOutputProducer,
) -> Result<pontia_agent_control::LiveOutputSnapshot> {
    output
        .snapshot(&producer.identity.session_id, &producer.identity.turn_id)
        .filter(|snapshot| snapshot.identity == producer.identity)
        .ok_or_else(invalidated)
}

fn tool_content(data: &Value, required: bool) -> Result<Option<Value>> {
    match data.get("content") {
        Some(Value::Array(parts)) if !parts.is_empty() => {
            Ok(Some(Value::String(crate::history::content_text(parts))))
        }
        None if !required => Ok(None),
        _ => Err(Error::Domain(
            "OpenCode tool result has invalid content".into(),
        )),
    }
}

fn text_id(prefix: &str, data: &Value) -> Result<String> {
    Ok(format!(
        "{prefix}:{}:{}",
        string(data, "assistantMessageID")?,
        data["ordinal"].as_u64().ok_or_else(invalidated)?
    ))
}

fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key].as_str().ok_or_else(invalidated)
}

fn accept(outcome: LiveOutputPublishOutcome) -> Result<()> {
    match outcome {
        LiveOutputPublishOutcome::Accepted { .. } => Ok(()),
        LiveOutputPublishOutcome::SnapshotRequired { .. } => Err(invalidated()),
    }
}

fn invalidated() -> Error {
    Error::Unavailable("OpenCode live output is unavailable".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extracts_mixed_tool_content_in_order() {
        let result = json!({"content": ["first", {"text": "second"}, {"type": "file"}]});
        assert_eq!(
            tool_content(&result, true).unwrap(),
            Some(json!("first\nsecond\n{\"type\":\"file\"}"))
        );
    }

    #[test]
    fn missing_content_is_optional_only_for_failed_tools() {
        let result = json!({"error": {"message": "exit 1"}});
        assert_eq!(tool_content(&result, false).unwrap(), None);
        assert!(tool_content(&result, true).is_err());
    }
}
