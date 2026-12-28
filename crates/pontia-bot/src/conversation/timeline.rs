use pontia_agent_control::queries::{OwnedSession, TimePage};
use pontia_core::delivery::DeliveryTarget;
use pontia_core::{Error, Result, domain::EventType};
use serde::{Deserialize, Serialize};

use super::{APPLICATION_ID, ConversationService, Notice};
use crate::{
    identity::BotRole,
    messages::{BotMessage, TimedMessage},
    records::Bot,
};

pub const NOTICE_EVENTS: &[EventType] = &[
    EventType::TurnFailed,
    EventType::TurnDispatchFailed,
    EventType::SessionError,
    EventType::SessionExited,
];

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TimelineEntry {
    PeerMessage(super::peer::PeerMessage),
    TriggerEvent(TriggerEventEntry),
    Workflow(WorkflowEntry),
    #[serde(untagged)]
    Message(BotMessage),
    #[serde(untagged)]
    Notice(Notice),
}

#[derive(Serialize)]
pub struct WorkflowEntry {
    #[serde(skip)]
    pub(crate) timeline_ms: i64,
    pub id: String,
    pub workflow_id: String,
    pub title: String,
    pub state: String,
    pub failure: Option<WorkflowFailureSummary>,
    pub created_at: String,
}

#[derive(Serialize)]
pub struct WorkflowFailureSummary {
    pub summary: String,
}

struct TimedEntry {
    ms: i64,
    entry: TimelineEntry,
}

impl TimedEntry {
    fn key(&self) -> (i64, &str) {
        let id = match &self.entry {
            TimelineEntry::PeerMessage(m) => &m.id,
            TimelineEntry::Message(m) => &m.id,
            TimelineEntry::Notice(n) => &n.id,
            TimelineEntry::TriggerEvent(e) => &e.id,
            TimelineEntry::Workflow(w) => &w.workflow_id,
        };
        (self.ms, id)
    }
}

impl From<super::peer::PeerMessage> for TimedEntry {
    fn from(message: super::peer::PeerMessage) -> Self {
        Self {
            ms: message.timeline_ms,
            entry: TimelineEntry::PeerMessage(message),
        }
    }
}

impl From<TimedMessage> for TimedEntry {
    fn from(row: TimedMessage) -> Self {
        Self {
            ms: row.timeline_ms,
            entry: TimelineEntry::Message(row.message),
        }
    }
}

#[derive(Serialize, sqlx::FromRow)]
pub struct TriggerEventEntry {
    #[serde(skip)]
    pub(crate) timeline_ms: i64,
    pub id: String,
    pub trigger_id: Option<String>,
    pub trigger_name: String,
    pub source_kind: String,
    pub note: Option<String>,
    pub event_kind: String,
    pub summary: String,
    pub payload: sqlx::types::Json<serde_json::Value>,
    pub delivery_status: String,
    pub delivery_error: Option<String>,
    pub created_at: String,
}

pub(crate) async fn trigger_page<'a>(
    db: impl sqlx::SqliteExecutor<'a>,
    target: &DeliveryTarget,
    page: TimePage<'_>,
    limit: u32,
    anchor: Option<&str>,
) -> Result<Vec<TriggerEventEntry>> {
    let DeliveryTarget::Application {
        application_id,
        target_id,
    } = target
    else {
        return Ok(vec![]);
    };
    let mut query = sqlx::QueryBuilder::new(
        "SELECT timeline_ms,event_id AS id,trigger_id,trigger_name,source_kind,note,
        event_kind,summary,payload,delivery_status,delivery_error,occurred_at AS created_at
        FROM trigger_events WHERE event_kind!='suppressed' AND target_kind='application' AND target_application_id=",
    );
    query
        .push_bind(application_id)
        .push(" AND target_id=")
        .push_bind(target_id);
    if let Some(id) = anchor {
        query.push(" AND event_id=").push_bind(id);
    }
    let after = matches!(page, TimePage::After(..));
    if let TimePage::Before(ms, id) | TimePage::After(ms, id) = page {
        query
            .push(" AND (timeline_ms,event_id)")
            .push(if after { ">(" } else { "<(" })
            .push_bind(ms)
            .push(",")
            .push_bind(id)
            .push(")");
    }
    query
        .push(if after {
            " ORDER BY timeline_ms,event_id LIMIT "
        } else {
            " ORDER BY timeline_ms DESC,event_id DESC LIMIT "
        })
        .push_bind(limit);
    Ok(query.build_query_as().fetch_all(db).await?)
}

impl From<TriggerEventEntry> for TimedEntry {
    fn from(event: TriggerEventEntry) -> Self {
        Self {
            ms: event.timeline_ms,
            entry: TimelineEntry::TriggerEvent(event),
        }
    }
}

impl From<Notice> for TimedEntry {
    fn from(notice: Notice) -> Self {
        Self {
            ms: notice.timeline_ms,
            entry: TimelineEntry::Notice(notice),
        }
    }
}

impl From<pontia_workflow::TargetWorkflowTimelineEntry> for TimedEntry {
    fn from(row: pontia_workflow::TargetWorkflowTimelineEntry) -> Self {
        Self {
            ms: row.timeline_ms,
            entry: TimelineEntry::Workflow(row.into()),
        }
    }
}

impl From<pontia_workflow::TargetWorkflowTimelineEntry> for WorkflowEntry {
    fn from(row: pontia_workflow::TargetWorkflowTimelineEntry) -> Self {
        Self {
            timeline_ms: row.timeline_ms,
            id: row.workflow_id.clone(),
            workflow_id: row.workflow_id,
            title: row.title,
            state: row.state,
            failure: row
                .failure_message
                .map(|summary| WorkflowFailureSummary { summary }),
            created_at: row.created_at,
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    bot: String,
    session: Option<String>,
    ms: i64,
    id: String,
}

#[derive(Serialize)]
pub struct TimelinePage {
    generation_notice: Option<Notice>,
    bot: Bot,
    status: super::WorkStatus,
    notice_session_id: Option<String>,
    file_link_session: Option<OwnedSession>,
    entries: Vec<TimelineEntry>,
    open_todo_count: i64,
    main_open_todo_count: i64,
    next_before: Option<String>,
}

impl ConversationService {
    pub async fn timeline(
        &self,
        bot_id: &str,
        before: Option<&str>,
        around: Option<&str>,
        limit: u32,
    ) -> Result<TimelinePage> {
        if !(1..=100).contains(&limit) {
            return Err(Error::Domain("limit must be between 1 and 100".into()));
        }
        if before.is_some() && around.is_some() {
            return Err(Error::Domain("Choose either before or around".into()));
        }
        let activity = self.activity(bot_id);
        let _reply = activity.reply.lock().await;
        let _recording = activity.recording.lock().await;
        let bot = self.records.get(bot_id).await?;
        let (rows, more) = if let Some(anchor_id) = around {
            self.around(&bot, anchor_id, limit).await?
        } else {
            let cursor = before
                .map(|value| -> Result<Cursor> {
                    let invalid = || Error::Domain("Invalid Bot timeline cursor".into());
                    let cursor: Cursor = serde_json::from_str(value).map_err(|_| invalid())?;
                    if cursor.bot != bot_id || cursor.id.is_empty() {
                        return Err(invalid());
                    }
                    if cursor.session != bot.current_session_id {
                        return Err(Error::Conflict {
                            code: "bot_timeline_reset",
                            message: "The Bot Session has changed".into(),
                        });
                    }
                    Ok(cursor)
                })
                .transpose()?;
            let bound = cursor
                .as_ref()
                .map_or(TimePage::Latest, |c| TimePage::Before(c.ms, &c.id));
            let mut rows = self.timeline_rows(&bot, bound, limit + 1).await?;
            let more = rows.len() > limit as usize;
            rows.truncate(limit as usize);
            rows.reverse();
            (rows, more)
        };
        let next_before = if more {
            let (ms, id) = rows[0].key();
            Some(serde_json::to_string(&Cursor {
                bot: bot_id.into(),
                session: bot.current_session_id.clone(),
                ms,
                id: id.into(),
            })?)
        } else {
            None
        };
        let status = self.work_status(&bot, &activity).await?;
        let (open_todo_count, main_open_todo_count) =
            self.messages.open_todo_counts(bot_id).await?;
        Ok(TimelinePage {
            generation_notice: None,
            open_todo_count,
            main_open_todo_count,
            notice_session_id: bot.current_session_id.clone(),
            file_link_session: self
                .control
                .queries()
                .latest_owned_session(APPLICATION_ID, &BotRole::Bot.bot_reference_prefix(bot_id))
                .await?,
            bot,
            status,
            entries: rows.into_iter().map(|row| row.entry).collect(),
            next_before,
        })
    }

    /// Entries around a timeline item.
    async fn around(&self, bot: &Bot, id: &str, limit: u32) -> Result<(Vec<TimedEntry>, bool)> {
        let anchor = if let Some(row) = self
            .messages
            .timeline_message(Some(&bot.bot_id), id)
            .await?
        {
            Some(TimedEntry::from(row))
        } else if let Some(event) = trigger_page(
            &self.control.db(),
            &DeliveryTarget::bot(&bot.bot_id),
            TimePage::Latest,
            1,
            Some(id),
        )
        .await?
        .pop()
        {
            Some(TimedEntry::from(event))
        } else if let Some(peer) = super::peer::peer_page(
            &self.control.db(),
            super::peer::PeerScope::Bot(&bot.bot_id),
            TimePage::Latest,
            1,
            Some(id),
        )
        .await?
        .pop()
        {
            Some(TimedEntry::from(peer))
        } else {
            super::failures::page(
                &self.control.db(),
                &bot.bot_id,
                None,
                TimePage::Latest,
                1,
                Some(id),
            )
            .await?
            .pop()
            .map(TimedEntry::from)
        };
        let anchor = match (anchor, &self.workflows) {
            (Some(anchor), _) => Some(anchor),
            (None, Some(workflows)) => workflows
                .target_workflow_timeline_entry(&DeliveryTarget::bot(&bot.bot_id), id)
                .await
                .map_err(workflow_query_error)?
                .map(TimedEntry::from),
            (None, None) => None,
        }
        .ok_or_else(|| Error::NotFound("Bot timeline entry not found".into()))?;

        let (ms, id) = anchor.key();
        let id = id.to_owned();
        let mut older = self
            .timeline_rows(bot, TimePage::Before(ms, &id), limit)
            .await?;
        let mut newer = self
            .timeline_rows(bot, TimePage::After(ms, &id), limit - 1)
            .await?;
        let neighbors = limit as usize - 1;
        let older_count = (neighbors / 2)
            .max(neighbors - newer.len())
            .min(older.len());
        let more = older.len() > older_count;
        older.truncate(older_count);
        older.reverse();
        newer.truncate(neighbors - older_count);
        older.push(anchor);
        older.extend(newer);
        Ok((older, more))
    }

    async fn timeline_rows(
        &self,
        bot: &Bot,
        page: TimePage<'_>,
        limit: u32,
    ) -> Result<Vec<TimedEntry>> {
        let mut rows: Vec<_> = self
            .messages
            .timeline_page(Some(&bot.bot_id), page, limit)
            .await?
            .into_iter()
            .map(TimedEntry::from)
            .collect();
        rows.extend(
            super::peer::peer_page(
                &self.control.db(),
                super::peer::PeerScope::Bot(&bot.bot_id),
                page,
                limit,
                None,
            )
            .await?
            .into_iter()
            .map(TimedEntry::from),
        );
        rows.extend(
            super::failures::page(&self.control.db(), &bot.bot_id, None, page, limit, None)
                .await?
                .into_iter()
                .map(TimedEntry::from),
        );
        rows.extend(
            trigger_page(
                &self.control.db(),
                &DeliveryTarget::bot(&bot.bot_id),
                page,
                limit,
                None,
            )
            .await?
            .into_iter()
            .map(TimedEntry::from),
        );
        if let Some(workflows) = &self.workflows {
            rows.extend(
                workflows
                    .target_workflow_timeline_page(&DeliveryTarget::bot(&bot.bot_id), page, limit)
                    .await
                    .map_err(workflow_query_error)?
                    .into_iter()
                    .map(TimedEntry::from),
            );
        }
        rows.sort_unstable_by(|a, b| a.key().cmp(&b.key()));
        if !matches!(page, TimePage::After(..)) {
            rows.reverse();
        }
        rows.truncate(limit as usize);
        Ok(rows)
    }
}

fn workflow_query_error(error: pontia_workflow::Error) -> Error {
    Error::Domain(error.to_string())
}
