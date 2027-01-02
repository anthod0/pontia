use std::sync::Arc;

use pontia_agent_control::{
    client_contract::{
        ClientData, NativeEventEvidence, ResidentTimeline, TimelineCachePolicy,
        TurnTopologyBackend,
        history::{RecoveredTurnHistory, TurnHistoryCandidate},
        native_history::{HistoryRead, NativeHistory},
        raw_transcripts::{
            AgentBindingResolveRequest, CapturedTimelineBoundary, SessionTimelineSelection,
            TimelineBoundaryCaptureKind, TurnTimelineItem, TurnTimelineRange,
            TurnTimelineReadError,
        },
    },
    clients::BranchTargetRequest,
};
use pontia_core::{
    Error, Result,
    domain::{DomainEvent, EventType},
};
use serde_json::Value;

use crate::{adapter::AcpAdapter, peer::Peer};

use super::{
    HistoryIssue, Message, cursor, exited, identity_error, index, pending, render::render,
    unavailable, user_bytes,
};

impl ClientData for AcpAdapter {
    fn timeline_uses_lifecycle_anchors(&self) -> bool {
        true
    }

    fn timeline_cache_policy(&self) -> Option<TimelineCachePolicy> {
        Some(TimelineCachePolicy {
            render_version: 2,
            read_while_online: false,
            backfill_all_turns_on_miss: true,
            supports_session_checkpoints: true,
            preserve_pre_compaction: true,
        })
    }
    fn resident_history(&self, binding: AgentBindingResolveRequest) -> Option<ResidentTimeline> {
        let [agent, _] = crate::identity::decode(&binding.client_session_key).ok()?;
        let definition = self.config.definition(&agent).ok()?;
        Some(ResidentTimeline {
            session_checkpoints: definition.compaction.is_some()
                && definition.capabilities.compaction_history,
            history: Arc::new(AcpHistory {
                adapter: self.clone(),
                binding,
                resident: true,
                snapshot: Default::default(),
            }),
        })
    }

    fn normalize_payload(&self, _kind: EventType, data: Value) -> Result<Value> {
        Ok(data)
    }
    fn take_evidence(&self, event: &mut DomainEvent) -> NativeEventEvidence {
        let anchor = event
            .payload
            .as_object_mut()
            .and_then(|p| p.remove("acp_history_anchor"));
        NativeEventEvidence {
            entry_anchor: anchor.map(|value| value.to_string()),
            topology: None,
        }
    }
    fn capture_native_boundary(
        &self,
        binding: &AgentBindingResolveRequest,
        kind: TimelineBoundaryCaptureKind,
        anchor: Option<String>,
        _first: bool,
        head: Option<&str>,
    ) -> Option<Result<CapturedTimelineBoundary>> {
        Some((|| {
            if let Some(head) = head {
                index(binding, head)?;
            }
            let position = anchor
                .ok_or_else(unavailable)?
                .parse::<Value>()
                .map_err(|_| unavailable())?;
            Ok(CapturedTimelineBoundary {
                kind,
                cursor: cursor(binding, serde_json::from_value(position)?),
            })
        })())
    }
    fn topology(&self) -> Option<TurnTopologyBackend> {
        None
    }
    fn branch_target(&self, _request: BranchTargetRequest) -> Result<String> {
        Err(unavailable())
    }
}

struct Snapshot {
    messages: Vec<Message>,
    checkpoints: Vec<crate::compaction::Checkpoint>,
    checkpoint_issue: Option<HistoryIssue>,
}

struct AcpHistory {
    resident: bool,
    snapshot: tokio::sync::OnceCell<Snapshot>,
    adapter: AcpAdapter,
    binding: AgentBindingResolveRequest,
}

pub(crate) fn native_history(
    adapter: crate::adapter::AcpAdapter,
    binding: AgentBindingResolveRequest,
) -> Arc<dyn NativeHistory> {
    Arc::new(AcpHistory {
        adapter,
        resident: false,
        snapshot: Default::default(),
        binding,
    })
}
impl AcpHistory {
    async fn read_snapshot<T>(
        &self,
        session_checkpoints: bool,
        read: impl FnOnce(
            &[Message],
            &[crate::compaction::Checkpoint],
        ) -> std::result::Result<T, TurnTimelineReadError>,
    ) -> std::result::Result<T, TurnTimelineReadError> {
        let snapshot = self
            .snapshot
            .get_or_try_init(|| async {
                let peer = self
                    .adapter
                    .peers
                    .lock()
                    .await
                    .get(&self.binding.session_id)
                    .cloned();
                if let Some(peer) = peer
                    && peer.state.lock().await.current
                {
                    let state = self.live_snapshot(&peer).await?;
                    return Ok::<_, Error>(Snapshot {
                        messages: state.history.clone(),
                        checkpoints: state.checkpoints.clone(),
                        checkpoint_issue: state.checkpoints_need_replay.then(|| {
                            state.history_error.clone().unwrap_or(HistoryIssue::Pending(
                                "Waiting for native compaction checkpoints",
                            ))
                        }),
                    });
                }
                if self.resident {
                    return Err(unavailable());
                }
                let replay = exited::load(&self.adapter, &self.binding).await?;
                Ok(Snapshot {
                    messages: replay.messages,
                    checkpoints: replay.checkpoints,
                    checkpoint_issue: None,
                })
            })
            .await?;
        if session_checkpoints && let Some(issue) = &snapshot.checkpoint_issue {
            return Err(Error::from(issue.clone()).into());
        }
        read(&snapshot.messages, &snapshot.checkpoints)
    }

    async fn live_snapshot<'a>(
        &self,
        peer: &'a Arc<Peer>,
    ) -> Result<pontia_agent_control::ControlGuard<'a, crate::peer::SessionState>> {
        let state = peer.state.lock().await;
        let identity = crate::identity::decode(&self.binding.client_session_key)?;
        if !state.current || !state.ready || state.closing && !self.resident {
            return Err(pending("Waiting for ACP session initialization"));
        }
        if state.agent.id != identity[0]
            || state.native.as_ref().map(ToString::to_string).as_deref() != Some(&identity[1])
        {
            return Err(identity_error());
        }
        drop(state);
        let load_error = if self.resident {
            None
        } else {
            tokio::time::timeout(std::time::Duration::from_secs(1), peer.load())
                .await
                .map_err(|_| pending("Waiting for ACP session replay"))?
                .err()
        };
        let state = peer.state.lock().await;
        if !state.current || state.replay.is_some() {
            return Err(pending("Waiting for ACP session replay"));
        }
        // Replay validation cannot invalidate messages already observed on this connection.
        // Keep them readable while history_error continues to fence later input.
        let observed_history_survives_invalid_replay = load_error.as_ref().is_some_and(|error| {
            matches!(
                error,
                Error::Conflict {
                    code: "timeline_history_invalid",
                    ..
                }
            )
        }) && state.history_dirty
            && !state.history.is_empty()
            && matches!(state.history_error.as_ref(), Some(HistoryIssue::Invalid(_)));
        if let Some(error) = load_error
            && !observed_history_survives_invalid_replay
        {
            return Err(error);
        }
        if let Some(issue) = &state.history_error
            && !observed_history_survives_invalid_replay
        {
            return Err(issue.clone().into());
        }
        if state.steering_history_pending || !state.interjections.is_empty() {
            return Err(Error::Conflict {
                code: "timeline_pending",
                message: "Waiting for native interjection history".into(),
            });
        }
        Ok(state)
    }

    fn offsets(
        &self,
        turn_id: &str,
        head: &str,
        tail: Option<&str>,
        messages: &[Message],
    ) -> std::result::Result<(usize, usize), TurnTimelineReadError> {
        let total = user_bytes(messages);
        let offset = |cursor: &str| {
            index(&self.binding, cursor)
                .and_then(|anchor| anchor.offset(messages))
                .map_err(|_| TurnTimelineReadError::InvalidRange {
                    turn_id: turn_id.into(),
                    message: "Invalid ACP history cursor".into(),
                })
        };
        let start = offset(head)?;
        let end = tail.map(offset).transpose()?.unwrap_or(total);
        if start > end || end > total {
            return Err(TurnTimelineReadError::InvalidRange {
                turn_id: turn_id.into(),
                message: "ACP replay no longer contains this range".into(),
            });
        }
        Ok((start, end))
    }
}
impl NativeHistory for AcpHistory {
    fn read_session_timeline(
        &self,
        selection: SessionTimelineSelection,
    ) -> HistoryRead<'_, std::result::Result<Vec<TurnTimelineItem>, TurnTimelineReadError>> {
        Box::pin(self.read_snapshot(true, move |messages, checkpoints| {
            let mut items = Vec::new();
            for (number, turn) in selection.turns.iter().enumerate() {
                if !selection.selected_turn_ids.contains(&turn.turn_id) {
                    continue;
                }
                let head = turn.head_cursor.as_deref().ok_or_else(unavailable)?;
                let (start, end) =
                    self.offsets(&turn.turn_id, head, turn.tail_cursor.as_deref(), messages)?;
                let last = number + 1 == selection.turns.len();
                items.extend(render(
                    messages,
                    start,
                    end,
                    Some(&turn.turn_id),
                    Some(last),
                )?);
                // A checkpoint between two Turns belongs on the following page.
                let previous_end = selection.turns[..number]
                    .iter()
                    .rev()
                    .find_map(|t| t.tail_cursor.as_deref())
                    .map(|tail| index(&self.binding, tail)?.offset(messages))
                    .transpose()?
                    .unwrap_or(0);
                items.extend(
                    checkpoints
                        .iter()
                        .filter(|cp| cp.offset >= previous_end && (last || cp.offset < end))
                        .map(|cp| cp.item()),
                );
            }
            if selection.turns.is_empty() {
                items.extend(render(messages, 0, 0, None, Some(true))?);
                items.extend(checkpoints.iter().map(|cp| cp.item()));
            }
            items.sort_by(|a, b| a.item.item_id.cmp(&b.item.item_id));
            Ok(items)
        }))
    }
    fn read_ranges(
        &self,
        ranges: Vec<TurnTimelineRange>,
    ) -> HistoryRead<'_, std::result::Result<Vec<TurnTimelineItem>, TurnTimelineReadError>> {
        Box::pin(self.read_snapshot(false, move |messages, _| {
            let mut items = Vec::new();
            if ranges.is_empty() {
                return render(messages, 0, user_bytes(messages), None, None).map_err(Into::into);
            }
            for range in ranges {
                let (start, end) = self.offsets(
                    &range.turn_id,
                    &range.head_cursor,
                    range.tail_cursor.as_deref(),
                    messages,
                )?;
                items.extend(render(messages, start, end, Some(&range.turn_id), None)?);
            }
            Ok(items)
        }))
    }
    fn recover(
        &self,
        _turns: Vec<TurnHistoryCandidate>,
    ) -> HistoryRead<'_, Result<Vec<RecoveredTurnHistory>>> {
        // Replay has no native Turn IDs. Never guess associations from summaries.
        Box::pin(async { Ok(Vec::new()) })
    }
    fn branch_target(&self, _range: TurnTimelineRange) -> HistoryRead<'_, Result<String>> {
        Box::pin(async { Err(unavailable()) })
    }
}
