use pontia_agent_control::{
    ClientControlStore, EventIngestService,
    client_contract::{
        ClientExitMode, ClientExitOutcome, ClientOperation, ClientSession, ClientSessionDetails,
        DeliveryOperation, InputPayload, SessionCreationOption,
        history::{RecoveredTurnHistory, TurnHistoryCandidate},
        native_history::{HistoryRead, NativeHistory},
        raw_transcripts::{
            AgentBindingResolveRequest, SessionTimelineSelection, TurnTimelineItem,
            TurnTimelineRange, TurnTimelineReadError,
        },
    },
    control::InputReceipt,
    runtime::ControlTarget,
};
use pontia_core::Result;
use pontia_runtime::{RuntimeStartRequest, RuntimeStartResult};
use serde_json::json;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Default)]
pub struct Client {
    pub launches: Mutex<Vec<RuntimeStartRequest>>,
    pub exits: Mutex<Vec<String>>,
}

impl ClientSession for Client {
    fn creation_options(&self) -> ClientOperation<'_, Option<Vec<SessionCreationOption>>> {
        Box::pin(async {
            Ok(Some(vec![SessionCreationOption {
                supports_yolo: true,
                client_type: "acp".into(),
                client_key: "kiro".into(),
                id: "kiro".into(),
                name: "kiro".into(),
                metadata: json!({"acp_agent_id":"kiro"}),
                model_catalog_key: None,
                version: None,
            }]))
        })
    }
    fn provision<'a>(
        &'a self,
        _: EventIngestService,
        _: &'a Path,
        request: RuntimeStartRequest,
    ) -> ClientOperation<'a, Option<RuntimeStartResult>> {
        self.launches.lock().unwrap().push(request);
        Box::pin(async { Ok(None) })
    }
    fn start_turn<'a>(
        &'a self,
        _: EventIngestService,
        _: &'a ControlTarget,
        _: &'a InputPayload,
        _: Option<&'a str>,
    ) -> DeliveryOperation<'a, InputReceipt> {
        unreachable!("the fixture leaves input queued")
    }
    fn exit<'a>(
        &'a self,
        _: EventIngestService,
        target: &'a ControlTarget,
        _: ClientExitMode,
    ) -> ClientOperation<'a, ClientExitOutcome> {
        self.exits.lock().unwrap().push(target.session_id.clone());
        Box::pin(async { Ok(ClientExitOutcome::Requested) })
    }
    fn available<'a>(&'a self, _: ClientControlStore, _: &'a str) -> ClientOperation<'a, bool> {
        Box::pin(async { Ok(false) })
    }
    fn details<'a>(
        &'a self,
        _: ClientControlStore,
        _: &'a str,
    ) -> ClientOperation<'a, ClientSessionDetails> {
        Box::pin(async { Ok(ClientSessionDetails { data: json!({}) }) })
    }
    fn native_history(
        &self,
        _: ClientControlStore,
        _: AgentBindingResolveRequest,
    ) -> Option<Arc<dyn NativeHistory>> {
        Some(Arc::new(History))
    }
}

struct History;
pub fn reply() -> String {
    format!("  first line\n{}\n", "结果".repeat(1024))
}
fn items(turn: String) -> Vec<TurnTimelineItem> {
    let messages = [
        ("assistant", reply()),
        ("thinking", "private".into()),
        ("tool_result", "tool".into()),
        ("assistant", "  ".into()),
    ];
    messages
        .into_iter()
        .enumerate()
        .map(|(id, (kind, text))| {
            serde_json::from_value(json!({
                "turn_id": turn, "item_id": id.to_string(), "role": "assistant",
                "kind": kind, "content_preview": text,
            }))
            .unwrap()
        })
        .collect()
}
impl NativeHistory for History {
    fn read_ranges(
        &self,
        ranges: Vec<TurnTimelineRange>,
    ) -> HistoryRead<'_, std::result::Result<Vec<TurnTimelineItem>, TurnTimelineReadError>> {
        Box::pin(async move { Ok(ranges.into_iter().flat_map(|r| items(r.turn_id)).collect()) })
    }
    fn read_session_timeline(
        &self,
        selection: SessionTimelineSelection,
    ) -> HistoryRead<'_, std::result::Result<Vec<TurnTimelineItem>, TurnTimelineReadError>> {
        Box::pin(async move {
            Ok(selection
                .selected_turn_ids
                .into_iter()
                .flat_map(items)
                .collect())
        })
    }
    fn recover(
        &self,
        _: Vec<TurnHistoryCandidate>,
    ) -> HistoryRead<'_, Result<Vec<RecoveredTurnHistory>>> {
        Box::pin(async { Ok(vec![]) })
    }
    fn branch_target(&self, _: TurnTimelineRange) -> HistoryRead<'_, Result<String>> {
        unreachable!()
    }
}
