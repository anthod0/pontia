use super::{CodexService, string};
use crate::runtime::CodexRuntime;
use pontia_agent_control::{
    PontiaEvent, PontiaEventSource, PontiaEventType, turns::NativeTurnObservation,
};
use pontia_core::{
    Error, Result,
    domain::{EventType, FailureCategory, FailureInfo, SessionState},
};
use serde_json::{Value, json};
use std::collections::HashSet;

pub(super) struct ObservedTurn {
    pub turn: Value,
    pub notification_boundary: u64,
}

impl CodexService {
    pub(super) async fn title_fact(&self, session: &str, title: &Value) -> Result<()> {
        self.event_ingest
            .report_client_fact(
                session,
                None,
                EventType::SessionTitleUpdated,
                json!({"title":title}),
            )
            .await
    }

    pub(super) async fn context_usage_fact(&self, session: &str, usage: &Value) -> Result<()> {
        let (Some(used), Some(max)) = (
            usage["last"]["totalTokens"].as_u64(),
            usage["modelContextWindow"].as_u64().filter(|max| *max > 0),
        ) else {
            return Ok(());
        };
        self.event_ingest
            .report_client_fact(
                session,
                None,
                EventType::SessionContextUsageUpdated,
                json!({"context_usage": {
                    "used_tokens": used,
                    "max_tokens": max,
                    "remaining_tokens": max.saturating_sub(used),
                    "usage_ratio": (used as f64 / max as f64).min(1.0),
                    "confidence": "estimated"
                }}),
            )
            .await?;
        Ok(())
    }

    pub(super) async fn ready(
        &self,
        session: &str,
        runtime: &CodexRuntime,
        thread: &Value,
    ) -> Result<()> {
        runtime.current_guard().await?;
        if thread["status"]["type"] == "systemError" {
            self.system_error(session).await?;
            return Err(Error::Unavailable(
                "Codex thread reported a system error".into(),
            ));
        }
        if thread["canAcceptDirectInput"].as_bool() != Some(true)
            || !matches!(
                thread.pointer("/status/type").and_then(Value::as_str),
                Some("idle" | "active")
            )
        {
            return Err(Error::Unavailable(
                "Codex thread is not ready to accept input".into(),
            ));
        }
        if !self.session_accepts_control(session).await? {
            self.event_ingest.report_client_fact(session, None, EventType::SessionReady,
                json!({"client_session_key":thread["id"],"launch_cwd":thread["cwd"],"client_session_file":thread["path"]})).await?;
        }
        if let Some(title) = thread.get("name") {
            self.title_fact(session, title).await?;
        }
        Ok(())
    }

    pub(super) async fn system_error(&self, session: &str) -> Result<()> {
        let failure = FailureInfo {
            code: Some("systemError".into()),
            ..FailureInfo::from_message("Codex thread reported a system error")
        };
        self.session_error(session, "systemError", &failure).await
    }

    pub(super) async fn session_error(
        &self,
        session: &str,
        reason: &str,
        failure: &FailureInfo,
    ) -> Result<()> {
        if matches!(
            self.queries().session_state(session).await?,
            Some(SessionState::Error | SessionState::Exited)
        ) {
            return Ok(());
        }
        self.event_ingest
            .ingest_pontia_event(PontiaEvent::new(
                session,
                None,
                PontiaEventSource::SystemMonitor,
                "codex",
                PontiaEventType::SessionError,
                json!({"reason":reason,"failure":failure}),
            ))
            .await?;
        Ok(())
    }

    pub(super) async fn turns(
        &self,
        connection: &crate::runtime::protocol::Connection,
        thread: &str,
    ) -> Result<Option<Vec<Value>>> {
        self.observed_turns(connection, thread).await.map(|turns| {
            turns.map(|turns| turns.into_iter().map(|snapshot| snapshot.turn).collect())
        })
    }

    pub(super) async fn observed_turns(
        &self,
        connection: &crate::runtime::protocol::Connection,
        thread: &str,
    ) -> Result<Option<Vec<ObservedTurn>>> {
        let mut cursor = Value::Null;
        let mut seen = HashSet::new();
        let mut turns = Vec::new();
        loop {
            let (response, sequence) = match connection
                .call_observed(
                    "thread/turns/list",
                    json!({"threadId":thread,"cursor":cursor,"limit":100,"sortDirection":"asc","itemsView":"full"}),
                )
                .await
            {
                Ok(response) => response,
                // An unmaterialized thread has not accepted its first user message yet.
                Err(Error::Conflict {
                    code: "codex_thread_not_materialized",
                    ..
                }) if cursor.is_null() => return Ok(None),
                Err(error) => return Err(error),
            };
            let page = response["data"]
                .as_array()
                .ok_or_else(|| Error::Domain("Codex turns/list has no data".into()))?;
            turns.extend(page.iter().cloned().map(|turn| ObservedTurn {
                turn,
                notification_boundary: sequence,
            }));
            cursor = response["nextCursor"].clone();
            if cursor.is_null() {
                break;
            }
            if !seen.insert(cursor.to_string()) {
                return Err(Error::Domain("Codex repeated history cursor".into()));
            }
        }
        Ok(Some(turns))
    }

    pub(super) async fn reconcile_turns(
        &self,
        session: &str,
        runtime: &CodexRuntime,
        turns: &[Value],
    ) -> Result<()> {
        let _current = runtime.current_guard().await?;
        for turn in turns {
            self.turn_fact(session, turn, "snapshot").await?;
        }
        Ok(())
    }

    pub(super) async fn turn_error_notification(
        &self,
        session: &str,
        runtime: &CodexRuntime,
        thread: &str,
        params: &Value,
    ) -> Result<()> {
        let native = string(params, "turnId")?;
        // The error can precede turn/completed. Preserve any native items and timestamps
        // already available before committing the Turn's single terminal fact.
        let connection = runtime.connection().await?;
        let mut turn = match self.turns(&connection, thread).await {
            Ok(turns) => turns.unwrap_or_default().into_iter().find(|turn| turn["id"] == native),
            Err(error) => {
                tracing::warn!(%session, %error, "Could not read Codex turn for error notification");
                None
            }
        }.unwrap_or_else(|| json!({"id":native}));
        turn["status"] = json!("failed");
        turn["error"] = params["error"].clone();
        let _current = runtime.current_guard().await?;
        self.turn_fact(session, &turn, "notification").await
    }

    pub(super) async fn turn_fact(&self, session: &str, turn: &Value, origin: &str) -> Result<()> {
        let native_id = string(turn, "id")?;
        if self.reconcile_compaction_turn(session, turn).await? {
            return Ok(());
        }
        let items = turn["items"].as_array().cloned().unwrap_or_default();
        if turn["status"] != "failed"
            && items.is_empty()
            && !self.native_turns().is_bound(session, native_id).await?
        {
            return Ok(());
        }
        let user_message = items.iter().find(|item| item["type"] == "userMessage");
        let input = user_message
            .and_then(|item| item["content"].as_array())
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|part| part["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            });
        let terminal = match turn["status"].as_str() {
            Some("completed") => Ok(Some(EventType::TurnCompleted)),
            Some("failed") => Ok(Some(EventType::TurnFailed)),
            Some("interrupted") => Ok(Some(EventType::TurnInterrupted)),
            Some("inProgress") => Ok(None),
            _ => Err(Error::Domain("Unknown Codex turn status".into())),
        };
        let final_message = items
            .iter()
            .rev()
            .find(|item| item["type"] == "agentMessage" && item["phase"] == "final_answer")
            .or_else(|| {
                items
                    .iter()
                    .rev()
                    .find(|item| item["type"] == "agentMessage" && item["phase"].is_null())
            });
        self.native_turns()
            .observe_turn(
                session,
                None,
                NativeTurnObservation {
                    native_turn_id: native_id.into(),
                    input_summary: bounded(input.as_deref()),
                    output_summary: bounded(final_message.and_then(|item| item["text"].as_str())),
                    terminal,
                    started_at: turn["startedAt"].clone(),
                    completed_at: turn["completedAt"].clone(),
                    failure: (!turn["error"].is_null()).then(|| turn_failure(&turn["error"])),
                    origin: origin.into(),
                },
            )
            .await
    }
}

fn bounded(text: Option<&str>) -> Option<String> {
    text.map(|text| text.chars().take(200).collect())
}

fn turn_failure(error: &Value) -> FailureInfo {
    use FailureCategory::*;
    let message = error["message"].as_str().unwrap_or("Codex turn failed");
    let mut failure = FailureInfo::from_message(message);
    let info = &error["codexErrorInfo"];
    let code = info
        .as_str()
        .or_else(|| info.as_object()?.keys().next().map(String::as_str));
    let status = code
        .and_then(|code| info.get(code))
        .and_then(|data| data["httpStatusCode"].as_u64());
    failure.category = match (status, code.unwrap_or_default()) {
        (Some(401 | 403), _) | (_, "unauthorized") => Auth,
        (Some(429), _)
        | (
            _,
            "sessionBudgetExceeded"
            | "usageLimitExceeded"
            | "apiKeySpendLimitExceeded"
            | "projectSpendLimitExceeded"
            | "organizationSpendLimitExceeded"
            | "rateLimitExceeded",
        ) => Quota,
        (Some(500..=599), _)
        | (
            _,
            "serverOverloaded"
            | "internalServerError"
            | "flexUnavailable"
            | "policyCapacityUnavailable"
            | "httpConnectionFailed"
            | "responseStreamConnectionFailed"
            | "responseStreamDisconnected"
            | "responseTooManyFailedAttempts",
        ) => Network,
        (
            _,
            "contextWindowExceeded"
            | "modelNotFound"
            | "badRequest"
            | "inferenceHookDenied"
            | "cyberPolicy"
            | "bioPolicy"
            | "misalignmentPolicyViolation"
            | "tooManyDenials",
        ) => Model,
        (_, "activeTurnNotSteerable" | "threadRollbackFailed" | "sandboxError") => Protocol,
        _ => failure.category,
    };
    failure.retryable =
        failure.category == Network || code == Some("rateLimitExceeded") || status == Some(429);
    failure.code = code.map(str::to_owned);
    let mut detail = Vec::new();
    if let Some(text) = failure.detail.take() {
        detail.push(text);
    }
    if let Some(details) = error["additionalDetails"].as_str() {
        detail.push(details.to_owned());
    }
    if info.is_object() {
        detail.push(info.to_string());
    }
    if !detail.is_empty() {
        failure.detail = Some(detail.join("\n"));
    }
    failure
}
