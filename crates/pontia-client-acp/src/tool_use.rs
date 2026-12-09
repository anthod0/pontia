use pontia_agent_control::client_contract::raw_transcripts::{
    ManagedFileChange, ManagedFileOperation, ManagedToolUse, ManagedToolUseInput,
};
use serde_json::Value;

fn title_command(update: &Value) -> Option<&str> {
    update["title"]
        .as_str()?
        .strip_prefix("Execute `")?
        .strip_suffix('`')
        .filter(|s| !s.trim().is_empty())
}

#[derive(Clone, Copy)]
enum ToolKind {
    WebSearch,
    Shell,
    Read,
    Edit,
    Write,
}

impl ToolKind {
    pub fn from_update(update: &Value, previous: Option<Self>) -> Option<Self> {
        for name in ["name", "title"]
            .iter()
            .filter_map(|key| update[key].as_str())
        {
            match name.to_ascii_lowercase().as_str() {
                "bash" | "shell" | "execute" | "execute_bash" | "executebash"
                | "run_shell_command" | "run_command" | "shell_command" | "exec_command"
                | "run_terminal_cmd" => return Some(Self::Shell),
                "search_web" | "web_search" | "websearch" | "web search" | "searching the web"
                | "searching web" => {
                    return Some(Self::WebSearch);
                }
                "read" | "read_file" | "view_file" | "fs_read" => return Some(Self::Read),
                "edit"
                | "edit_file"
                | "strreplace"
                | "str_replace"
                | "search_replace"
                | "replace_file_content"
                | "multi_replace_file_content" => return Some(Self::Edit),
                "write" | "fs_write" | "write_file" | "create_file" | "write_to_file" => {
                    return Some(Self::Write);
                }
                _ => {}
            }
        }
        previous.or_else(|| match update["kind"].as_str() {
            Some("execute") => Some(Self::Shell),
            Some("read") => Some(Self::Read),
            Some("edit") => Some(Self::Edit),
            _ if title_command(update).is_some() => Some(Self::Shell),
            _ => None,
        })
    }
}

fn title_input(update: &Value) -> Option<ManagedToolUseInput> {
    Some(ManagedToolUseInput::Bash {
        command: title_command(update)?.into(),
        timeout: None,
    })
}

fn command_input(arguments: &Value) -> Option<ManagedToolUseInput> {
    let command = ["command", "cmd", "CommandLine"]
        .iter()
        .find_map(|key| arguments[key].as_str().filter(|s| !s.trim().is_empty()))?;
    Some(ManagedToolUseInput::Bash {
        command: command.into(),
        timeout: arguments["timeout"].as_u64(),
    })
}

fn file_path(args: &Value) -> Option<String> {
    [
        "path",
        "Path",
        "file_path",
        "target_file",
        "AbsolutePath",
        "TargetFile",
    ]
    .iter()
    .find_map(|key| {
        args[key]
            .as_str()
            .filter(|path| !path.trim().is_empty())
            .map(str::to_owned)
    })
}

fn read_input(arguments: &Value) -> Option<ManagedToolUseInput> {
    let args = if let Some(operations) = arguments.get("operations") {
        let [operation] = operations.as_array()?.as_slice() else {
            return None;
        };
        if operation["mode"] != "Line" {
            return None;
        }
        operation
    } else {
        arguments
    };
    let start_line = ["start_line", "StartLine", "offset"]
        .iter()
        .find_map(|key| args[key].as_u64());
    let end_line = ["end_line", "EndLine"]
        .iter()
        .find_map(|key| args[key].as_u64())
        .or_else(|| {
            start_line
                .unwrap_or(1)
                .checked_add(args["limit"].as_u64()?.checked_sub(1)?)
        });
    Some(ManagedToolUseInput::Read {
        path: file_path(args)?,
        start_line,
        end_line,
    })
}

fn edit_input(arguments: &Value) -> Option<ManagedToolUseInput> {
    let edits = arguments["edits"]
        .as_array()
        .or_else(|| arguments["ReplacementChunks"].as_array());
    let replacements = edits.map_or_else(|| std::slice::from_ref(arguments), Vec::as_slice);
    Some(ManagedToolUseInput::from_replacements(
        file_path(arguments)?,
        replacements.iter().map(|edit| {
            [
                ("oldText", "newText"),
                ("old_string", "new_string"),
                ("oldString", "newString"),
                ("old_str", "new_str"),
                ("oldStr", "newStr"),
                ("TargetContent", "ReplacementContent"),
            ]
            .into_iter()
            .find_map(|(old, new)| edit[old].as_str().zip(edit[new].as_str()))
        }),
    ))
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ToolState {
    kind: Option<ToolKind>,
    has_content_diff: bool,
}

impl ToolState {
    pub(crate) fn apply_update(
        &mut self,
        name: &str,
        update: &Value,
        arguments: &Value,
        previous: Option<&ManagedToolUse>,
    ) -> Option<ManagedToolUse> {
        self.kind = ToolKind::from_update(update, self.kind);
        let input = if let Some(changes) = file_changes(update) {
            self.has_content_diff = true;
            changes
        } else if update.get("content").is_none()
            && self.has_content_diff
            && let Some(tool) = previous
        {
            tool.input.clone()
        } else {
            self.has_content_diff = false;
            match self.kind? {
                ToolKind::Shell => command_input(arguments)
                    .or_else(|| title_input(update))
                    .or_else(|| {
                        previous
                            .filter(|tool| {
                                update.get("rawInput").is_none()
                                    && matches!(tool.input, ManagedToolUseInput::Bash { .. })
                            })
                            .map(|tool| tool.input.clone())
                    })?,
                ToolKind::WebSearch => ManagedToolUseInput::WebSearch {
                    query: arguments["query"]
                        .as_str()
                        .or_else(|| arguments["Query"].as_str())?
                        .into(),
                },
                ToolKind::Read => read_input(arguments)?,
                ToolKind::Write
                    if !matches!(arguments["command"].as_str(), Some("strReplace" | "insert")) =>
                {
                    ManagedToolUseInput::Write {
                        path: file_path(arguments)?,
                    }
                }
                ToolKind::Edit | ToolKind::Write => edit_input(arguments)?,
            }
        };
        Some(ManagedToolUse {
            tool_name: name.into(),
            input,
        })
    }
}

pub(crate) fn result_text(value: &Value) -> Option<String> {
    if let Some(text) = value
        .as_str()
        .or_else(|| value["text"].as_str())
        .or_else(|| value.pointer("/resource/text").and_then(Value::as_str))
    {
        return Some(text.into());
    }
    if let Some(blocks) = value.as_array() {
        let parts: Vec<_> = blocks.iter().filter_map(result_text).collect();
        return (!parts.is_empty()).then(|| parts.join("\n"));
    }
    if let Some(content) = value.get("content").and_then(result_text) {
        return Some(content);
    }
    let stdout = value["stdout"].as_str();
    let stderr = value["stderr"].as_str();
    match (stdout, stderr) {
        (Some(out), Some(err)) if !out.is_empty() && !err.is_empty() => Some(format!(
            "{out}{}{err}",
            if out.ends_with('\n') { "" } else { "\n" }
        )),
        _ => stderr
            .filter(|s| !s.is_empty())
            .or(stdout)
            .or(stderr)
            .map(str::to_owned),
    }
}

fn file_changes(update: &Value) -> Option<ManagedToolUseInput> {
    let changes = update["content"]
        .as_array()?
        .iter()
        .filter(|item| item["type"] == "diff")
        .map(|item| {
            let path = item["path"].as_str()?;
            let old_text = item.get("oldText").and_then(Value::as_str);
            let new_text = item["newText"].as_str()?;
            Some(ManagedFileChange {
                path: path.into(),
                operation: if old_text.is_some() {
                    ManagedFileOperation::Update
                } else {
                    ManagedFileOperation::Add
                },
                move_path: None,
                diff: whole_file_diff(path, old_text, new_text),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    (!changes.is_empty()).then_some(ManagedToolUseInput::FileChanges { changes })
}

fn whole_file_diff(path: &str, old_text: Option<&str>, new_text: &str) -> String {
    let old_lines = old_text.map_or(0, |text| text.lines().count());
    let new_lines = new_text.lines().count();
    let mut diff = format!("--- {path}\n+++ {path}\n@@ -1,{old_lines} +1,{new_lines} @@\n");
    if let Some(old_text) = old_text {
        append_diff_text(&mut diff, '-', old_text);
    }
    append_diff_text(&mut diff, '+', new_text);
    diff
}

fn append_diff_text(diff: &mut String, prefix: char, text: &str) {
    for line in text.split_inclusive('\n') {
        diff.push(prefix);
        diff.push_str(line);
        if !line.ends_with('\n') {
            diff.push('\n');
        }
    }
    if !text.is_empty() && !text.ends_with('\n') {
        diff.push_str("\\ No newline at end of file\n");
    }
}
