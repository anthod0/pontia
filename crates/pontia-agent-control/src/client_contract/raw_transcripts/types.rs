use std::path::PathBuf;

use pontia_core::Error;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentBindingResolveRequest {
    pub client_session_key: String,
    pub id: String,
    pub session_id: String,
    pub client_type: String,
    pub client_session_file: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAgentBinding {
    pub id: String,
    pub client_type: String,
    pub format: String,
    pub path: PathBuf,
    pub fingerprint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineBoundaryCaptureKind {
    Head,
    Tail,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineBoundaryCaptureRequest {
    pub source: ResolvedAgentBinding,
    pub kind: TimelineBoundaryCaptureKind,
    pub native_entry_anchor: Option<String>,
    pub allow_missing_native_entry_anchor: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedTimelineBoundary {
    pub kind: TimelineBoundaryCaptureKind,
    pub cursor: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnTimelineRange {
    pub turn_id: String,
    pub is_first_session_turn: bool,
    pub head_cursor: String,
    pub tail_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnTimelineReadRequest {
    pub source: ResolvedAgentBinding,
    pub ranges: Vec<TurnTimelineRange>,
}

/// All known Turn boundaries, including those outside the selected page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTimelineTurn {
    pub turn_id: String,
    pub head_cursor: Option<String>,
    pub tail_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTimelineSelection {
    pub turns: Vec<SessionTimelineTurn>,
    pub selected_turn_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTimelineReadRequest {
    pub source: ResolvedAgentBinding,
    pub selection: SessionTimelineSelection,
}

#[derive(Debug)]
pub enum TurnTimelineReadError {
    InvalidRange { turn_id: String, message: String },
    Inner(Error),
}

impl std::fmt::Display for TurnTimelineReadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRange { turn_id, message } => {
                write!(
                    formatter,
                    "invalid timeline range for Turn {turn_id}: {message}"
                )
            }
            Self::Inner(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for TurnTimelineReadError {}

impl From<Error> for TurnTimelineReadError {
    fn from(error: Error) -> Self {
        Self::Inner(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnTimelineItem {
    pub turn_id: Option<String>,
    #[serde(flatten)]
    pub item: TimelineItem,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineItem {
    pub item_id: String,
    pub kind: String,
    pub raw_kind: Option<String>,
    pub role: String,
    pub title: Option<String>,
    pub status: Option<String>,
    pub occurred_at: Option<String>,
    pub content_preview: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub managed_tool_use: Option<ManagedToolUse>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedToolUse {
    pub tool_name: String,
    pub input: ManagedToolUseInput,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManagedToolUseInput {
    WebSearch {
        query: String,
    },
    Read {
        path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        start_line: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        end_line: Option<u64>,
    },
    Edit {
        path: String,
        edits_count: u64,
    },
    Write {
        path: String,
    },
    Bash {
        command: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        timeout: Option<u64>,
    },
    FileChanges {
        changes: Vec<ManagedFileChange>,
    },
    Plan {
        entries: Vec<ManagedPlanEntry>,
    },
}

impl ManagedToolUseInput {
    /// Replacement snippets lack file offsets, so each pair gets an unnumbered patch hunk.
    pub fn from_replacements<'a>(
        path: String,
        replacements: impl IntoIterator<Item = Option<(&'a str, &'a str)>>,
    ) -> Self {
        let mut diff = String::new();
        let mut replacements = replacements.into_iter().enumerate();
        while let Some((index, replacement)) = replacements.next() {
            let Some((old, new)) = replacement else {
                return Self::Edit {
                    path,
                    edits_count: (index + 1 + replacements.count()) as u64,
                };
            };
            diff.push_str("@@\n");
            for (prefix, text) in [('-', old), ('+', new)] {
                for line in text.split_terminator('\n') {
                    diff.push(prefix);
                    diff.push_str(line);
                    diff.push('\n');
                }
            }
        }
        if diff.is_empty() {
            return Self::Edit {
                path,
                edits_count: 0,
            };
        }
        Self::FileChanges {
            changes: vec![ManagedFileChange {
                path,
                operation: ManagedFileOperation::Update,
                move_path: None,
                diff,
            }],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedPlanEntry {
    pub content: String,
    pub priority: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedFileChange {
    pub path: String,
    pub operation: ManagedFileOperation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub move_path: Option<String>,
    pub diff: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ManagedFileOperation {
    Add,
    Update,
    Delete,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_hunks_preserve_blank_lines_and_diff_prefixes_in_source_text() {
        let input = ManagedToolUseInput::from_replacements(
            "notes".into(),
            [Some(("-old\r\n\r\n", "+new\r\n")), Some(("", "@@"))],
        );
        let ManagedToolUseInput::FileChanges { changes } = input else {
            panic!("expected file changes");
        };
        assert_eq!(changes[0].diff, "@@\n--old\r\n-\r\n++new\r\n@@\n+@@\n");
    }
}
