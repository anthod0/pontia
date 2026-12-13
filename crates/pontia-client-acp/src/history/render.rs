use pontia_agent_control::client_contract::raw_transcripts::{TimelineItem, TurnTimelineItem};
use pontia_core::Result;

use super::{Message, unavailable};

pub(super) fn render(
    messages: &[Message],
    start: usize,
    end: usize,
    turn: Option<&str>,
    last_page_turn: Option<bool>,
) -> Result<Vec<TurnTimelineItem>> {
    let mut position = 0;
    let mut items = Vec::new();
    let has_steps = messages
        .iter()
        .any(|message| message.tool.is_some() || message.role == "thinking");
    for (order, message) in messages.iter().enumerate() {
        let offset = position;
        if message.role == "context_compaction" {
            // A separator followed by assistant output is inside the Turn. One
            // between Turns belongs on the following page, like a replay checkpoint.
            let within_turn = messages[order + 1..]
                .iter()
                .find(|m| m.role != "context_compaction")
                .is_some_and(|next| matches!(next.role, "assistant" | "tool_call" | "tool_result"));
            if let Some(last) = last_page_turn
                && if within_turn {
                    start < offset && offset <= end
                } else {
                    start <= offset && (offset < end || last && offset == end)
                }
            {
                items.push(TurnTimelineItem {
                    turn_id: None,
                    item: TimelineItem {
                        item_id: format!("acp:{offset:020}:assistant:{order:020}"),
                        kind: message.role.into(),
                        role: "system".into(),
                        raw_kind: Some("summarization_separator".into()),
                        status: Some("completed".into()),
                        occurred_at: None,
                        content_preview: String::new(),
                        title: None,
                        call_id: None,
                        managed_tool_use: None,
                    },
                });
            }
            continue;
        }
        let text = if message.role == "user" {
            position += message.text.len();
            let from = start.max(offset).min(position) - offset;
            let to = end.min(position).max(offset) - offset;
            if from >= to {
                continue;
            }
            if from == 0 && to == message.text.len() {
                message.display.as_deref().unwrap_or(&message.text)
            } else {
                message.text.get(from..to).ok_or_else(unavailable)?
            }
        } else {
            if position <= start || position > end {
                continue;
            }
            &message.text
        };
        if text.is_empty() && message.role != "tool_result" {
            continue;
        }
        items.push(TurnTimelineItem {
            turn_id: turn.map(str::to_owned),
            item: TimelineItem {
                // Timeline consumers use item IDs as ordering keys when ACP
                // provides no timestamp. Preserve numeric native order lexically.
                item_id: if message.role != "user"
                    && (has_steps || order > 0 && messages[order - 1].role == "context_compaction")
                {
                    format!("acp:{:020}:assistant:{order:020}", start.max(offset))
                } else {
                    format!("acp:{:020}:{}", start.max(offset), message.role)
                },
                kind: message.role.into(),
                raw_kind: None,
                role: match message.role {
                    "tool_result" => "tool",
                    "thinking" => "assistant",
                    role => role,
                }
                .into(),
                title: (message.role == "tool_call").then(|| message.text.clone()),
                status: message.tool.as_ref().and_then(|(_, status)| status.clone()),
                occurred_at: None,
                content_preview: match &message.raw_input {
                    Some(serde_json::Value::String(input)) => input.clone(),
                    Some(input) => format!("{input:#}"),
                    None => text.into(),
                },
                call_id: message.tool.as_ref().map(|(id, _)| id.clone()),
                managed_tool_use: message.managed_tool_use.clone(),
            },
        });
    }
    Ok(items)
}
