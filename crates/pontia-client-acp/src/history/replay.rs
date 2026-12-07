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
    pub(crate) shell: bool,
    pub(crate) command_input: Option<ManagedToolUseInput>,
    pub(crate) raw_result: bool,
    pub(crate) tool: Option<(String, Option<String>)>,
    pub(crate) managed_tool_use: Option<ManagedToolUse>,
}

impl Message {
    pub fn kiro_checkpoint() -> Self {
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
    let matches_id = |message: &Message| {
        !is_plan_message(message) && message.tool.as_ref().is_some_and(|(call, _)| call == id)
    };
    let status = update["status"].as_str();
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
    let mut bash = false;
    if let Some(call) = call {
        if let Some(title) = title {
            call.text = title.into();
        }
        if let Some((_, current)) = &mut call.tool {
            if merged_status.is_some()
                && !matches!(current.as_deref(), Some("completed" | "failed"))
            {
                current.clone_from(&merged_status);
            }
            merged_status.clone_from(current);
        }
        call.shell |= crate::tool_use::is_shell(update);
        if let Some(input) = update.get("rawInput") {
            call.command_input = crate::tool_use::command_input(input);
        }
        if name.is_some() {
            call.tool_name = update["name"].as_str().map(str::to_owned);
        }
        call.managed_tool_use = crate::tool_use::from_update(
            call.tool_name.as_deref().unwrap_or(&call.text),
            update,
            call.shell,
            call.command_input.clone(),
            call.managed_tool_use.as_ref(),
        );
        bash = matches!(
            call.managed_tool_use.as_ref().map(|tool| &tool.input),
            Some(ManagedToolUseInput::Bash { .. })
        );
    }
    let result = messages
        .iter_mut()
        .rev()
        .find(|m| m.role == "tool_result" && matches_id(m));
    let terminal = status.filter(|status| matches!(*status, "completed" | "failed"));
    let result_status = match merged_status.as_deref() {
        Some("failed") if bash => Some("error".into()),
        Some("completed" | "failed") => merged_status,
        _ => None,
    };
    let raw = update.get("rawOutput");
    let preview = match raw {
        Some(value) => Some(
            value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string()),
        ),
        None if terminal.is_some() => {
            crate::live_output::tool_text(update).filter(|text| !text.is_empty())
        }
        None => None,
    };
    if let Some(result) = result {
        if let Some((_, current)) = &mut result.tool
            && (current.is_none() || current.as_deref() == Some("failed") && bash)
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
    notes: crate::kiro::Notes,
}

impl Replay {
    pub fn update(
        &mut self,
        agent: &crate::capabilities::AgentBounds,
        update: &Value,
    ) -> Result<()> {
        if agent.compaction == Some(crate::CompactionProtocol::Kiro)
            && let Some(info) = crate::kiro::info(update)
            && info["kind"] == "summarization_separator"
            && info["replay"] == true
        {
            self.messages.push(Message::kiro_checkpoint());
        }
        if agent.kiro && self.notes.replay_input(&mut self.messages, update) {
            return Ok(());
        }
        collect(&mut self.messages, update, agent.interjection)
    }

    pub fn checkpoint(&mut self, params: &Value) {
        let update = &params["update"];
        if params["_meta"]["isReplay"] == true
            && update["sessionUpdate"] == "compaction_checkpoint"
            && let (Some(id), Some(created_at)) = (
                update["checkpoint_id"].as_str(),
                update["created_at"].as_str(),
            )
        {
            self.checkpoints.push(crate::compaction::Checkpoint {
                offset: user_bytes(&self.messages),
                id: id.into(),
                created_at: created_at.into(),
            });
        }
    }

    pub fn finish(&mut self, prefix: Option<&str>) {
        for message in self.messages.iter_mut().filter(|m| m.role == "assistant") {
            self.notes.strip_complete(&mut message.text);
        }
        if let Some(prefix) = prefix {
            crate::instructions::strip_replayed_prefixes(&mut self.messages, prefix);
        }
    }
}
