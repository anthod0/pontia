use serde_json::Value;

use super::tool_use::PiToolUseParser;
use pontia_agent_control::client_contract::raw_transcripts::{
    ManagedToolUse, TimelineItem, ToolUseParser,
};

pub(crate) fn pi_entry_to_items(entry: &Value, start: usize) -> Vec<TimelineItem> {
    if entry.get("type").and_then(Value::as_str).is_some()
        && entry.get("id").and_then(Value::as_str).is_none()
    {
        eprintln!("pi transcript entry at byte {start} missing stable id; skipping");
        return Vec::new();
    }
    match entry.get("type").and_then(Value::as_str) {
        Some("message") => pi_message_entry_to_items(entry),
        Some("compaction") => vec![timeline_item(
            entry,
            0,
            "compaction",
            "system",
            None,
            None,
            String::new(),
            None,
        )],
        Some("model_change") => vec![timeline_item(
            entry,
            0,
            "model_change",
            "system",
            model_change_title(entry),
            None,
            model_change_title(entry).unwrap_or_default(),
            None,
        )],
        _ => Vec::new(),
    }
}

fn pi_message_entry_to_items(entry: &Value) -> Vec<TimelineItem> {
    let Some(message) = entry.get("message") else {
        return Vec::new();
    };
    match message.get("role").and_then(Value::as_str) {
        Some("user") => vec![timeline_item(
            entry,
            0,
            "user",
            "user",
            None,
            None,
            content_preview(message.get("content")),
            None,
        )],
        Some("assistant") => message
            .get("content")
            .and_then(Value::as_array)
            .map(|blocks| {
                blocks
                    .iter()
                    .enumerate()
                    .filter_map(|(block_index, block)| {
                        assistant_block_item(entry, block_index, block)
                    })
                    .collect()
            })
            .unwrap_or_default(),
        Some("toolResult") => vec![timeline_item(
            entry,
            0,
            "toolResult",
            "tool",
            message
                .get("toolName")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            Some(
                if message.get("isError").and_then(Value::as_bool) == Some(true) {
                    "error".to_string()
                } else {
                    "completed".to_string()
                },
            ),
            content_preview(message.get("content")),
            None,
        )],
        Some("bashExecution") => bash_execution_items(entry, message),
        Some("custom") => vec![timeline_item(
            entry,
            0,
            "custom",
            "system",
            message
                .get("customType")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            None,
            content_preview(message.get("content")),
            None,
        )],
        Some("branchSummary") => vec![timeline_item(
            entry,
            0,
            "branchSummary",
            "system",
            None,
            None,
            message
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            None,
        )],
        Some("compactionSummary") => vec![timeline_item(
            entry,
            0,
            "compactionSummary",
            "system",
            None,
            None,
            String::new(),
            None,
        )],
        Some(raw_kind) => vec![timeline_item(
            entry,
            0,
            raw_kind,
            "system",
            Some(raw_kind.to_string()),
            None,
            content_preview(message.get("content")),
            None,
        )],
        _ => Vec::new(),
    }
}

fn bash_execution_items(entry: &Value, message: &Value) -> Vec<TimelineItem> {
    let Some(command) = message.get("command").and_then(Value::as_str) else {
        return Vec::new();
    };
    let arguments = serde_json::json!({ "command": command });
    let mut call = timeline_item(
        entry,
        0,
        "toolCall",
        "tool",
        Some("bash".into()),
        Some("started".into()),
        arguments.to_string(),
        PiToolUseParser.parse_tool_use("bash", &arguments),
    );
    let failed =
        message["cancelled"] == true || message["exitCode"].as_i64().is_some_and(|code| code != 0);
    let mut result = timeline_item(
        entry,
        1,
        "toolResult",
        "tool",
        Some("bash".into()),
        Some(if failed { "error" } else { "completed" }.into()),
        message["output"].as_str().unwrap_or_default().into(),
        None,
    );
    let call_id = call.item_id.clone();
    for item in [&mut call, &mut result] {
        item.call_id = Some(call_id.clone());
        item.raw_kind = Some("bashExecution".into());
    }
    vec![call, result]
}

fn assistant_block_item(entry: &Value, block_index: usize, block: &Value) -> Option<TimelineItem> {
    match block.get("type").and_then(Value::as_str) {
        Some("text") => Some(timeline_item(
            entry,
            block_index,
            "text",
            "assistant",
            None,
            None,
            block
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            None,
        )),
        Some("thinking") => Some(timeline_item(
            entry,
            block_index,
            "thinking",
            "assistant",
            None,
            None,
            block
                .get("thinking")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            None,
        )),
        Some("toolCall") => Some(timeline_item(
            entry,
            block_index,
            "toolCall",
            "tool",
            block
                .get("name")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            Some("started".to_string()),
            block["arguments"].to_string(),
            managed_tool_use_from_tool_call(block),
        )),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn timeline_item(
    entry: &Value,
    block_index: usize,
    raw_kind: &str,
    role: &str,
    title: Option<String>,
    status: Option<String>,
    preview: String,
    managed_tool_use: Option<ManagedToolUse>,
) -> TimelineItem {
    let item_id = timeline_item_id(entry, block_index)
        .expect("pi_entry_to_items filters entries without stable ids before mapping");
    let kind = normalize_pi_timeline_kind(raw_kind);
    TimelineItem {
        item_id,
        kind: kind.to_string(),
        raw_kind: Some(raw_kind.to_string()),
        role: role.to_string(),
        title,
        status,
        occurred_at: entry
            .get("timestamp")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        content_preview: timeline_content_preview(kind, preview),
        call_id: pi_call_id(entry, block_index, raw_kind),
        managed_tool_use,
    }
}

fn pi_call_id(entry: &Value, block_index: usize, raw_kind: &str) -> Option<String> {
    let value = match raw_kind {
        "toolCall" => entry
            .pointer("/message/content")
            .and_then(Value::as_array)
            .and_then(|blocks| blocks.get(block_index))
            .and_then(|block| block.get("id")),
        "toolResult" => entry.pointer("/message/toolCallId"),
        _ => None,
    };
    value.and_then(Value::as_str).map(ToString::to_string)
}

fn managed_tool_use_from_tool_call(block: &Value) -> Option<ManagedToolUse> {
    let name = block.get("name").and_then(Value::as_str)?;
    let arguments = block.get("arguments").unwrap_or(&Value::Null);
    PiToolUseParser.parse_tool_use(name, arguments)
}

fn timeline_item_id(entry: &Value, block_index: usize) -> Option<String> {
    let entry_id = entry.get("id").and_then(Value::as_str)?;
    Some(format!("pi:entry:{entry_id}:block:{block_index}"))
}

fn normalize_pi_timeline_kind(raw_kind: &str) -> &str {
    match raw_kind {
        "user" => "user",
        "text" => "assistant",
        "thinking" => "thinking",
        "toolCall" => "tool_call",
        "toolResult" => "tool_result",
        "model_change" => "model_change",
        "compaction" | "compactionSummary" => "context_compaction",
        other => other,
    }
}

fn content_preview(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|block| {
                block
                    .get("text")
                    .or_else(|| block.get("thinking"))
                    .and_then(Value::as_str)
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

fn model_change_title(entry: &Value) -> Option<String> {
    let provider = entry.get("provider").and_then(Value::as_str);
    let model = entry.get("modelId").and_then(Value::as_str);
    match (provider, model) {
        (Some(provider), Some(model)) => Some(format!("{provider}/{model}")),
        (None, Some(model)) => Some(model.to_string()),
        _ => None,
    }
}

fn timeline_content_preview(kind: &str, text: String) -> String {
    match kind {
        "user" | "assistant" => text,
        _ => truncate_preview(&text),
    }
}

fn truncate_preview(text: &str) -> String {
    const MAX_CHARS: usize = 240;
    let mut chars = text.chars();
    let preview: String = chars.by_ref().take(MAX_CHARS).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

#[cfg(test)]
mod tests {
    use super::pi_entry_to_items;
    use pontia_agent_control::client_contract::raw_transcripts::ManagedToolUseInput;
    use serde_json::json;

    #[test]
    fn bash_execution_pairs_command_and_output_by_entry() {
        for (exit_code, cancelled, status) in [
            (Some(0), false, "completed"),
            (Some(2), false, "error"),
            (None, true, "error"),
        ] {
            let entry = json!({"type": "message", "id": "shell", "message": {
                "role": "bashExecution", "command": "pwd", "output": "/tmp\n",
                "exitCode": exit_code, "cancelled": cancelled
            }});
            let items = pi_entry_to_items(&entry, 0);
            let [call, result] = items.as_slice() else {
                panic!("expected call and result")
            };
            assert_eq!(call.kind, "tool_call");
            assert_eq!(call.title.as_deref(), Some("bash"));
            assert_eq!(
                call.managed_tool_use.as_ref().unwrap().input,
                ManagedToolUseInput::Bash {
                    command: "pwd".into(),
                    timeout: None
                }
            );
            assert_ne!(call.item_id, result.item_id);
            assert!(call.call_id.is_some());
            assert_eq!(call.call_id, result.call_id);
            assert_eq!(result.kind, "tool_result");
            assert_eq!(result.status.as_deref(), Some(status));
            assert_eq!(result.content_preview, "/tmp\n");
        }
    }

    #[test]
    fn edit_calls_count_array_and_single_replacements() {
        let edit = json!({"oldText": "a", "newText": ""});
        for (arguments, expected) in [
            (json!({"path":"f", "edits":[edit, edit]}), Some(2)),
            (json!({"path":"f", "oldText":"a", "newText":""}), Some(1)),
            (
                json!({"path":"f", "edits":[edit], "oldText":"b", "newText":"c"}),
                Some(2),
            ),
            (json!({"path":"f"}), None),
        ] {
            let entry = json!({"type":"message", "id":"assistant", "message":{
                "role":"assistant", "content":[{"type":"toolCall", "name":"edit", "arguments":arguments}]
            }});
            let items = pi_entry_to_items(&entry, 0);
            assert_eq!(
                items[0].managed_tool_use.as_ref().map(|tool| &tool.input),
                expected
                    .map(|edits_count| ManagedToolUseInput::Edit {
                        path: "f".into(),
                        edits_count
                    })
                    .as_ref()
            );
        }
    }
}
