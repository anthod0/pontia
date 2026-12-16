mod exited;
mod render;
mod replay;
mod snapshot;
#[cfg(test)]
mod tests;

use pontia_agent_control::client_contract::raw_transcripts::AgentBindingResolveRequest;
use pontia_core::{Error, Result};
use serde_json::{Value, json};

pub(crate) use replay::{Message, Replay, append, collect, comparison_view, user_bytes};
pub(crate) use snapshot::native_history;

pub(crate) fn unavailable() -> Error {
    Error::Unavailable("ACP history requires a current successful session/load".into())
}

#[derive(Clone)]
pub(crate) enum HistoryIssue {
    Pending(&'static str),
    ReattachedPrompt,
    LoadFailed(String),
    Invalid(&'static str),
    IdentityMismatch,
}

impl From<HistoryIssue> for Error {
    fn from(issue: HistoryIssue) -> Self {
        match issue {
            HistoryIssue::Pending(reason) => pending(reason),
            HistoryIssue::ReattachedPrompt => {
                pending("Waiting for the reattached ACP prompt to finish before session/load")
            }
            HistoryIssue::LoadFailed(message) => Error::Conflict {
                code: "timeline_source_retryable",
                message,
            },
            HistoryIssue::Invalid(reason) => Error::Conflict {
                code: "timeline_history_invalid",
                message: reason.into(),
            },
            HistoryIssue::IdentityMismatch => identity_error(),
        }
    }
}

pub(crate) fn pending(message: &str) -> Error {
    Error::Conflict {
        code: "timeline_pending",
        message: message.into(),
    }
}

pub(crate) fn identity_error() -> Error {
    Error::Conflict {
        code: "timeline_source_identity_mismatch",
        message: "ACP native Session identity changed".into(),
    }
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub(crate) enum Anchor {
    Bytes(usize),
    Prompt { prompt: usize },
}

impl Anchor {
    fn offset(self, messages: &[Message]) -> Result<usize> {
        match self {
            Self::Bytes(n) => Ok(n),
            Self::Prompt { prompt } => {
                let mut offset = 0;
                let mut next = 0;
                for message in messages.iter().filter(|m| m.role == "user") {
                    if let Some(index) = message.prompt {
                        if index == prompt {
                            return Ok(offset);
                        }
                        next = index + 1;
                    }
                    offset += message.text.len();
                }
                (next == prompt).then_some(offset).ok_or_else(unavailable)
            }
        }
    }
}

fn cursor(binding: &AgentBindingResolveRequest, index: Anchor) -> String {
    json!([
        "acp-replay-v1",
        binding.id,
        binding.client_session_key,
        index
    ])
    .to_string()
}
fn index(binding: &AgentBindingResolveRequest, value: &str) -> Result<Anchor> {
    let parsed: Value = serde_json::from_str(value)?;
    let index: Anchor = serde_json::from_value(parsed[3].clone()).map_err(|_| unavailable())?;
    if cursor(binding, index) != value {
        return Err(unavailable());
    }
    Ok(index)
}
