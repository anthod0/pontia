use crate::{shared::Shared, tool_use};
use pontia_agent_control::{
    ClientControlStore,
    client_contract::{
        BranchTargetRequest, ClientData, NativeEventEvidence, TimelineCachePolicy,
        TurnTopologyBackend,
        history::{RecoveredTurnHistory, TurnHistoryCandidate},
        native_history::{HistoryRead, HistorySelection, HistorySource, NativeHistory},
        raw_transcripts::{
            AgentBindingResolveRequest, CapturedTimelineBoundary, SessionTimelineSelection,
            SessionTimelineTurn, TimelineBoundaryCaptureKind, TimelineItem, TurnTimelineItem,
            TurnTimelineRange, TurnTimelineReadError,
        },
    },
};
use pontia_core::{
    Error, Result,
    domain::{DomainEvent, EventType},
};
use serde_json::{Value, json};
use std::sync::Arc;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::sync::OnceCell;

pub(crate) struct OpenCodeData;

fn unavailable() -> Error {
    Error::Unavailable("OpenCode native history is unavailable".into())
}

fn cursor(binding: &AgentBindingResolveRequest, message: &str) -> String {
    json!([
        "opencode-message-v1",
        binding.id,
        binding.client_session_key,
        message
    ])
    .to_string()
}

fn anchor(binding: &AgentBindingResolveRequest, value: &str) -> Result<String> {
    let parsed: Value = serde_json::from_str(value).map_err(|_| unavailable())?;
    let message = parsed[3]
        .as_str()
        .filter(|message| message.starts_with("msg_"))
        .ok_or_else(unavailable)?;
    if cursor(binding, message) != value {
        return Err(unavailable());
    }
    Ok(message.into())
}

impl ClientData for OpenCodeData {
    fn timeline_cache_policy(&self) -> Option<TimelineCachePolicy> {
        Some(TimelineCachePolicy {
            render_version: 2,
            read_while_online: true,
            backfill_all_turns_on_miss: true,
            supports_session_checkpoints: true,
            preserve_pre_compaction: false,
        })
    }

    fn normalize_payload(&self, _: EventType, data: Value) -> Result<Value> {
        Ok(data)
    }

    fn take_evidence(&self, event: &mut DomainEvent) -> NativeEventEvidence {
        NativeEventEvidence {
            entry_anchor: event
                .payload
                .as_object_mut()
                .and_then(|payload| payload.remove("opencode_history_anchor"))
                .and_then(|value| value.as_str().map(str::to_owned)),
            topology: None,
        }
    }

    fn capture_native_boundary(
        &self,
        binding: &AgentBindingResolveRequest,
        kind: TimelineBoundaryCaptureKind,
        native_anchor: Option<String>,
        _: bool,
        head: Option<&str>,
    ) -> Option<Result<CapturedTimelineBoundary>> {
        Some((|| {
            if let Some(head) = head {
                anchor(binding, head)?;
            }
            let native_anchor = native_anchor.ok_or_else(unavailable)?;
            if !native_anchor.starts_with("msg_") {
                return Err(unavailable());
            }
            Ok(CapturedTimelineBoundary {
                kind,
                cursor: cursor(binding, &native_anchor),
            })
        })())
    }

    fn topology(&self) -> Option<TurnTopologyBackend> {
        None
    }

    fn branch_target(&self, _: BranchTargetRequest) -> Result<String> {
        Err(Error::Unsupported(
            "OpenCode branch control is unsupported".into(),
        ))
    }
}

struct Snapshot {
    messages: Vec<Value>,
    fingerprint: String,
}

pub(crate) struct OpenCodeHistory {
    shared: Arc<Shared>,
    store: ClientControlStore,
    binding: AgentBindingResolveRequest,
    snapshot: OnceCell<Snapshot>,
}

impl OpenCodeHistory {
    pub(crate) fn new(
        shared: Arc<Shared>,
        store: ClientControlStore,
        binding: AgentBindingResolveRequest,
    ) -> Self {
        Self {
            shared,
            store,
            binding,
            snapshot: OnceCell::new(),
        }
    }

    async fn snapshot(&self) -> Result<&Snapshot> {
        self.snapshot
            .get_or_try_init(|| async {
                let current = self
                    .store
                    .bindings()
                    .binding_for_session(&self.binding.session_id)
                    .await?
                    .filter(|binding| {
                        binding.id == self.binding.id
                            && binding.client_session_key == self.binding.client_session_key
                    })
                    .ok_or_else(unavailable)?;
                let service = self
                    .shared
                    .manager()
                    .map_err(|_| unavailable())?
                    .running()
                    .await
                    .map_err(|_| unavailable())?;
                let session = service
                    .client
                    .session(&current.client_session_key)
                    .await
                    .map_err(|_| unavailable())?
                    .ok_or_else(unavailable)?;
                let messages = service
                    .client
                    .messages(&current.client_session_key)
                    .await
                    .map_err(|_| unavailable())?;
                let last = messages.last().and_then(|message| message["id"].as_str());
                let fingerprint =
                    serde_json::to_string(&(session["time"]["updated"].clone(), last))?;
                Ok(Snapshot {
                    messages,
                    fingerprint,
                })
            })
            .await
    }

    fn position(
        &self,
        messages: &[Value],
        value: &str,
        turn: &str,
    ) -> std::result::Result<usize, TurnTimelineReadError> {
        let id = anchor(&self.binding, value)?;
        messages
            .iter()
            .position(|message| message["id"] == id)
            .ok_or_else(|| TurnTimelineReadError::InvalidRange {
                turn_id: turn.into(),
                message: "Native history no longer contains the recorded message boundary".into(),
            })
    }

    fn associations(
        &self,
        messages: &[Value],
        turns: &[SessionTimelineTurn],
    ) -> std::result::Result<Vec<(String, usize, usize)>, TurnTimelineReadError> {
        turns
            .iter()
            .map(|turn| {
                let head = turn.head_cursor.as_deref().ok_or_else(|| {
                    TurnTimelineReadError::InvalidRange {
                        turn_id: turn.turn_id.clone(),
                        message: "Turn has no native head boundary".into(),
                    }
                })?;
                let start = self.position(messages, head, &turn.turn_id)?;
                let end = match turn.tail_cursor.as_deref() {
                    Some(tail) => self.position(messages, tail, &turn.turn_id)?,
                    None => messages.len().saturating_sub(1),
                };
                if start > end {
                    return Err(TurnTimelineReadError::InvalidRange {
                        turn_id: turn.turn_id.clone(),
                        message: "Reversed native message boundaries".into(),
                    });
                }
                Ok((turn.turn_id.clone(), start, end))
            })
            .collect()
    }
}

impl NativeHistory for OpenCodeHistory {
    fn cache_fingerprint(&self) -> Option<HistoryRead<'_, Option<String>>> {
        Some(Box::pin(async {
            self.snapshot()
                .await
                .ok()
                .map(|snapshot| snapshot.fingerprint.clone())
        }))
    }

    fn select_timeline(
        &self,
        turns: Vec<SessionTimelineTurn>,
        source: Option<HistorySource>,
    ) -> HistoryRead<'_, Result<Option<HistorySelection>>> {
        Box::pin(async move {
            if source == Some(HistorySource::File) {
                return Err(unavailable());
            }
            let snapshot = self.snapshot().await?;
            let native_turns = turn_boundaries(&snapshot.messages).len();
            Ok(Some(HistorySelection {
                source: HistorySource::Native,
                turn_ids: turns
                    .into_iter()
                    .take(native_turns)
                    .map(|turn| turn.turn_id)
                    .collect(),
            }))
        })
    }

    fn read_session_timeline(
        &self,
        selection: SessionTimelineSelection,
    ) -> HistoryRead<'_, std::result::Result<Vec<TurnTimelineItem>, TurnTimelineReadError>> {
        Box::pin(async move {
            let snapshot = self.snapshot().await?;
            let ranges = self.associations(&snapshot.messages, &selection.turns)?;
            let selected: std::collections::HashSet<_> =
                selection.selected_turn_ids.iter().collect();
            let mut output = Vec::new();
            for (position, message) in snapshot.messages.iter().enumerate() {
                let owner = ranges
                    .iter()
                    .find(|(_, start, end)| *start <= position && position <= *end)
                    .map(|(turn, _, _)| turn);
                let checkpoint_owner = if message["type"] == "compaction" {
                    owner.or_else(|| {
                        ranges
                            .iter()
                            .find(|(_, start, _)| position < *start)
                            .or_else(|| ranges.last())
                            .map(|(turn, _, _)| turn)
                    })
                } else {
                    owner
                };
                let unowned_checkpoint = ranges.is_empty() && message["type"] == "compaction";
                if unowned_checkpoint
                    || checkpoint_owner.is_some_and(|turn| selected.contains(turn))
                {
                    render(message, position, owner, &mut output)?;
                }
            }
            Ok(output)
        })
    }

    fn read_ranges(
        &self,
        ranges: Vec<TurnTimelineRange>,
    ) -> HistoryRead<'_, std::result::Result<Vec<TurnTimelineItem>, TurnTimelineReadError>> {
        Box::pin(async move {
            let snapshot = self.snapshot().await?;
            if ranges.is_empty() {
                return Ok(Vec::new());
            }
            let mut output = Vec::new();
            for range in ranges {
                let start =
                    self.position(&snapshot.messages, &range.head_cursor, &range.turn_id)?;
                let end = match range.tail_cursor.as_deref() {
                    Some(tail) => self.position(&snapshot.messages, tail, &range.turn_id)?,
                    None => snapshot.messages.len().saturating_sub(1),
                };
                if start > end {
                    return Err(TurnTimelineReadError::InvalidRange {
                        turn_id: range.turn_id,
                        message: "Reversed native message boundaries".into(),
                    });
                }
                for (position, message) in snapshot
                    .messages
                    .iter()
                    .enumerate()
                    .take(end + 1)
                    .skip(start)
                {
                    if message["type"] == "compaction" {
                        continue;
                    }
                    render(message, position, Some(&range.turn_id), &mut output)?;
                }
            }
            Ok(output)
        })
    }

    fn recover(
        &self,
        turns: Vec<TurnHistoryCandidate>,
    ) -> HistoryRead<'_, Result<Vec<RecoveredTurnHistory>>> {
        Box::pin(async move {
            use pontia_agent_control::client_contract::{
                TopologyDiagnostic, TopologyResolution, TopologyResolveResult,
            };
            let snapshot = self.snapshot().await?;
            let segments = turn_boundaries(&snapshot.messages);
            Ok(turns
                .into_iter()
                .zip(segments)
                .enumerate()
                .map(|(index, (turn, (head, tail)))| RecoveredTurnHistory {
                    turn_id: turn.turn_id,
                    head_cursor: turn
                        .head_cursor
                        .is_none()
                        .then(|| cursor(&self.binding, head)),
                    tail_cursor: turn
                        .tail_cursor
                        .is_none()
                        .then_some(tail)
                        .flatten()
                        .map(|tail| cursor(&self.binding, tail)),
                    topology: TopologyResolveResult {
                        resolution: if index == 0 {
                            TopologyResolution::Root
                        } else {
                            TopologyResolution::Unknown
                        },
                        diagnostic: if index == 0 {
                            TopologyDiagnostic::RootContext
                        } else {
                            TopologyDiagnostic::AdapterUnavailable
                        },
                    },
                })
                .collect())
        })
    }

    fn branch_target(&self, _: TurnTimelineRange) -> HistoryRead<'_, Result<String>> {
        Box::pin(async {
            Err(Error::Unsupported(
                "OpenCode branch control is unsupported".into(),
            ))
        })
    }
}

pub(crate) fn turn_segments(messages: &[Value]) -> Vec<(&str, &str)> {
    turn_boundaries(messages)
        .into_iter()
        .filter_map(|(head, tail)| tail.map(|tail| (head, tail)))
        .collect()
}

fn turn_boundaries(messages: &[Value]) -> Vec<(&str, Option<&str>)> {
    let mut head = None;
    let mut segments = Vec::new();
    for message in messages {
        match message["type"].as_str() {
            Some("user") if head.is_none() => head = message["id"].as_str(),
            Some("idle") => {
                if let (Some(head), Some(tail)) = (head.take(), message["id"].as_str()) {
                    segments.push((head, Some(tail)));
                }
            }
            _ => {}
        }
    }
    if let Some(head) = head {
        segments.push((head, None));
    }
    segments
}

fn render(
    message: &Value,
    position: usize,
    owner: Option<&String>,
    output: &mut Vec<TurnTimelineItem>,
) -> Result<()> {
    let id = message["id"].as_str().ok_or_else(unavailable)?;
    let occurred_at = timestamp(message.pointer("/time/created"));
    let mut push = |index: usize,
                    kind: &str,
                    role: &str,
                    raw: &str,
                    content: String,
                    title: Option<String>,
                    status: Option<String>,
                    call_id: Option<String>,
                    managed| {
        output.push(TurnTimelineItem {
            turn_id: (kind != "context_compaction")
                .then(|| owner.cloned())
                .flatten(),
            item: TimelineItem {
                item_id: format!("opencode:{id}:{position:020}:{index:05}"),
                kind: kind.into(),
                raw_kind: Some(raw.into()),
                role: role.into(),
                title,
                status,
                occurred_at: occurred_at.clone(),
                content_preview: content,
                call_id,
                managed_tool_use: managed,
            },
        });
    };
    match message["type"].as_str().unwrap_or_default() {
        "user" | "synthetic" => push(
            0,
            "user",
            "user",
            message["type"].as_str().unwrap(),
            message["text"].as_str().unwrap_or_default().into(),
            None,
            None,
            None,
            None,
        ),
        "system" | "skill" => push(
            0,
            "system",
            "system",
            message["type"].as_str().unwrap(),
            message["description"]
                .as_str()
                .or_else(|| message["text"].as_str())
                .unwrap_or_default()
                .into(),
            None,
            None,
            None,
            None,
        ),
        "assistant" => {
            for (index, part) in message["content"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                match part["type"].as_str() {
                    Some("text") => push(
                        index * 2,
                        "assistant",
                        "assistant",
                        "text",
                        part["text"].as_str().unwrap_or_default().into(),
                        None,
                        None,
                        None,
                        None,
                    ),
                    Some("reasoning") => push(
                        index * 2,
                        "thinking",
                        "assistant",
                        "reasoning",
                        part["text"].as_str().unwrap_or_default().into(),
                        None,
                        None,
                        None,
                        None,
                    ),
                    Some("tool") => {
                        let call = part["id"].as_str().map(str::to_owned);
                        let name = part["name"].as_str().unwrap_or("tool");
                        let state = &part["state"];
                        let input = state["input"].clone();
                        push(
                            index * 2,
                            "tool_call",
                            "assistant",
                            "tool",
                            input.to_string(),
                            Some(name.into()),
                            state["status"].as_str().map(str::to_owned),
                            call.clone(),
                            tool_use::from_call(name, &input),
                        );
                        if matches!(state["status"].as_str(), Some("completed" | "error")) {
                            let content = state["content"]
                                .as_array()
                                .map(|parts| content_text(parts))
                                .unwrap_or_else(|| state["error"].to_string());
                            push(
                                index * 2 + 1,
                                "tool_result",
                                "tool",
                                "tool",
                                content,
                                Some(name.into()),
                                state["status"].as_str().map(str::to_owned),
                                call,
                                None,
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        "shell" => {
            let call = message["shellID"].as_str().map(str::to_owned);
            let input = json!({"command":message["command"]});
            push(
                0,
                "tool_call",
                "assistant",
                "shell",
                message["command"].as_str().unwrap_or_default().into(),
                Some("shell".into()),
                message["status"].as_str().map(str::to_owned),
                call.clone(),
                tool_use::from_call("shell", &input),
            );
            if let Some(text) = message["output"].as_str() {
                push(
                    1,
                    "tool_result",
                    "tool",
                    "shell",
                    text.into(),
                    Some("shell".into()),
                    message["status"].as_str().map(str::to_owned),
                    call,
                    None,
                );
            }
        }
        "compaction" => push(
            0,
            "context_compaction",
            "system",
            "compaction",
            message["summary"].as_str().unwrap_or_default().into(),
            None,
            message["status"].as_str().map(str::to_owned),
            None,
            None,
        ),
        "agent-switched" | "model-switched" | "location-switched" => push(
            0,
            "system",
            "system",
            message["type"].as_str().unwrap(),
            message.to_string(),
            None,
            None,
            None,
            None,
        ),
        "idle" => {}
        _ => {}
    }
    Ok(())
}

pub(crate) fn content_text(parts: &[Value]) -> String {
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
}

fn timestamp(value: Option<&Value>) -> Option<String> {
    let millis = value?.as_i64()?;
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(millis) * 1_000_000)
        .ok()?
        .format(&Rfc3339)
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_tool_and_following_text_have_distinct_ids() {
        let message = json!({"id":"msg_a","type":"assistant","content":[
            {"type":"tool","state":{"status":"completed"}},{"type":"text","text":"done"}
        ]});
        let mut items = Vec::new();
        render(&message, 1, None, &mut items).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(
            items
                .iter()
                .map(|i| &i.item.item_id)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            3
        );
    }

    #[test]
    fn turn_segments_start_at_first_user_and_end_at_idle() {
        let mut messages = vec![
            json!({"id":"msg_u1","type":"user"}),
            json!({"id":"msg_u2","type":"user"}),
            json!({"id":"msg_i1","type":"idle"}),
            json!({"id":"msg_u3","type":"user"}),
            json!({"id":"msg_i2","type":"idle"}),
        ];
        assert_eq!(
            turn_segments(&messages),
            [("msg_u1", "msg_i1"), ("msg_u3", "msg_i2")]
        );
        messages.push(json!({"id":"msg_u4","type":"user"}));
        assert_eq!(
            turn_boundaries(&messages),
            [
                ("msg_u1", Some("msg_i1")),
                ("msg_u3", Some("msg_i2")),
                ("msg_u4", None),
            ]
        );
    }
}
