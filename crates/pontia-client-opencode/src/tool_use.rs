use pontia_agent_control::client_contract::raw_transcripts::{
    ManagedFileChange, ManagedFileOperation, ManagedToolUse, ManagedToolUseInput,
};
use serde_json::Value;

pub(crate) fn from_call(tool_name: &str, arguments: &Value) -> Option<ManagedToolUse> {
    let input = match tool_name {
        "websearch" => ManagedToolUseInput::WebSearch {
            query: string_field(arguments, "query")?,
        },
        "read" => {
            let start_line = u64_field(arguments, "offset");
            let end_line = match (start_line, u64_field(arguments, "limit")) {
                (Some(start), Some(limit)) => start.checked_add(limit)?.checked_sub(1),
                (None, Some(limit)) => Some(limit),
                _ => None,
            };
            ManagedToolUseInput::Read {
                path: string_field(arguments, "path")?,
                start_line,
                end_line,
            }
        }
        "edit" => ManagedToolUseInput::from_replacements(
            string_field(arguments, "path")?,
            [arguments["oldString"]
                .as_str()
                .zip(arguments["newString"].as_str())],
        ),
        "write" => ManagedToolUseInput::Write {
            path: string_field(arguments, "path")?,
        },
        "patch" => {
            let changes = patch_changes(arguments.get("patchText")?.as_str()?);
            if changes.is_empty() {
                return None;
            }
            ManagedToolUseInput::FileChanges { changes }
        }
        "shell" => ManagedToolUseInput::Bash {
            command: string_field(arguments, "command")?,
            timeout: u64_field(arguments, "timeout"),
        },
        _ => return None,
    };
    Some(ManagedToolUse {
        tool_name: tool_name.into(),
        input,
    })
}

fn patch_changes(patch: &str) -> Vec<ManagedFileChange> {
    let mut changes = Vec::new();
    let mut current: Option<(String, ManagedFileOperation, Option<String>, String)> = None;
    for line in patch.lines() {
        let header = [
            ("*** Add File: ", ManagedFileOperation::Add),
            ("*** Update File: ", ManagedFileOperation::Update),
            ("*** Delete File: ", ManagedFileOperation::Delete),
        ]
        .into_iter()
        .find_map(|(prefix, operation)| {
            line.strip_prefix(prefix)
                .map(|path| (path.to_owned(), operation))
        });
        if let Some((path, operation)) = header {
            if let Some((path, operation, move_path, diff)) = current.take() {
                changes.push(ManagedFileChange {
                    path,
                    operation,
                    move_path,
                    diff,
                });
            }
            current = Some((path, operation, None, format!("{line}\n")));
        } else if let Some((_, _, move_path, diff)) = current.as_mut() {
            if let Some(path) = line.strip_prefix("*** Move to: ") {
                *move_path = Some(path.to_owned());
            }
            diff.push_str(line);
            diff.push('\n');
        }
    }
    if let Some((path, operation, move_path, diff)) = current {
        changes.push(ManagedFileChange {
            path,
            operation,
            move_path,
            diff,
        });
    }
    changes
}

fn string_field(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_owned)
}

fn u64_field(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(Value::as_u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn edit_uses_the_replacement_when_available() {
        for (args, expected) in [
            (
                json!({"path":"f","oldString":"one","newString":"two"}),
                json!({"type":"file_changes","changes":[{"path":"f","operation":"update","diff":"@@\n-one\n+two\n"}]}),
            ),
            (
                json!({"path":"f","newString":"two"}),
                json!({"type":"edit","path":"f","edits_count":1}),
            ),
        ] {
            assert_eq!(
                serde_json::to_value(from_call("edit", &args).unwrap().input).unwrap(),
                expected
            );
        }
    }
}
