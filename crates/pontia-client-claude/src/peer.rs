use crate::transport::Connection;
use pontia_agent_control::{ControlGuard, ControlMutex};
use pontia_agent_control::{EventIngestService, PontiaEvent, PontiaEventSource, PontiaEventType};
use pontia_core::{Error, Result};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, RwLock},
};
use tokio::sync::watch;

pub(crate) struct Input {
    pub id: String,
    pub turn: Option<String>,
    pub sequence: u64,
    pub questions: crate::tool_use::Questions,
}
#[derive(Default)]
pub(crate) struct State {
    pub attached: bool,
    pub unavailable: Option<String>,
    pub retry_reason: Option<String>,
    pub closing: bool,
    pub closed: bool,
    pub closed_anchor: Option<String>,
    pub native: Option<String>,
    pub input: Option<Input>,
    pub cache_write: Option<watch::Sender<()>>,
    pub interactions: HashMap<String, crate::interactions::PendingInteraction>,
}

impl pontia_agent_control::ControlState for State {
    type Snapshot = (Option<String>, bool, bool, bool);
    fn control_snapshot(&self) -> Self::Snapshot {
        (
            self.unavailable
                .clone()
                .or_else(|| self.retry_reason.clone()),
            self.closed || self.closing || self.unavailable.is_some(),
            self.native.is_some(),
            self.attached,
        )
    }
}

// A new input can trigger automatic compaction. Wait for the terminal snapshot
// before handing control back to the SDK, without holding the peer state lock.
pub(crate) async fn lock_after_cache_write(state: &ControlMutex<State>) -> ControlGuard<'_, State> {
    loop {
        let mut guard = state.lock().await;
        let Some(pending) = guard.cache_write.clone() else {
            return guard;
        };
        if pending.is_closed() {
            guard.cache_write = None;
            return guard;
        }
        drop(guard);
        pending.closed().await;
    }
}

pub(crate) struct Peer {
    pub session: String,
    pub runtime: String,
    pub cwd: PathBuf,
    pub config_dir: PathBuf,
    pub model: Option<String>,
    pub resume: Option<String>,
    pub native_session_id: Option<String>,
    pub state: ControlMutex<State>,
    pub interactions: pontia_agent_control::interactions::InteractionService,
    pub connection: RwLock<Option<Arc<Connection>>>,
}
impl Peer {
    pub async fn start(
        self: &Arc<Self>,
        events: &EventIngestService,
        root: &std::path::Path,
        script: &std::path::Path,
        environment: &std::collections::BTreeMap<String, String>,
        reasoning_effort: Option<&str>,
    ) -> Result<()> {
        self.runtime_event(events, PontiaEventType::RuntimeStarting, json!({}))
            .await?;
        match crate::transport::launch(self, root, script, environment, reasoning_effort, events)
            .await
        {
            Ok(()) => Ok(()),
            Err(error) => {
                self.runtime_event(
                    events,
                    PontiaEventType::RuntimeExited,
                    json!({"reason":"host_start_failed"}),
                )
                .await?;
                Err(error)
            }
        }
    }

    pub async fn unavailable(&self, connection: &Arc<Connection>, reason: &str) {
        let mut state = self.state.lock().await;
        if reason == "control_connection_lost"
            && !self
                .connection()
                .is_ok_and(|current| Arc::ptr_eq(&current, connection))
        {
            return;
        }
        if !state.closed
            && (state.unavailable.is_none()
                || (reason == "host_unavailable"
                    && state.unavailable.as_deref() == Some("control_connection_lost")))
        {
            state.unavailable = Some(reason.into());
        }
        if reason == "control_connection_lost" {
            state.attached = false;
            let pending = state
                .interactions
                .keys()
                .map(|id| (self.session.clone(), id.clone()))
                .collect();
            self.interactions.await_reconnect(pending).await;
        } else {
            crate::interactions::expire_all(self, &mut state).await;
        }
    }
    pub fn connection(&self) -> Result<Arc<Connection>> {
        self.connection
            .read()
            .unwrap()
            .clone()
            .ok_or_else(|| Error::Unavailable("Claude Code host is unavailable".into()))
    }
    pub async fn runtime_event(
        &self,
        events: &EventIngestService,
        kind: PontiaEventType,
        mut data: Value,
    ) -> Result<()> {
        data["runtime_id"] = json!(self.runtime);
        data["role"] = json!("claude_sdk_host");
        if kind == PontiaEventType::RuntimeExited {
            let state = self.state.lock().await;
            if state.closed
                && let Some(input) = &state.input
            {
                data["claude_closed_input"] = json!(input.id);
                data["claude_closed_history_anchor"] = json!(state.closed_anchor);
            }
        }
        events
            .ingest_pontia_event(PontiaEvent::new(
                &self.session,
                None,
                PontiaEventSource::RuntimeManager,
                "claude-agent",
                kind,
                data,
            ))
            .await?;
        Ok(())
    }
    pub async fn event(
        &self,
        events: &EventIngestService,
        host: &str,
        params: &Value,
        stale: bool,
    ) -> Result<Value> {
        let event = &params["event"];
        let mut state = self.state.lock().await;
        if let Some(report) = crate::reports::HostReport::parse(host, params)? {
            return self.report(events, &mut state, host, report, stale).await;
        }
        if stale
            && !matches!(
                event["kind"].as_str(),
                Some("interaction_requested" | "interaction_settled")
            )
        {
            return Err(Error::StateConflict(
                "Claude host sequence already processed".into(),
            ));
        }
        match event["kind"].as_str() {
            Some("interaction_requested" | "interaction_settled") => {
                return crate::interactions::event(self, &mut state, host, params).await;
            }
            Some("closed") => {
                state.closed = true;
                state.retry_reason = None;
                state.closed_anchor = event["history_anchor"].as_str().map(str::to_owned);
                crate::interactions::expire_all(self, &mut state).await;
            }
            Some("unavailable") => {
                // Keep only the host's bounded diagnostics, never SDK payloads or credentials.
                state.unavailable = Some(field(event, "reason")?.into());
                crate::interactions::expire_all(self, &mut state).await;
                tracing::warn!(session = %self.session, reason = ?state.unavailable, result = ?event.get("result"), "Claude Code execution unavailable");
            }
            Some("retry") => {
                state.retry_reason = match event["reason"].as_str() {
                    Some(reason @ ("authentication_failed_retrying" | "api_request_retrying")) => {
                        Some(reason.into())
                    }
                    None if event["reason"].is_null() => None,
                    _ => return Err(invalid()),
                };
            }
            Some("text" | "reasoning" | "input" | "tool" | "tool_progress" | "tool_result") => {
                if state.closed {
                    return Err(invalid());
                }
                let input = state.input.as_mut().ok_or_else(invalid)?;
                if event["input_id"] != input.id {
                    return Err(invalid());
                }
                crate::output::publish(events, self, input, event).await?;
            }
            _ => return Err(invalid()),
        }
        Ok(json!({"accepted":true}))
    }
}
pub(crate) fn field<'a>(value: &'a Value, name: &str) -> Result<&'a str> {
    value[name]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(invalid)
}
pub(crate) fn invalid() -> Error {
    Error::Domain("Claude Code fact is invalid or unassociated".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancelled_command_leaves_pending_snapshot_for_the_next_command() {
        let (pending, writing) = watch::channel(());
        let state = ControlMutex::new(
            State {
                cache_write: Some(pending),
                ..State::default()
            },
            "session",
            None,
        );
        for _ in 0..2 {
            let mut waiting = std::pin::pin!(lock_after_cache_write(&state));
            tokio::select! {
                biased;
                _ = &mut waiting => panic!("advanced before the snapshot finished"),
                () = std::future::ready(()) => {}
            }
            tokio::select! {
                biased;
                _ = state.lock() => {},
                () = std::future::ready(()) => panic!("cancelled command retained the state lock"),
            }
        }
        drop(writing);
        assert!(lock_after_cache_write(&state).await.cache_write.is_none());
    }
}
