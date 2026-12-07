use pontia_agent_control::client_contract::raw_transcripts::{TimelineItem, TurnTimelineItem};
use pontia_core::{Error, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub(super) fn timeline(
    turns: &[Value],
    associations: &HashMap<String, String>,
    selected: &[String],
    mut rollout: HashMap<String, Vec<TurnTimelineItem>>,
) -> Result<Vec<TurnTimelineItem>> {
    let mut output = Vec::new();
    for (index, turn) in turns.iter().enumerate() {
        let native = turn["id"]
            .as_str()
            .ok_or_else(|| Error::Domain("Codex Turn has no identity".into()))?;
        let owner = associations.get(native);
        let page = owner
            .or_else(|| {
                turns[index + 1..]
                    .iter()
                    .find_map(|turn| turn["id"].as_str().and_then(|id| associations.get(id)))
            })
            .or_else(|| {
                turns[..index]
                    .iter()
                    .rev()
                    .find_map(|turn| turn["id"].as_str().and_then(|id| associations.get(id)))
            });
        if page.is_some_and(|id| !selected.contains(id)) {
            continue;
        }
        let items = turn["items"]
            .as_array()
            .ok_or_else(|| Error::Domain("Codex full Turn has no items".into()))?;
        let start = output.len();
        for item in items {
            let raw_kind = item["type"]
                .as_str()
                .ok_or_else(|| Error::Domain("Codex history item has no type".into()))?;
            if owner.is_none() && raw_kind != "contextCompaction" {
                continue;
            }
            let id = item["id"]
                .as_str()
                .ok_or_else(|| Error::Domain("Codex history item has no identity".into()))?;
            let (kind, role, content) = match raw_kind {
                "userMessage" => ("user", "user", parts(&item["content"])),
                "agentMessage" => (
                    "assistant",
                    "assistant",
                    item["text"].as_str().unwrap_or_default().into(),
                ),
                "reasoning" => ("thinking", "assistant", parts(&item["summary"])),
                "contextCompaction" => ("context_compaction", "system", String::new()),
                _ => ("tool_result", "tool", String::new()),
            };
            let entry = TimelineItem {
                item_id: format!("codex:{native}:{id}"),
                kind: kind.into(),
                raw_kind: Some(raw_kind.into()),
                role: role.into(),
                title: (role == "tool").then(|| raw_kind.into()),
                status: item["status"].as_str().map(str::to_owned),
                occurred_at: item["completedAtMs"]
                    .as_i64()
                    .or_else(|| item["startedAtMs"].as_i64())
                    .map(|millis| {
                        OffsetDateTime::from_unix_timestamp_nanos(i128::from(millis) * 1_000_000)
                            .map_err(|error| {
                                Error::Domain(format!("Invalid Codex item timestamp: {error}"))
                            })?
                            .format(&Rfc3339)
                            .map_err(|error| {
                                Error::Domain(format!("Invalid Codex item timestamp: {error}"))
                            })
                    })
                    .transpose()?,
                content_preview: content,
                call_id: (role == "tool").then(|| id.into()),
                managed_tool_use: None,
            };
            output.extend(
                crate::tool_use::native_timeline(item, entry)
                    .into_iter()
                    .map(|item| TurnTimelineItem {
                        turn_id: owner.cloned(),
                        item,
                    }),
            );
        }
        if let Some(records) = owner.and_then(|id| rollout.remove(id)) {
            let native_items = output.split_off(start);
            merge_rollout(native_items, records, &mut output);
        }
    }
    Ok(output)
}
fn parts(value: &Value) -> String {
    value
        .as_array()
        .map(|parts| {
            parts
                .iter()
                .map(|part| {
                    part.as_str()
                        .or_else(|| part["text"].as_str())
                        .map(str::to_owned)
                        .unwrap_or_else(|| part.to_string())
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

// The surrounding native turn supplies the identity scope for both message and call matches.
fn match_key(item: &TimelineItem) -> Option<(&str, &str)> {
    let kind = item.kind.as_str();
    match kind {
        "user" | "assistant" | "thinking" => Some((kind, &item.content_preview)),
        "tool_call" | "tool_result" => Some((kind, item.call_id.as_deref()?)),
        _ => None,
    }
}

fn merge_rollout(
    mut native: Vec<TurnTimelineItem>,
    records: Vec<TurnTimelineItem>,
    output: &mut Vec<TurnTimelineItem>,
) {
    let mut positions = HashMap::new();
    for (index, record) in records.iter().enumerate() {
        if let Some(key) = match_key(&record.item) {
            positions
                .entry(key.0)
                .or_insert_with(HashMap::new)
                .entry(key.1)
                .or_insert_with(VecDeque::new)
                .push_back(index);
        }
    }

    let mut represented = HashSet::new();
    let mut anchors = Vec::new();
    for (index, entry) in native.iter_mut().enumerate() {
        if let Some(id) = &entry.item.call_id {
            // Native tool items can carry the call and its result in a single entry.
            represented.insert(("tool_call".to_owned(), id.clone()));
            represented.insert((entry.item.kind.clone(), id.clone()));
        }
        let Some(key) = match_key(&entry.item) else {
            continue;
        };
        let Some(position) = positions
            .get_mut(key.0)
            .and_then(|keys| keys.get_mut(key.1))
            .and_then(VecDeque::pop_front)
        else {
            continue;
        };
        if matches!(entry.item.kind.as_str(), "user" | "assistant")
            && entry.item.occurred_at.is_none()
        {
            entry
                .item
                .occurred_at
                .clone_from(&records[position].item.occurred_at);
        }
        // Only matching events in the same relative order can bound an insertion.
        if anchors
            .last()
            .is_none_or(|&(_, previous)| previous < position)
        {
            anchors.push((index, position));
        }
    }
    let mut missing = records
        .into_iter()
        .enumerate()
        .filter(|(_, record)| {
            matches!(
                record.item.raw_kind.as_deref(),
                Some("custom_tool_call" | "custom_tool_call_output")
            ) && record
                .item
                .call_id
                .as_ref()
                .is_some_and(|id| represented.insert((record.item.kind.clone(), id.clone())))
        })
        .peekable();

    let end = native.len();
    let mut native = native.into_iter();
    let mut start = 0;
    for (index, position) in anchors.into_iter().chain([(end, usize::MAX)]) {
        // Between shared anchors, use timestamps to place tools among native-only items.
        let mut tools = std::iter::from_fn(|| {
            missing
                .next_if(|(i, _)| *i < position)
                .map(|(_, item)| item)
        })
        .peekable();
        for entry in native.by_ref().take(index - start) {
            if let Some(time) = timestamp(&entry.item) {
                while let Some(tool) =
                    tools.next_if(|tool| timestamp(&tool.item).is_some_and(|t| t <= time))
                {
                    output.push(tool);
                }
            }
            output.push(entry);
        }
        output.extend(tools);
        output.extend(native.next());
        start = index + 1;
    }
}

fn timestamp(item: &TimelineItem) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(item.occurred_at.as_deref()?, &Rfc3339).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn native_tool_replay_pairs_inputs_with_results() {
        let cases = [
            (
                json!({"type":"mcpToolCall","server":"docs","tool":"lookup","arguments":{"q":"rust"},
                "status":"failed","error":{"message":"denied"}}),
                "docs/lookup",
                json!({"q":"rust"}),
                "denied",
            ),
            (
                json!({"type":"dynamicToolCall","namespace":"local","tool":"lookup","arguments":{"n":2},
                "success":true,"contentItems":[{"type":"inputText","text":"one"},{"type":"inputText","text":"two"}]}),
                "local/lookup",
                json!({"n":2}),
                "one\ntwo",
            ),
            (
                json!({"type":"webSearch","query":"rust","action":{"type":"search","query":"rust"},"results":[{"title":"Rust"}]}),
                "webSearch",
                json!({"query":"rust","action":{"type":"search","query":"rust"}}),
                r#"{"title":"Rust"}"#,
            ),
            (
                json!({"type":"imageView","path":"pic.png"}),
                "imageView",
                json!({"path":"pic.png"}),
                "",
            ),
            (
                json!({"type":"collabAgentToolCall","tool":"spawnAgent","prompt":"inspect","receiverThreadIds":["child"]}),
                "spawnAgent",
                json!({"prompt":"inspect"}),
                "child",
            ),
            (
                json!({"type":"sleep","durationMs":500}),
                "clock.sleep",
                json!({"durationMs":500}),
                "",
            ),
        ];
        for (mut item, title, arguments, output) in cases {
            item["id"] = json!("item-1");
            let entries = timeline(
                &[json!({"id":"native","items":[item]})],
                &HashMap::from([("native".into(), "turn".into())]),
                &["turn".into()],
                HashMap::new(),
            )
            .unwrap();
            let [call, result] = entries.as_slice() else {
                panic!("expected pair for {title}")
            };
            assert_eq!(call.item.kind, "tool_call");
            assert_eq!(call.item.role, "assistant");
            assert_eq!(result.item.kind, "tool_result");
            assert_eq!(result.item.role, "tool");
            assert_ne!(call.item.item_id, result.item.item_id);
            for entry in [call, result] {
                assert_eq!(entry.item.call_id.as_deref(), Some("item-1"));
                assert_eq!(entry.item.title.as_deref(), Some(title));
            }
            assert_eq!(
                serde_json::from_str::<Value>(&call.item.content_preview).unwrap(),
                arguments
            );
            assert_eq!(result.item.content_preview, output);
            if item["status"] == "failed" {
                assert_eq!(result.item.status.as_deref(), Some("error"));
            }
        }
    }

    #[test]
    fn running_dynamic_call_has_no_result_yet() {
        let entries = timeline(
            &[
                json!({"id":"native","items":[{"id":"call","type":"dynamicToolCall","tool":"lookup",
                "arguments":{},"status":"inProgress","contentItems":[]}]}),
            ],
            &HashMap::from([("native".into(), "turn".into())]),
            &["turn".into()],
            HashMap::new(),
        )
        .unwrap();
        let [call] = entries.as_slice() else {
            panic!("expected only the running call")
        };
        assert_eq!(call.item.kind, "tool_call");
        assert_eq!(call.item.status.as_deref(), Some("inProgress"));
    }
}
