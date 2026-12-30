use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

use super::{TurnTimelineService, TurnTimelineServiceError as Error};
use crate::TurnTimelineItem;
use crate::client_contract::native_history::HistorySource;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageCategory {
    User,
    Assistant,
    ToolCall,
    ToolResult,
    Other,
}

impl MessageCategory {
    fn of(item: &TurnTimelineItem) -> Option<Self> {
        Some(match item.item.kind.as_str() {
            "thinking" => return None,
            "tool_call" => Self::ToolCall,
            "tool_result" => Self::ToolResult,
            _ => match item.item.role.as_str() {
                "user" => Self::User,
                "assistant" => Self::Assistant,
                _ => Self::Other,
            },
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionMessagesQuery {
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    #[serde(default = "default_limit")]
    pub limit: usize,
    #[serde(default = "default_bytes")]
    pub max_bytes: usize,
    #[serde(default = "default_categories")]
    pub categories: Vec<MessageCategory>,
}

fn default_limit() -> usize {
    5
}
fn default_bytes() -> usize {
    24576
}
fn default_categories() -> Vec<MessageCategory> {
    vec![
        MessageCategory::User,
        MessageCategory::Assistant,
        MessageCategory::Other,
    ]
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    anchor_item_id: String,
    history_source: Option<HistorySource>,
    turn_hint: Option<TurnHint>,
}

// Checkpoints have no owning Turn. Save their enclosing scan window so either
// direction can find the same item without restarting at a Session boundary.
#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum TurnHint {
    Turn(String),
    Window { oldest: String, newest: String },
}

impl Cursor {
    fn encode(
        item: &TurnTimelineItem,
        history_source: Option<HistorySource>,
        window: Option<(&str, &str)>,
    ) -> String {
        let value = Self {
            anchor_item_id: item.item.item_id.clone(),
            history_source,
            turn_hint: item.turn_id.clone().map(TurnHint::Turn).or_else(|| {
                window.map(|(oldest, newest)| TurnHint::Window {
                    oldest: oldest.into(),
                    newest: newest.into(),
                })
            }),
        };
        format!(
            "v1:{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&value).expect("serializable cursor"))
        )
    }

    fn decode(raw: &str) -> Result<Self, Error> {
        raw.strip_prefix("v1:")
            .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok())
            .and_then(|s| serde_json::from_slice(&s).ok())
            .ok_or_else(|| Error::InvalidQuery("invalid message cursor".into()))
    }
}

#[derive(Debug, Serialize)]
pub struct SessionMessagesPage {
    pub session_id: String,
    pub items: Vec<TurnTimelineItem>,
    pub has_more: bool,
    pub next: Option<SessionMessagesQuery>,
    pub first_cursor: Option<String>,
    pub last_cursor: Option<String>,
}

fn preview(content: &mut String, category: MessageCategory) {
    let limit = match category {
        MessageCategory::User | MessageCategory::Assistant => 4096,
        MessageCategory::ToolResult => 2048,
        _ => 1024,
    };
    if content.len() <= limit {
        return;
    }
    let budget = limit - '…'.len_utf8();
    if category == MessageCategory::ToolResult {
        let head = content.floor_char_boundary(budget * 2 / 5);
        let tail = content.ceil_char_boundary(content.len() - (budget - budget * 2 / 5));
        content.replace_range(head..tail, "…");
    } else {
        content.truncate(content.floor_char_boundary(budget));
        content.push('…');
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionItemQuery {
    pub session_id: String,
    pub item_id: String,
    #[serde(default)]
    pub offset: usize,
    #[serde(default = "default_chunk")]
    pub max_bytes: usize,
}

fn default_chunk() -> usize {
    32768
}

#[derive(Debug, Serialize)]
pub struct SessionItemChunk {
    pub item_id: String,
    pub content: String,
    pub offset: usize,
    pub total_bytes: usize,
    pub next_offset: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum SessionMessagesRead {
    Page(SessionMessagesQuery),
    Item(SessionItemQuery),
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum SessionMessagesResult {
    Page(SessionMessagesPage),
    Item(SessionItemChunk),
}

const TURN_BATCH: usize = 8;
const MAX_SCAN: usize = 1024;

impl TurnTimelineService {
    pub async fn read_messages(
        &self,
        input: SessionMessagesRead,
    ) -> Result<SessionMessagesResult, Error> {
        match input {
            SessionMessagesRead::Page(query) => {
                self.messages(query).await.map(SessionMessagesResult::Page)
            }
            SessionMessagesRead::Item(query) => self
                .message_item(query)
                .await
                .map(SessionMessagesResult::Item),
        }
    }

    pub async fn messages(
        &self,
        query: SessionMessagesQuery,
    ) -> Result<SessionMessagesPage, Error> {
        if !(1..=100).contains(&query.limit)
            || !(1024..=131072).contains(&query.max_bytes)
            || query.categories.is_empty()
            || (query.before.is_some() && query.after.is_some())
        {
            return Err(Error::InvalidQuery("expected one cursor at most, limit 1–100, max_bytes 1024–131072 and nonempty categories".into()));
        }
        let forward = query.after.is_some();
        let cursor = query
            .before
            .as_ref()
            .or(query.after.as_ref())
            .map(|s| Cursor::decode(s))
            .transpose()?;
        let mut service = self.request_scope();
        service.require_source = true;
        service.history_source = cursor.as_ref().and_then(|c| c.history_source);
        let turns = service.prepare_turns(&query.session_id).await?;
        let mut ordered: Vec<_> = turns.iter().collect();
        if !forward {
            ordered.reverse();
        }
        if let Some(turn) = cursor.as_ref().and_then(|c| c.turn_hint.as_ref()) {
            let turn = match turn {
                TurnHint::Turn(id) => id,
                TurnHint::Window { oldest, newest } => {
                    if forward {
                        oldest
                    } else {
                        newest
                    }
                }
            };
            let index = ordered
                .iter()
                .position(|t| t.turn_id == *turn)
                .ok_or(Error::TurnNotFound)?;
            ordered.drain(..index);
        }
        let mut anchor = cursor.map(|c| c.anchor_item_id);
        let mut items = Vec::new();
        let mut first_window = None;
        let mut last_window = None;
        let mut bytes = 0;
        let mut more = false;
        // An empty Session can still contain unowned compaction checkpoints.
        let mut batches = ordered.chunks(TURN_BATCH);
        let mut scanned = 0;
        'scan: loop {
            let batch = batches.next().unwrap_or_default();
            let mut selected = batch.to_vec();
            if !forward {
                selected.reverse();
            }
            let window = selected
                .first()
                .zip(selected.last())
                .map(|(a, b)| (a.turn_id.as_str(), b.turn_id.as_str()));
            let mut entries = service
                .read_batch(&query.session_id, &turns, selected)
                .await?;
            if !forward {
                entries.reverse();
            }
            for mut entry in entries {
                if let Some(id) = &anchor {
                    if *id == entry.item.item_id {
                        anchor = None;
                    }
                    continue;
                }
                let Some(category) = MessageCategory::of(&entry) else {
                    continue;
                };
                if !query.categories.contains(&category) {
                    continue;
                }
                if items.len() == query.limit || bytes >= query.max_bytes {
                    more = true;
                    break 'scan;
                }
                entry.item.managed_tool_use = None;
                preview(&mut entry.item.content_preview, category);
                let size = serde_json::to_vec(&entry)
                    .expect("serializable timeline item")
                    .len();
                if !items.is_empty() && bytes + size > query.max_bytes {
                    more = true;
                    break 'scan;
                }
                bytes += size;
                if items.is_empty() {
                    first_window = window;
                }
                last_window = window;
                items.push(entry);
            }
            scanned += batch.len();
            if scanned == ordered.len() {
                break;
            }
            if items.len() == query.limit || bytes >= query.max_bytes {
                more = true;
                break;
            }
            if scanned >= MAX_SCAN {
                if items.is_empty() {
                    return Err(Error::InvalidQuery("message scan limit reached".into()));
                }
                more = true;
                break;
            }
        }
        if anchor.is_some() {
            return Err(Error::InvalidQuery(
                "message cursor anchor unavailable".into(),
            ));
        }
        if !forward {
            items.reverse();
            std::mem::swap(&mut first_window, &mut last_window);
        }
        let first_cursor = items
            .first()
            .map(|i| Cursor::encode(i, service.history_source, first_window));
        let last_cursor = items
            .last()
            .map(|i| Cursor::encode(i, service.history_source, last_window));
        let session_id = query.session_id.clone();
        let next = more.then(|| SessionMessagesQuery {
            before: if forward { None } else { first_cursor.clone() },
            after: if forward { last_cursor.clone() } else { None },
            ..query
        });
        Ok(SessionMessagesPage {
            session_id,
            items,
            has_more: more,
            next,
            first_cursor,
            last_cursor,
        })
    }

    pub async fn message_item(&self, query: SessionItemQuery) -> Result<SessionItemChunk, Error> {
        if query.max_bytes == 0 {
            return Err(Error::InvalidQuery(
                "chunk max_bytes must be positive".into(),
            ));
        }
        let mut service = self.request_scope();
        service.require_source = true;
        let turns = service.prepare_turns(&query.session_id).await?;
        let mut batches = turns.rchunks(TURN_BATCH);
        loop {
            let batch = batches.next().unwrap_or_default();
            let entries = service
                .read_batch(&query.session_id, &turns, batch.iter().collect())
                .await?;
            if let Some(entry) = entries
                .into_iter()
                .find(|e| e.item.item_id == query.item_id && MessageCategory::of(e).is_some())
            {
                let text = entry.item.content_preview;
                if query.offset > text.len() {
                    return Err(Error::InvalidQuery("offset exceeds item length".into()));
                }
                let offset = text.floor_char_boundary(query.offset);
                let end = text
                    .floor_char_boundary(offset.saturating_add(query.max_bytes).min(text.len()));
                if end == offset && offset < text.len() {
                    return Err(Error::InvalidQuery(
                        "chunk max_bytes is smaller than the next UTF-8 character".into(),
                    ));
                }
                return Ok(SessionItemChunk {
                    item_id: query.item_id,
                    content: text[offset..end].into(),
                    offset,
                    total_bytes: text.len(),
                    next_offset: (end < text.len()).then_some(end),
                });
            }
            if batches.len() == 0 {
                break;
            }
        }
        Err(Error::ItemNotFound)
    }

    pub async fn final_assistant_reply(
        &self,
        session_id: &str,
        turn_id: &str,
    ) -> Result<Option<String>, Error> {
        let mut service = self.request_scope();
        service.require_source = true;
        let turns = service.prepare_turns(session_id).await?;
        let turn = turns
            .iter()
            .find(|t| t.turn_id == turn_id)
            .ok_or(Error::TurnNotFound)?;
        let entries = service
            .read_selected_turns(session_id, &turns, &[turn])
            .await?;
        Ok(entries
            .into_iter()
            .rev()
            .find(|i| {
                i.turn_id.as_deref() == Some(turn_id)
                    && i.item.kind == "assistant"
                    && !i.item.content_preview.trim().is_empty()
            })
            .map(|i| i.item.content_preview))
    }
}
