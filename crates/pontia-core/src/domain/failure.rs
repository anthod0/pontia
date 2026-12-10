use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::EventType;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FailureCategory {
    Auth,
    Quota,
    Network,
    Model,
    ClientProcess,
    Protocol,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FailureInfo {
    pub category: FailureCategory,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default)]
    pub retryable: bool,
}

impl FailureInfo {
    pub fn from_message(message: &str) -> Self {
        let message = message.trim();
        let lower = message.to_ascii_lowercase();
        let words: Vec<_> = lower
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .filter(|word| !word.is_empty())
            .collect();
        let has = |word| words.contains(&word);
        let status = |code| {
            words.first() == Some(&code)
                || words
                    .windows(2)
                    .any(|w| matches!(w[0], "http" | "status") && w[1] == code)
        };
        let category = if status("401")
            || has("unauthorized")
            || lower.contains("not logged in")
            || status("403")
            || has("auth_required")
        {
            FailureCategory::Auth
        } else if status("429") || lower.contains("rate limit") || has("quota") || has("billing") {
            FailureCategory::Quota
        } else if status("502")
            || status("503")
            || has("econnreset")
            || has("timeout")
            || lower.contains("timed out")
        {
            FailureCategory::Network
        } else if has("context_length_exceeded")
            || has("context_length")
            || has("max_tokens")
            || lower.contains("prompt too long")
        {
            FailureCategory::Model
        } else {
            FailureCategory::Unknown
        };
        let summary: String = message
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(512)
            .collect();
        let detail = (summary != message)
            .then(|| message[..message.floor_char_boundary(8192.min(message.len()))].to_owned());
        Self {
            category,
            summary,
            detail,
            code: None,
            retryable: category == FailureCategory::Network,
        }
    }

    pub fn from_event(kind: EventType, payload: &Value) -> crate::Result<Option<Self>> {
        let reason = payload["reason"].as_str();
        let process_exit = kind == EventType::SessionExited
            && matches!(
                reason,
                Some("host_exited" | "agent_process_fingerprint_missing" | "acp_runtime_exited")
            );
        let fallback = match kind {
            EventType::SessionError => "Session failed",
            EventType::TurnFailed => "Turn failed",
            EventType::TurnDispatchFailed | EventType::InboxMessageFailed => {
                "Input dispatch failed"
            }
            EventType::SessionExited if process_exit => "Agent process exited",
            EventType::TurnInterrupted | EventType::SessionExited => "",
            _ => return Ok(None),
        };
        let raw = &payload["failure"];
        if raw.get("category").is_some() {
            let mut info: Self = serde_json::from_value(raw.clone())?;
            if let Some(detail) = &mut info.detail {
                detail.truncate(detail.floor_char_boundary(detail.len().min(8192)));
            }
            return Ok(Some(info));
        }
        let message = raw["message"]
            .as_str()
            .or_else(|| raw.as_str())
            .or_else(|| {
                payload["message"]
                    .as_str()
                    .filter(|_| kind != EventType::SessionExited)
            })
            .or_else(|| payload.pointer("/error/message").and_then(Value::as_str))
            .filter(|s| !s.trim().is_empty());
        if fallback.is_empty() && message.is_none() {
            return Ok(None);
        }
        let mut info = Self::from_message(message.unwrap_or_else(|| reason.unwrap_or(fallback)));
        if process_exit
            || matches!(reason, Some("startup_timeout" | "startup_failed"))
                && info.category == FailureCategory::Unknown
        {
            info.category = FailureCategory::ClientProcess;
        } else if matches!(
            kind,
            EventType::TurnDispatchFailed | EventType::InboxMessageFailed
        ) && info.category == FailureCategory::Unknown
        {
            info.category = FailureCategory::Protocol;
        }
        if reason == Some("delivery_uncertain") {
            info.retryable = false;
        }
        info.code = reason.map(str::to_owned);
        Ok(Some(info))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_provider_errors_without_treating_identifiers_as_http_statuses() {
        for (message, category) in [
            ("HTTP 401", FailureCategory::Auth),
            ("429 Too Many Requests", FailureCategory::Quota),
            ("read ECONNRESET", FailureCategory::Network),
            ("context_length_exceeded", FailureCategory::Model),
            ("worker 401 stopped", FailureCategory::Unknown),
            ("job-1503 failed", FailureCategory::Unknown),
        ] {
            assert_eq!(FailureInfo::from_message(message).category, category);
        }
    }
}
