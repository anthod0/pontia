use std::collections::{HashMap, HashSet};

use pontia_agent_control::client_contract::raw_transcripts::{ManagedToolUse, ManagedToolUseInput};
use pontia_core::Result;
use serde_json::Value;

use super::unavailable;

#[derive(Clone, Default)]
pub(crate) struct Message {
    pub role: &'static str,
    pub text: String,
    pub display: Option<String>,
    pub prompt: Option<usize>,
    pub(crate) tool_name: Option<String>,
    pub(crate) tool_state: crate::tool_use::ToolState,
    pub(crate) raw_input: Option<Value>,
    pub(crate) raw_result: bool,
    pub(crate) tool_batch_continues: bool,
    pub(crate) tool: Option<(String, Option<String>)>,
    pub(crate) managed_tool_use: Option<ManagedToolUse>,
}

impl Message {
    pub(crate) fn tool_id(&self) -> Option<&str> {
        self.tool.as_ref().map(|(id, _)| id.as_str())
    }

    fn native_tool_id(&self) -> Option<&str> {
        self.tool_id().filter(|_| !is_plan_message(self))
    }

    pub fn compaction_separator() -> Self {
        Self {
            role: "context_compaction",
            ..Default::default()
        }
    }
}

pub(crate) fn user_bytes(messages: &[Message]) -> usize {
    messages
        .iter()
        .filter(|message| message.role == "user")
        .map(|message| message.text.len())
        .sum()
}

pub(crate) fn append(messages: &mut Vec<Message>, role: &'static str, text: &str) {
    if let Some(last) = messages.last_mut().filter(|last| last.role == role) {
        last.text.push_str(text);
    } else {
        messages.push(Message {
            role,
            text: text.into(),
            ..Default::default()
        });
    }
}

// Cursors measure UTF-8 bytes in the native user-text stream, not chunks or
// guessed rounds. Rechunking and prompts with no Agent output preserve offsets.
pub(crate) fn collect(
    messages: &mut Vec<Message>,
    update: &Value,
    protocol: Option<&crate::InterjectionProtocol>,
) -> Result<()> {
    if matches!(
        update["sessionUpdate"].as_str(),
        Some("tool_call" | "tool_call_update")
    ) {
        collect_tool(messages, update);
        return Ok(());
    }
    if update["sessionUpdate"] == "plan" {
        collect_plan(messages, update);
        return Ok(());
    }
    let role = match update["sessionUpdate"].as_str() {
        Some("user_message_chunk") => "user",
        Some("agent_message_chunk") => "assistant",
        Some("agent_thought_chunk") => "thinking",
        _ => return Ok(()),
    };
    if update.pointer("/content/type").and_then(Value::as_str) != Some("text") {
        return Ok(());
    }
    let text = update
        .pointer("/content/text")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?;
    if role == "assistant" && messages.is_empty() {
        return Err(unavailable());
    }
    if let Some(protocol) = protocol.filter(|_| role == "user") {
        let prompt = update
            .pointer(protocol.prompt_index)
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let interjection = update.pointer(protocol.interjection_marker) == Some(&Value::Bool(true));
        if interjection || prompt.is_some() {
            messages.push(Message {
                role,
                text: text.into(),
                prompt,
                display: interjection
                    .then(|| {
                        update
                            .pointer(protocol.display_text)?
                            .as_str()
                            .map(str::to_owned)
                    })
                    .flatten(),
                ..Default::default()
            });
            return Ok(());
        }
    }
    append(messages, role, text);
    Ok(())
}

fn collect_tool(messages: &mut Vec<Message>, update: &Value) {
    let Some(id) = update["toolCallId"].as_str() else {
        return;
    };
    move_plan_from_call_id(messages, id);
    let matches_id = |message: &Message| message.native_tool_id() == Some(id);
    let status = update["status"]
        .as_str()
        .map(|s| if s == "failed" { "error" } else { s });
    let title = update["title"].as_str();
    let name = update["name"].as_str().or(title);
    let index = messages
        .iter()
        .rposition(|m| m.role == "tool_call" && matches_id(m));
    let mut merged_status = status.map(str::to_owned);
    let call = if let Some(index) = index {
        Some(&mut messages[index])
    } else if let Some(name) = name {
        messages.push(Message {
            role: "tool_call",
            text: title.unwrap_or(name).into(),
            tool: Some((id.into(), None)),
            ..Default::default()
        });
        messages.last_mut()
    } else {
        None
    };
    if let Some(call) = call {
        if let Some(title) = title {
            call.text = title.into();
        }
        if let Some((_, current)) = &mut call.tool {
            if merged_status.is_some() && !matches!(current.as_deref(), Some("completed" | "error"))
            {
                current.clone_from(&merged_status);
            }
            merged_status.clone_from(current);
        }
        if let Some(input) = update.get("rawInput") {
            call.raw_input = Some(input.clone());
        }
        if name.is_some() {
            call.tool_name = update["name"].as_str().map(str::to_owned);
        }
        call.managed_tool_use = call.tool_state.apply_update(
            call.tool_name.as_deref().unwrap_or(&call.text),
            update,
            call.raw_input.as_ref().unwrap_or(&Value::Null),
            call.managed_tool_use.as_ref(),
        );
    }
    let result = messages
        .iter_mut()
        .rev()
        .find(|m| m.role == "tool_result" && matches_id(m));
    let terminal = status.filter(|status| matches!(*status, "completed" | "error"));
    let result_status = merged_status.filter(|s| matches!(s.as_str(), "completed" | "error"));
    let raw = update.get("rawOutput");
    let preview = match raw {
        Some(value) => {
            Some(crate::tool_use::result_text(value).unwrap_or_else(|| value.to_string()))
        }
        None if terminal.is_some() => {
            crate::live_output::tool_text(update).filter(|text| !text.is_empty())
        }
        None => None,
    };
    if let Some(result) = result {
        if let Some((_, current)) = &mut result.tool
            && current.is_none()
        {
            *current = result_status;
        }
        if let Some(preview) = preview
            && (raw.is_some() || !result.raw_result)
        {
            result.text = preview;
            result.raw_result = raw.is_some();
        }
    } else if let Some(preview) = preview {
        messages.push(Message {
            role: "tool_result",
            text: preview,
            tool: Some((id.into(), result_status)),
            raw_result: raw.is_some(),
            ..Default::default()
        });
    }
}

fn collect_plan(messages: &mut Vec<Message>, update: &Value) {
    if let Some(plan) = messages
        .iter_mut()
        .rev()
        .take_while(|message| message.role != "user")
        .find(|message| is_plan_message(message))
    {
        plan.managed_tool_use = Some(crate::live_output::plan_tool_use(update));
        return;
    }
    messages.push(Message {
        role: "tool_call",
        text: crate::live_output::PLAN_TOOL_NAME.into(),
        tool: Some((available_plan_call_id(messages, None, None), None)),
        managed_tool_use: Some(crate::live_output::plan_tool_use(update)),
        ..Default::default()
    });
}

fn is_plan_message(message: &Message) -> bool {
    matches!(
        message.managed_tool_use.as_ref().map(|tool| &tool.input),
        Some(ManagedToolUseInput::Plan { .. })
    )
}

fn move_plan_from_call_id(messages: &mut [Message], native_call_id: &str) {
    let Some(index) = messages.iter().position(|message| {
        is_plan_message(message)
            && message
                .tool
                .as_ref()
                .is_some_and(|(id, _)| id == native_call_id)
    }) else {
        return;
    };
    let replacement = available_plan_call_id(messages, Some(index), Some(native_call_id));
    messages[index].tool.as_mut().unwrap().0 = replacement;
}

fn available_plan_call_id(
    messages: &[Message],
    excluded: Option<usize>,
    reserved: Option<&str>,
) -> String {
    for ordinal in 0_u64.. {
        let candidate = if ordinal == 0 {
            "acp-plan".into()
        } else {
            format!("acp-plan-{ordinal}")
        };
        if reserved != Some(candidate.as_str())
            && !messages.iter().enumerate().any(|(index, message)| {
                Some(index) != excluded
                    && message
                        .tool
                        .as_ref()
                        .is_some_and(|(id, _)| id == &candidate)
            })
        {
            return candidate;
        }
    }
    unreachable!()
}

#[derive(Default)]
pub(crate) struct Replay {
    pub messages: Vec<Message>,
    pub checkpoints: Vec<crate::compaction::Checkpoint>,
    notes: Option<Box<dyn crate::vendor::SteeringNotes>>,
}

impl Replay {
    pub fn update(
        &mut self,
        agent: &crate::capabilities::AgentBounds,
        update: &Value,
    ) -> Result<()> {
        if agent.separator(update, true) {
            self.messages.push(Message::compaction_separator());
        }
        if let Some(steering) = agent.vendor.steering
            && self
                .notes
                .get_or_insert_with(steering.notes)
                .replay_input(&mut self.messages, update)
        {
            return Ok(());
        }
        collect(&mut self.messages, update, agent.interjection)
    }

    pub fn checkpoint(&mut self, c: &crate::vendor::ReplayCheckpoint, params: &Value) {
        if let Some((id, created_at)) = (c.parse)(params) {
            self.checkpoints.push(crate::compaction::Checkpoint {
                offset: user_bytes(&self.messages),
                id,
                created_at,
            });
        }
    }

    pub fn finish(&mut self, prefix: Option<&str>) {
        if let Some(notes) = &mut self.notes {
            for message in self.messages.iter_mut().filter(|m| m.role == "assistant") {
                notes.strip_complete(&mut message.text);
            }
        }
        if let Some(prefix) = prefix {
            crate::instructions::strip_replayed_prefixes(&mut self.messages, prefix);
        }
    }
}

// Moving a tool can split or join text chunks on either side of a replay.
pub(crate) fn without_tools(messages: &[Message]) -> Vec<Message> {
    let mut view = Vec::new();
    for message in messages.iter().filter(|m| m.tool.is_none()) {
        if matches!(message.role, "assistant" | "user" | "thinking") {
            append(&mut view, message.role, &message.text);
        } else {
            view.push(message.clone());
        }
    }
    view
}

// session/load may pair each result with its call. Only align overlapping
// calls in the observed history, leaving the native rendering order intact.
pub(crate) fn align_tools<'a>(
    history: &[Message],
    replay: &'a mut [Message],
) -> Vec<&'a mut Message> {
    let mut aligned: Vec<_> = replay.iter_mut().collect();
    let mut start = 0;
    let mut pending = HashSet::new();
    for (index, message) in history.iter().take(aligned.len()).enumerate() {
        let Some(id) = message.native_tool_id() else {
            pending.clear();
            start = index + 1;
            continue;
        };
        if message.role == "tool_call" {
            pending.insert(id);
        } else {
            pending.remove(id);
        }
        // A paired replay no longer shows the original overlap. Carry the
        // observed batch boundaries forward for subsequent loads.
        if (message.tool_batch_continues || !pending.is_empty())
            && history
                .get(index + 1)
                .and_then(Message::native_tool_id)
                .is_some()
        {
            aligned[index].tool_batch_continues = true;
            continue;
        }
        let batch = &mut aligned[start..=index];
        if batch.len() > 1 && batch.iter().all(|m| m.native_tool_id().is_some()) {
            let positions: HashMap<_, _> = history[start..=index]
                .iter()
                .enumerate()
                .map(|(i, m)| ((m.tool_id(), m.role), i))
                .collect();
            batch.sort_unstable_by_key(|m| positions.get(&(m.tool_id(), m.role)).copied());
        }
        start = index + 1;
    }
    aligned
}
