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
    let Some(tool_use) = from_native(item) else {
        return vec![entry];
    };
    entry.kind = "tool_call".into();
    entry.role = "assistant".into();
    entry.title = Some(tool_use.tool_name.clone());
    entry.call_id = item["id"]
        .as_str()
        .or_else(|| item["call_id"].as_str())
        .map(str::to_owned);
    entry.managed_tool_use = Some(tool_use);

    let output_fields: &[&str] = if item["type"] == "dynamicToolCall" {
        &["contentItems", "error"]
    } else if item["aggregatedOutput"].is_string() {
        &["aggregatedOutput", "error"]
    } else if item["aggregated_output"].is_string() {
        &["aggregated_output", "error"]
    } else {
        &["stdout", "stderr", "error"]
    };
    let result = output_fields
        .iter()
        .filter_map(|key| item.get(*key).filter(|value| !value.is_null()))
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string())
        })
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>();
    if result.is_empty() {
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
