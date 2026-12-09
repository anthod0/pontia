use pontia_agent_control::client_contract::raw_transcripts::{
    ManagedPlanEntry, ManagedToolUse, ManagedToolUseInput,
};
use serde_json::Value;

pub(crate) fn from_call(tool_name: &str, arguments: &Value) -> Option<ManagedToolUse> {
    let input = match tool_name {
        "WebSearch" => ManagedToolUseInput::WebSearch {
            query: string_field(arguments, "query")?,
        },
        "Read" => {
            let start_line = u64_field(arguments, "offset");
            let end_line = match (start_line, u64_field(arguments, "limit")) {
                (Some(start), Some(limit)) => start.checked_add(limit)?.checked_sub(1),
                (None, Some(limit)) => Some(limit),
                _ => None,
            };
            ManagedToolUseInput::Read {
                path: string_field(arguments, "file_path")?,
                start_line,
                end_line,
            }
        }
        "Edit" => ManagedToolUseInput::from_replacements(
            string_field(arguments, "file_path")?,
            [arguments["old_string"]
                .as_str()
                .zip(arguments["new_string"].as_str())],
        ),
        "NotebookEdit" => ManagedToolUseInput::Edit {
            path: string_field(arguments, "notebook_path")?,
            edits_count: 1,
        },
        "Write" => ManagedToolUseInput::Write {
            path: string_field(arguments, "file_path")?,
        },
        "Bash" | "PowerShell" => ManagedToolUseInput::Bash {
            command: string_field(arguments, "command")?,
            timeout: u64_field(arguments, "timeout"),
        },
        "TodoWrite" => ManagedToolUseInput::Plan {
            entries: arguments["todos"]
                .as_array()?
                .iter()
                .map(|todo| {
                    Some(ManagedPlanEntry {
                        content: string_field(todo, "content")?,
                        priority: "medium".into(),
                        status: string_field(todo, "status")?,
                    })
                })
                .collect::<Option<_>>()?,
        },
        _ => return None,
    };
    Some(ManagedToolUse {
        tool_name: tool_name.into(),
        input,
    })
}

fn string_field(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_owned)
}

fn u64_field(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(Value::as_u64)
}

pub(crate) const QUESTIONS_TITLE: &str = "Questions and answers";

#[derive(Default)]
pub(crate) struct Questions(std::collections::HashMap<String, Vec<Value>>);

impl Questions {
    pub(crate) fn prompt(&mut self, id: Option<&str>, arguments: &Value) -> String {
        let Some(prompts) = arguments["questions"].as_array() else {
            return String::new();
        };
        if let Some(id) = id {
            self.0.insert(id.to_owned(), prompts.clone());
        }
        prompts
            .iter()
            .filter_map(|q| q["question"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(crate) fn result(&mut self, id: Option<&str>, content: &Value) -> Value {
        let questions = id.and_then(|id| self.0.remove(id));
        let text = match content {
            Value::String(text) => text.clone(),
            Value::Array(blocks) => {
                let parts: Vec<_> = blocks
                    .iter()
                    .filter(|b| b["type"] == "text")
                    .filter_map(|b| b["text"].as_str())
                    .collect();
                if parts.is_empty() {
                    return content.clone();
                }
                parts.join("\n")
            }
            _ => return content.clone(),
        };
        questions
            .and_then(|questions| answered_questions(&questions, &text))
            .unwrap_or(text)
            .into()
    }
}

// Match the original choices so punctuation inside SDK answer labels is preserved.
fn answered_questions(questions: &[Value], content: &str) -> Option<String> {
    let mut remaining = content.strip_prefix("Your questions have been answered: ")?;
    let mut lines = Vec::new();
    for (i, question) in questions.iter().enumerate() {
        if i > 0 {
            remaining = remaining.strip_prefix(", ")?;
        }
        let prompt = question["question"].as_str()?;
        remaining = remaining.strip_prefix(&format!(r#""{prompt}"=""#))?;
        let (answer, suffix) = question["options"]
            .as_array()?
            .iter()
            .filter_map(|o| o["label"].as_str())
            .filter_map(|label| Some((label, remaining.strip_prefix(label)?.strip_prefix('"')?)))
            .find(|(_, suffix)| suffix.starts_with(", ") || suffix.starts_with(". "))?;
        remaining = suffix;
        lines.push(format!("{prompt} → {answer}"));
    }
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_claude_tools_to_managed_cards() {
        let cases = [
            (
                "WebSearch",
                json!({"query":"rust"}),
                json!({"tool_name":"WebSearch","input":{"type":"web_search","query":"rust"}}),
            ),
            (
                "TodoWrite",
                json!({"todos":[{"content":"Test","activeForm":"Testing","status":"in_progress"}]}),
                json!({"tool_name":"TodoWrite","input":{"type":"plan","entries":[{"content":"Test","status":"in_progress","priority":"medium"}]}}),
            ),
            (
                "Read",
                json!({"file_path":"src/main.rs","offset":4,"limit":3}),
                json!({"tool_name":"Read","input":{"type":"read","path":"src/main.rs","start_line":4,"end_line":6}}),
            ),
            (
                "Edit",
                json!({"file_path":"src/main.rs","old_string":"old","new_string":"new"}),
                json!({"tool_name":"Edit","input":{"type":"file_changes","changes":[{"path":"src/main.rs","operation":"update","diff":"@@\n-old\n+new\n"}]}}),
            ),
            (
                "Edit",
                json!({"file_path":"src/main.rs","new_string":"new"}),
                json!({"tool_name":"Edit","input":{"type":"edit","path":"src/main.rs","edits_count":1}}),
            ),
            (
                "NotebookEdit",
                json!({"notebook_path":"analysis.ipynb","new_source":"value"}),
                json!({"tool_name":"NotebookEdit","input":{"type":"edit","path":"analysis.ipynb","edits_count":1}}),
            ),
            (
                "Write",
                json!({"file_path":"notes.txt","content":"value"}),
                json!({"tool_name":"Write","input":{"type":"write","path":"notes.txt"}}),
            ),
            (
                "Bash",
                json!({"command":"cargo test","timeout":120000}),
                json!({"tool_name":"Bash","input":{"type":"bash","command":"cargo test","timeout":120000}}),
            ),
            (
                "PowerShell",
                json!({"command":"Get-ChildItem","timeout":120000}),
                json!({"tool_name":"PowerShell","input":{"type":"bash","command":"Get-ChildItem","timeout":120000}}),
            ),
        ];
        for (name, arguments, expected) in cases {
            assert_eq!(
                serde_json::to_value(from_call(name, &arguments)).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn leaves_unknown_and_malformed_tools_unmanaged() {
        assert_eq!(from_call("Glob", &json!({"pattern":"**/*.rs"})), None);
        assert_eq!(from_call("Read", &json!({"file_path":7})), None);
        assert_eq!(from_call("Write", &json!({"content":"missing path"})), None);
    }
}
