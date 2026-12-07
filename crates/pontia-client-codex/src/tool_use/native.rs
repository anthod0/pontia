use serde_json::{Value, json};

/// Extract only invocation inputs, even when reading a completed item.
pub(crate) fn invocation(item: &Value) -> Option<(String, Value)> {
    let (name, arguments) = match item["type"].as_str()? {
        "mcpToolCall" | "McpToolCall" => (
            format!("{}/{}", nonempty(item, "server")?, nonempty(item, "tool")?),
            item.get("arguments")?.clone(),
        ),
        "dynamicToolCall" | "DynamicToolCall" => {
            let tool = nonempty(item, "tool")?;
            let name = match nonempty(item, "namespace") {
                Some(namespace) => format!("{namespace}/{tool}"),
                None => tool.into(),
            };
            (name, item.get("arguments")?.clone())
        }
        "sleep" | "Sleep" => (
            "clock.sleep".into(),
            json!({"durationMs":item.get("durationMs").or_else(|| item.get("duration_ms"))?.as_u64()?}),
        ),
        "imageView" | "ImageView" => ("imageView".into(), json!({"path":nonempty(item, "path")?})),
        "webSearch" | "WebSearch" | "web_search" | "web_search_call" => {
            let mut arguments = json!({});
            if let Some(query) = nonempty(item, "query") {
                arguments["query"] = json!(query);
            }
            let action = &item["action"];
            let (action_type, fields): (&str, &[&str]) = match action["type"].as_str() {
                Some("search") => ("search", &["query", "queries"]),
                Some("openPage" | "open_page") => ("openPage", &["url"]),
                Some("findInPage" | "find_in_page") => ("findInPage", &["url", "pattern"]),
                _ => ("", &[]),
            };
            if !fields.is_empty() {
                let mut input = json!({"type":action_type});
                for field in fields {
                    if let Some(value) = action.get(*field).filter(|value| !value.is_null()) {
                        input[*field] = value.clone();
                    }
                }
                arguments["action"] = input;
            }
            if arguments.as_object()?.is_empty() {
                return None;
            }
            ("webSearch".into(), arguments)
        }
        "collabAgentToolCall" | "CollabAgentToolCall" => {
            let tool = nonempty(item, "tool")?;
            let mut arguments = json!({});
            match tool {
                // A spawned agent's receiver ID is an output, not a call input.
                "spawnAgent" => {}
                "sendInput" | "resumeAgent" | "wait" | "closeAgent" | "sendMessage"
                | "followupTask" | "interruptAgent" => {
                    if let Some(receivers) = item
                        .get("receiverThreadIds")
                        .or_else(|| item.get("receiver_thread_ids"))
                        .and_then(Value::as_array)
                    {
                        if !receivers.iter().all(Value::is_string) {
                            return None;
                        }
                        arguments["receiverThreadIds"] = json!(receivers);
                    }
                }
                "listAgents" => {}
                _ => return None,
            }
            for (field, rollout_field) in [
                ("prompt", "prompt"),
                ("model", "model"),
                ("reasoningEffort", "reasoning_effort"),
            ] {
                if let Some(value) = item
                    .get(field)
                    .or_else(|| item.get(rollout_field))
                    .and_then(Value::as_str)
                {
                    arguments[field] = json!(value);
                }
            }
            (tool.into(), arguments)
        }
        _ => return None,
    };
    Some((name, arguments))
}

fn nonempty<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value[field]
        .as_str()
        .filter(|value| !value.trim().is_empty())
}
