pub(crate) mod native;

use pontia_agent_control::client_contract::raw_transcripts::{
    ManagedFileChange, ManagedFileOperation, ManagedToolUse, ManagedToolUseInput, TimelineItem,
};
use serde_json::{Value, json};

pub(crate) fn from_call(name: &str, arguments: &Value) -> Option<ManagedToolUse> {
    let input = match name {
        "commandExecution" | "CommandExecution" | "exec_command_end" | "local_shell_call"
        | "shell_command" | "shell" | "exec_command" | "exec" | "command" => {
            ManagedToolUseInput::Bash {
                command: shell_command(arguments.get("command").or_else(|| arguments.get("cmd"))?)?,
                timeout: None,
            }
        }
        "webSearch" | "web_search" | "WebSearch" | "web_search_call" => {
            let action = &arguments["action"];
            if action["type"].as_str().is_some_and(|kind| kind != "search") {
                return None;
            }
            let queries = action["queries"].as_array().map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|query| !query.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
            });
            let query = queries.filter(|value| !value.is_empty()).or_else(|| {
                [&action["query"], &arguments["query"]]
                    .into_iter()
                    .filter_map(Value::as_str)
                    .find(|query| !query.trim().is_empty())
                    .map(str::to_owned)
            })?;
            ManagedToolUseInput::WebSearch { query }
        }
        "fileChange" => {
            let changes = arguments["changes"]
                .as_array()?
                .iter()
                .map(|change| {
                    Some(ManagedFileChange {
                        path: change["path"].as_str()?.into(),
                        operation: match change["kind"]["type"].as_str()? {
                            "add" => ManagedFileOperation::Add,
                            "update" => ManagedFileOperation::Update,
                            "delete" => ManagedFileOperation::Delete,
                            _ => return None,
                        },
                        move_path: change["kind"]["move_path"].as_str().map(str::to_owned),
                        diff: change["diff"].as_str()?.into(),
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            if changes.is_empty() {
                return None;
            }
            ManagedToolUseInput::FileChanges { changes }
        }
        _ => return None,
    };
    Some(ManagedToolUse {
        tool_name: name.into(),
        input,
    })
}

pub(crate) fn from_response_call(name: &str, payload: &Value) -> Option<ManagedToolUse> {
    let input = payload.get("arguments").or_else(|| payload.get("input"))?;
    let Some(text) = input.as_str() else {
        return from_call(name, input);
    };
    if let Ok(arguments @ Value::Object(_)) = serde_json::from_str(text) {
        return from_call(name, &arguments);
    }
    // The custom exec tool accepts JavaScript. Its nested shell executions have
    // separate native CommandExecution records.
    if payload["type"] == "custom_tool_call"
        && matches!(name, "shell" | "shell_command" | "exec_command" | "command")
    {
        return from_call(name, &json!({"command": text}));
    }
    None
}

fn from_native(item: &Value) -> Option<ManagedToolUse> {
    let name = item["type"].as_str()?;
    let mut tool_use = match name {
        "commandExecution" | "CommandExecution" | "exec_command_end" | "fileChange" => {
            from_call(name, item)?
        }
        "webSearch" | "WebSearch" | "web_search" | "web_search_call" => {
            return from_call("webSearch", item);
        }
        "dynamicToolCall" if item["namespace"].as_str().is_none_or(str::is_empty) => {
            let tool = from_call(item["tool"].as_str()?, &item["arguments"])?;
            return matches!(tool.input, ManagedToolUseInput::Bash { .. }).then_some(tool);
        }
        "FileChange" | "patch_apply_end" => {
            let changes = item["changes"]
                .as_object()?
                .iter()
                .map(|(path, change)| {
                    let diff = match change["type"].as_str()? {
                        "add" | "delete" => change["content"].as_str()?,
                        "update" => change["unified_diff"].as_str()?,
                        _ => return None,
                    };
                    Some(json!({
                        "path":path,
                        "kind":{"type":change["type"],"move_path":change["move_path"]},
                        "diff":diff,
                    }))
                })
                .collect::<Option<Vec<_>>>()?;
            from_call("fileChange", &json!({"changes":changes}))?
        }
        _ => return None,
    };
    tool_use.tool_name = name.into();
    Some(tool_use)
}

fn is_shell_wrapper(shell: &str, flag: &str) -> bool {
    let shell = shell
        .strip_prefix("/usr/bin/")
        .or_else(|| shell.strip_prefix("/bin/"))
        .unwrap_or(shell);
    matches!(shell, "bash" | "zsh" | "sh") && matches!(flag, "-lc" | "-c")
}

fn shell_command(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(unwrap_shell_command(text).unwrap_or_else(|| text.into()));
    }
    let argv = value
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()?;
    if let [shell, flag, script] = argv.as_slice()
        && is_shell_wrapper(shell, flag)
    {
        return Some((*script).into());
    }
    Some(
        argv.into_iter()
            .map(shell_word)
            .collect::<Vec<_>>()
            .join(" "),
    )
}

fn unwrap_shell_command(text: &str) -> Option<String> {
    let (shell, arguments) = text.split_once(' ')?;
    let (flag, word) = arguments.split_once(' ')?;
    if !is_shell_wrapper(shell, flag) {
        return None;
    }
    if let Some(quoted) = word.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))
        && quoted.split(r"'\''").all(|part| !part.contains('\''))
    {
        return Some(quoted.replace(r"'\''", "'"));
    }
    (shell_word(word) == word).then(|| word.into())
}

fn shell_word(word: &str) -> String {
    if !word.is_empty()
        && word
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_@%+=:,./-".contains(&byte))
    {
        word.into()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

pub(crate) fn native_timeline(item: &Value, mut entry: TimelineItem) -> Vec<TimelineItem> {
    let invocation = native::invocation(item);
    let managed = from_native(item);
    let paired = invocation.is_some();
    if let Some((name, arguments)) = invocation {
        entry.title = Some(name);
        entry.content_preview = arguments.to_string();
    } else if let Some(tool_use) = &managed {
        entry.title = Some(tool_use.tool_name.clone());
        entry.content_preview = item.to_string();
    } else {
        if entry.kind == "tool_result" {
            entry.content_preview = item.to_string();
        }
        return vec![entry];
    }
    entry.kind = "tool_call".into();
    entry.role = "assistant".into();
    entry.call_id = item["id"]
        .as_str()
        .or_else(|| item["call_id"].as_str())
        .map(str::to_owned)
        .or_else(|| paired.then(|| entry.item_id.clone()));
    entry.managed_tool_use = managed;

    let output_fields: &[&str] = match item["type"].as_str() {
        Some("dynamicToolCall" | "DynamicToolCall") => &["contentItems", "content_items", "error"],
        Some("mcpToolCall" | "McpToolCall") => &["result", "error"],
        Some("collabAgentToolCall" | "CollabAgentToolCall") => &[
            "agentsStates",
            "agents_states",
            "receiverThreadIds",
            "receiver_thread_ids",
            "error",
        ],
        Some("webSearch" | "WebSearch" | "web_search" | "web_search_call") => &["results", "error"],
        _ if item["aggregatedOutput"].is_string() => &["aggregatedOutput", "error"],
        _ if item["aggregated_output"].is_string() => &["aggregated_output", "error"],
        _ => &["stdout", "stderr", "error"],
    };
    let result = output_fields
        .iter()
        .filter_map(|key| item.get(*key).filter(|value| !value.is_null()))
        .map(result_preview)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>();
    if (paired && matches!(item["status"].as_str(), Some("inProgress" | "in_progress")))
        || (result.is_empty() && !paired)
    {
        return vec![entry];
    }
    let failed = matches!(
        item["status"].as_str(),
        Some("failed" | "declined" | "interrupted")
    ) || item["exitCode"]
        .as_i64()
        .or_else(|| item["exit_code"].as_i64())
        .is_some_and(|code| code != 0)
        || item["success"] == false
        || !item["error"].is_null();
    let result = TimelineItem {
        // Preserve the trailing rollout offset used for native ordering.
        item_id: format!("result:{}", entry.item_id),
        kind: "tool_result".into(),
        role: "tool".into(),
        status: if failed {
            Some("error".into())
        } else {
            entry.status.clone()
        },
        content_preview: result.join("\n"),
        managed_tool_use: None,
        ..entry.clone()
    };
    vec![entry, result]
}

fn result_preview(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.to_owned();
    }
    if let Some(parts) = value.as_array() {
        return parts
            .iter()
            .map(result_preview)
            .collect::<Vec<_>>()
            .join("\n");
    }
    for key in [
        "text",
        "message",
        "content",
        "structuredContent",
        "structured_content",
    ] {
        if let Some(part) = value.get(key).filter(|part| !part.is_null()) {
            let text = result_preview(part);
            if !text.is_empty() {
                return text;
            }
        }
    }
    value.to_string()
}
