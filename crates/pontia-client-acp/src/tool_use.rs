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

pub(crate) fn is_shell(update: &Value) -> bool {
    update["kind"] == "execute"
        || title_command(update).is_some()
        || ["name", "title"]
            .iter()
            .filter_map(|key| update[key].as_str())
            .any(|name| {
                [
                    "bash",
                    "shell",
                    "execute",
                    "execute_bash",
                    "executeBash",
                    "run_shell_command",
                    "run_command",
                    "shell_command",
                    "exec_command",
                ]
                .iter()
                .any(|alias| name.eq_ignore_ascii_case(alias))
            })
}

fn title_input(update: &Value) -> Option<ManagedToolUseInput> {
    Some(ManagedToolUseInput::Bash {
        command: title_command(update)?.into(),
        timeout: None,
    })
}

pub(crate) fn command_input(arguments: &Value) -> Option<ManagedToolUseInput> {
    let command = ["command", "cmd", "CommandLine"]
        .iter()
        .find_map(|key| arguments[key].as_str().filter(|s| !s.trim().is_empty()))?;
    Some(ManagedToolUseInput::Bash {
        command: command.into(),
        timeout: arguments["timeout"].as_u64(),
    })
}

pub(crate) fn from_update(
    name: &str,
    update: &Value,
    shell: bool,
    raw_input: Option<ManagedToolUseInput>,
    previous: Option<&ManagedToolUse>,
) -> Option<ManagedToolUse> {
    let input = if update.get("content").is_none()
        && let Some(tool) = previous
        && matches!(tool.input, ManagedToolUseInput::FileChanges { .. })
    {
        tool.input.clone()
    } else if let Some(changes) = file_changes(update) {
        changes
    } else if shell {
        raw_input.or_else(|| title_input(update)).or_else(|| {
            previous
                .filter(|tool| {
                    update.get("rawInput").is_none()
                        && matches!(tool.input, ManagedToolUseInput::Bash { .. })
                })
                .map(|tool| tool.input.clone())
        })?
    } else {
        return None;
    };
    Some(ManagedToolUse {
        tool_name: name.into(),
        input,
    })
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
