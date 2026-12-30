use super::{BotMessage, MessageKind, MessageStatus, summary};
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use std::collections::HashMap;

mod page;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, sqlx::Type, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum TopicColor {
    Blue,
    Orange,
    Purple,
    Aqua,
    Yellow,
    Green,
    Indigo,
    Rose,
}

const MAX_IMPORT_CONTEXT: i64 = 200;

const COLORS: [TopicColor; 8] = [
    TopicColor::Blue,
    TopicColor::Orange,
    TopicColor::Purple,
    TopicColor::Aqua,
    TopicColor::Yellow,
    TopicColor::Green,
    TopicColor::Indigo,
    TopicColor::Rose,
];

#[derive(Clone, Copy, Debug, Deserialize, Serialize, sqlx::Type, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum TopicMembership {
    Root,
    Context,
    Reply,
}

#[derive(Clone, Debug, Deserialize, Serialize, FromRow, PartialEq, Eq)]
pub struct TopicRef {
    pub id: String,
    pub title: String,
    pub color: TopicColor,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct TopicLatestReply {
    pub id: String,
    pub kind: MessageKind,
    pub summary: String,
    pub created_at: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, sqlx::Type, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum TopicStatus {
    Open,
    Archived,
}

#[derive(Default, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateTopicInput {
    pub title: Option<String>,
    pub status: Option<TopicStatus>,
    pub pinned: Option<bool>,
}

pub use crate::conversation::WorkStatus as TopicWorkStatus;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct BotTopicSummary {
    pub id: String,
    pub bot_id: String,
    pub title: String,
    pub color: TopicColor,
    pub root_message_id: Option<String>,
    pub created_at: String,
    pub last_activity_at: String,
    pub status: TopicStatus,
    pub work_status: TopicWorkStatus,
    pub archived_at: Option<String>,
    pub pinned: bool,
    pub message_count: i64,
    pub reply_count: i64,
    pub open_todo_count: i64,
    pub latest_reply: Option<TopicLatestReply>,
    pub summary: Option<String>,
    pub summary_updated_at: Option<String>,
    pub root_summary: Option<String>,
}

const SUMMARY: &str = concat!(
    include_str!("topics/activity.sql"),
    include_str!("topics/summary.sql")
);

#[derive(FromRow)]
struct TopicActivity {
    processing: bool,
    working_title: Option<String>,
    busy: bool,
}

impl From<TopicActivity> for TopicWorkStatus {
    fn from(activity: TopicActivity) -> Self {
        if activity.processing {
            Self::Processing
        } else if let Some(title) = activity.working_title {
            Self::Working { title }
        } else if activity.busy {
            Self::Busy
        } else {
            Self::Idle
        }
    }
}

#[derive(FromRow)]
struct SummaryRow {
    summary: Option<String>,
    summary_updated_at: Option<String>,
    #[sqlx(flatten)]
    topic: TopicRef,
    bot_id: String,
    root_message_id: Option<String>,
    root_kind: Option<MessageKind>,
    root_content: Option<String>,
    created_at: String,
    last_activity_at: String,
    status: TopicStatus,
    #[sqlx(flatten)]
    activity: TopicActivity,
    archived_at: Option<String>,
    pinned: bool,
    message_count: i64,
    open_todo_count: i64,
    latest_id: Option<String>,
    latest_kind: Option<MessageKind>,
    latest_content: Option<String>,
    latest_created_at: Option<String>,
}

impl From<SummaryRow> for BotTopicSummary {
    fn from(row: SummaryRow) -> Self {
        let latest_reply = row.latest_id.map(|id| {
            let kind = row.latest_kind.expect("joined message kind");
            TopicLatestReply {
                id,
                kind,
                summary: summary(
                    kind,
                    &row.latest_content.expect("joined message content"),
                    120,
                ),
                created_at: row.latest_created_at.expect("joined message timestamp"),
            }
        });
        let reply_count = row.message_count - i64::from(row.root_message_id.is_some());
        Self {
            summary: row.summary,
            summary_updated_at: row.summary_updated_at,
            id: row.topic.id,
            title: row.topic.title,
            color: row.topic.color,
            bot_id: row.bot_id,
            root_message_id: row.root_message_id,
            created_at: row.created_at,
            last_activity_at: row.last_activity_at,
            status: row.status,
            work_status: row.activity.into(),
            archived_at: row.archived_at,
            pinned: row.pinned,
            message_count: row.message_count,
            reply_count,
            open_todo_count: row.open_todo_count,
            latest_reply,
            root_summary: row
                .root_kind
                .zip(row.root_content)
                .map(|(kind, content)| summary(kind, &content, 120)),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateTopicInput {
    pub first_message: Option<String>,
    pub root_message_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub include_context: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct CreatedTopic {
    pub topic: BotTopicSummary,
    pub imported_count: u64,
    #[serde(skip)]
    pub(crate) first_message: Option<BotMessage>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TopicListFilter {
    #[default]
    Open,
    Archived,
    Todo,
}

#[derive(Serialize)]
pub struct TopicListPage<T = BotTopicSummary> {
    pub topics: Vec<T>,
    pub next_before: Option<String>,
}

#[derive(Serialize, FromRow)]
pub struct TopicMessageEntry {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub message: BotMessage,
    pub membership: TopicMembership,
    #[serde(skip)]
    message_timeline_ms: i64,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TopicEntry {
    TriggerEvent(crate::conversation::timeline::TriggerEventEntry),
    Workflow(crate::conversation::WorkflowEntry),
    PeerMessage(crate::conversation::peer::PeerMessage),
    #[serde(untagged)]
    Message(TopicMessageEntry),
    #[serde(untagged)]
    Notice(crate::conversation::Notice),
}

impl TopicEntry {
    fn key(&self) -> (i64, &str) {
        match self {
            Self::Message(entry) => (entry.message_timeline_ms, &entry.message.id),
            Self::Notice(n) => (n.timeline_ms, &n.id),
            Self::TriggerEvent(e) => (e.timeline_ms, &e.id),
            Self::Workflow(w) => (w.timeline_ms, &w.id),
            Self::PeerMessage(peer) => (peer.timeline_ms, &peer.id),
        }
    }
}

#[derive(Serialize)]
pub struct TopicMessagesPage {
    pub topic: BotTopicSummary,
    pub root_message: Option<BotMessage>,
    pub entries: Vec<TopicEntry>,
    pub next_before: Option<String>,
}

#[derive(Clone)]
pub struct TopicService {
    pool: SqlitePool,
}

pub(crate) fn validated_title(title: &str) -> Result<&str> {
    let title = title.trim();
    if !(1..=60).contains(&title.chars().count()) {
        return Err(Error::Domain(
            "Topic title must contain 1 to 60 characters".into(),
        ));
    }
    Ok(title)
}

impl TopicService {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub(crate) async fn summary(&self, bot: &str, id: &str) -> Result<BotTopicSummary> {
        topic_summary(&mut *self.pool.acquire().await?, Some(bot), id).await
    }

    pub async fn create_topic(
        &self,
        bot_id: &str,
        input: CreateTopicInput,
    ) -> Result<CreatedTopic> {
        let title = validated_title(&input.title)?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let root_info = if let Some(root) = &input.root_message_id {
            let (ms, status, thread): (i64, MessageStatus, Option<String>) = sqlx::query_as(
                // A reply can itself become a root. Never import its owning topic's replies.
                "SELECT timeline_ms,status,
                    CASE WHEN NOT EXISTS (SELECT 1 FROM bot_topic_messages
                        WHERE message_id=m.id AND membership='reply') THEN thread_id END
                 FROM bot_messages m WHERE bot_id=? AND id=?",
            )
            .bind(bot_id)
            .bind(root)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| Error::NotFound("Bot message not found".into()))?;
            if status != MessageStatus::Normal {
                return Err(Error::StateConflict(
                    "Retry the failed message first".into(),
                ));
            }
            if let Some(id) =
                sqlx::query_scalar::<_, String>("SELECT id FROM bot_topics WHERE root_message_id=?")
                    .bind(root)
                    .fetch_optional(&mut *tx)
                    .await?
            {
                return Err(Error::Conflict {
                    code: "topic_already_exists",
                    message: id,
                });
            }
            Some((ms, thread))
        } else {
            None
        };
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM bot_topics WHERE bot_id=?")
            .bind(bot_id)
            .fetch_one(&mut *tx)
            .await?;
        let id = format!("btop_{}", uuid::Uuid::now_v7());
        sqlx::query(
            "INSERT INTO bot_topics(id,bot_id,root_message_id,title,color)
             VALUES(?,?,?,?,?)",
        )
        .bind(&id)
        .bind(bot_id)
        .bind(&input.root_message_id)
        .bind(title)
        .bind(COLORS[count as usize % COLORS.len()])
        .execute(&mut *tx)
        .await?;
        if let Some((ms, _)) = &root_info {
            sqlx::query("INSERT INTO bot_topic_messages(topic_id,message_id,membership,message_timeline_ms) VALUES(?,?,'root',?)")
            .bind(&id).bind(&input.root_message_id).bind(ms).execute(&mut *tx).await?;
        }
        let imported_count = if input.include_context
            && let Some((ms, Some(thread))) = root_info
        {
            sqlx::query(&format!(
                "INSERT INTO bot_topic_messages(topic_id,message_id,membership,message_timeline_ms)
                SELECT ?,m.id,'context',m.timeline_ms FROM bot_messages m
                WHERE m.bot_id=? AND m.thread_id=? AND m.id != ? AND m.status='normal'
                ORDER BY abs(m.timeline_ms-?),m.id DESC LIMIT {MAX_IMPORT_CONTEXT}"
            ))
            .bind(&id)
            .bind(bot_id)
            .bind(thread)
            .bind(&input.root_message_id)
            .bind(ms)
            .execute(&mut *tx)
            .await?
            .rows_affected()
        } else {
            0
        };
        let first_message = if let Some(content) = input
            .first_message
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(
                super::MessageService::append_in_transaction(
                    &mut tx,
                    bot_id,
                    MessageKind::UserInput,
                    content,
                    Some(&id),
                )
                .await?,
            )
        } else {
            None
        };
        let topic = topic_summary(&mut tx, Some(bot_id), &id).await?;
        tx.commit().await?;
        Ok(CreatedTopic {
            topic,
            imported_count,
            first_message,
        })
    }

    pub async fn update_topic(
        &self,
        bot: &str,
        id: &str,
        input: UpdateTopicInput,
    ) -> Result<BotTopicSummary> {
        Ok(self
            .update_topic_with_status_change(bot, id, input, None)
            .await?
            .0)
    }

    pub(crate) async fn update_topic_with_status_change(
        &self,
        bot: &str,
        id: &str,
        input: UpdateTopicInput,
        on_target_invalidated: Option<crate::conversation::TargetInvalidationHook>,
    ) -> Result<(BotTopicSummary, bool, Option<String>)> {
        let title = input.title.as_deref().map(validated_title).transpose()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let status_changed = if let Some(status) = input.status {
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM bot_topics WHERE bot_id=? AND id=? AND status!=?)",
            )
            .bind(bot)
            .bind(id)
            .bind(status)
            .fetch_one(&mut *tx)
            .await?
        } else {
            false
        };
        sqlx::query(
            "UPDATE bot_topics SET title=coalesce(?1,title), status=coalesce(?2,status),
             archived_at=CASE ?2 WHEN 'archived' THEN coalesce(archived_at,strftime('%Y-%m-%dT%H:%M:%fZ','now'))
                                 WHEN 'open' THEN NULL ELSE archived_at END,
             pinned_at=CASE ?3 WHEN 1 THEN coalesce(pinned_at,strftime('%Y-%m-%dT%H:%M:%fZ','now'))
                               WHEN 0 THEN NULL ELSE pinned_at END
             WHERE bot_id=?4 AND id=?5 AND (title!=?1 OR status!=?2 OR pinned!=?3)",
        )
        .bind(title)
        .bind(input.status)
        .bind(input.pinned)
        .bind(bot)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        let retired = if input.status == Some(TopicStatus::Archived) {
            let session = sqlx::query_scalar(
                "SELECT s.session_id FROM bot_topics t JOIN sessions s ON s.application_ref=t.session_ref
                 WHERE t.bot_id=? AND t.id=? AND s.application_id='bot' AND s.state!='exited'",
            ).bind(bot).bind(id).fetch_optional(&mut *tx).await?;
            clear_session(&mut *tx, bot, id).await?;
            if let Some(invalidate) = on_target_invalidated {
                invalidate(&mut tx, bot, Some(id)).await?;
            }
            session
        } else {
            None
        };
        let topic = topic_summary(&mut tx, Some(bot), id).await?;
        tx.commit().await?;
        Ok((topic, status_changed, retired))
    }

    pub(crate) async fn work_status(&self, bot: &str, topic: &str) -> Result<TopicWorkStatus> {
        Ok(self.activity(bot, topic).await?.into())
    }

    pub(crate) async fn working_title(&self, bot: &str, topic: &str) -> Result<Option<String>> {
        Ok(self.activity(bot, topic).await?.working_title)
    }

    async fn activity(&self, bot: &str, topic: &str) -> Result<TopicActivity> {
        sqlx::query_as::<_, TopicActivity>(concat!(
            include_str!("topics/activity.sql"),
            "SELECT processing, working_title, busy FROM topic_state WHERE bot_id=? AND id=?"
        ))
        .bind(bot)
        .bind(topic)
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| Error::NotFound(format!("Topic {topic} not found")))
    }

    pub(crate) async fn user_reply_topic(
        &self,
        bot: &str,
        message: &str,
    ) -> Result<Option<TopicRef>> {
        Ok(sqlx::query_as(
            "SELECT t.id,t.title,t.color FROM bot_topics t JOIN bot_topic_messages tm ON tm.topic_id=t.id
             WHERE t.bot_id=? AND tm.message_id=? AND tm.membership='reply'",
        )
        .bind(bot)
        .bind(message)
        .fetch_optional(&self.pool)
        .await?)
    }
}

pub(crate) async fn clear_session<'a>(
    db: impl sqlx::SqliteExecutor<'a>,
    bot: &str,
    topic: &str,
) -> Result<()> {
    sqlx::query("UPDATE bot_topics SET session_ref=NULL, idle_since=NULL,idle_turn_id=NULL,config_changed=0, awaiting_reply=0, awaiting_reply_after=NULL WHERE bot_id=? AND id=?")
            .bind(bot).bind(topic).execute(db).await?;
    Ok(())
}

pub(crate) async fn is_active_session<'a>(
    executor: impl sqlx::SqliteExecutor<'a>,
    bot: &str,
    topic: &str,
    session: &str,
) -> Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM bot_topics t JOIN sessions s ON s.application_ref=t.session_ref
         WHERE t.bot_id=? AND t.id=? AND t.status='open' AND s.application_id='bot' AND s.session_id=? AND s.state NOT IN ('error','exited'))")
        .bind(bot).bind(topic).bind(session).fetch_one(executor).await?)
}

pub(crate) fn topic_session_required() -> Error {
    Error::Conflict {
        code: "bot_session_required",
        message: "An active Topic Session is required".into(),
    }
}

pub(crate) async fn set_session_summary(
    conn: &mut SqliteConnection,
    bot: &str,
    topic: &str,
    session: &str,
    summary: &str,
) -> Result<()> {
    let summary = summary.trim();
    if !(1..=500).contains(&summary.chars().count()) || summary.contains('\0') {
        return Err(Error::Domain(
            "Topic summary must contain 1 to 500 text characters".into(),
        ));
    }
    let updated = sqlx::query("UPDATE bot_topics SET summary=?, summary_updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
        WHERE bot_id=? AND id=? AND status='open' AND session_ref=(SELECT application_ref FROM sessions
        WHERE session_id=? AND application_id='bot' AND state NOT IN ('exited','error'))")
        .bind(summary).bind(bot).bind(topic).bind(session).execute(conn).await?;
    if updated.rows_affected() != 1 {
        return Err(topic_session_required());
    }
    Ok(())
}

async fn topic_summary(
    conn: &mut SqliteConnection,
    bot: Option<&str>,
    id: &str,
) -> Result<BotTopicSummary> {
    sqlx::query_as::<_, SummaryRow>(&format!(
        "{SUMMARY} WHERE (?1 IS NULL OR t.bot_id=?1) AND t.id=?2"
    ))
    .bind(bot)
    .bind(id)
    .fetch_optional(conn)
    .await?
    .map(Into::into)
    .ok_or_else(|| Error::NotFound(format!("Topic {id} not found")))
}

pub(super) async fn attach_reply(
    conn: &mut SqliteConnection,
    message: &BotMessage,
    topic: &TopicRef,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO bot_topic_messages(topic_id,message_id,membership,message_timeline_ms)
        SELECT ?,id,'reply',timeline_ms FROM bot_messages WHERE id=?",
    )
    .bind(&topic.id)
    .bind(&message.id)
    .execute(&mut *conn)
    .await?;
    sqlx::query("UPDATE bot_topics SET last_activity_at=max(last_activity_at,?1) WHERE id=?2")
        .bind(&message.created_at)
        .bind(&topic.id)
        .execute(conn)
        .await?;
    Ok(())
}

pub(crate) async fn hydrate_messages_topics(
    conn: &mut SqliteConnection,
    mut messages: Vec<&mut BotMessage>,
) -> Result<()> {
    if messages.is_empty() {
        return Ok(());
    }
    let ids = serde_json::to_string(&messages.iter().map(|m| &m.id).collect::<Vec<_>>())?;
    #[derive(FromRow)]
    struct Member {
        message_id: String,
        #[sqlx(flatten)]
        topic: TopicRef,
    }
    let members: Vec<Member> = sqlx::query_as(
        "SELECT tm.message_id,t.id,t.title,t.color FROM bot_topic_messages tm
        JOIN bot_topics t ON t.id=tm.topic_id WHERE tm.message_id IN (SELECT value FROM json_each(?))
        ORDER BY t.last_activity_ms DESC,t.id DESC",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    if members.is_empty() {
        return Ok(());
    }
    let mut refs = HashMap::<_, Vec<_>>::new();
    for row in members {
        refs.entry(row.message_id).or_default().push(row.topic);
    }
    let roots: Vec<SummaryRow> = sqlx::query_as(&format!(
        "{SUMMARY} WHERE t.root_message_id IN (SELECT value FROM json_each(?))"
    ))
    .bind(ids)
    .fetch_all(conn)
    .await?;
    let summaries: HashMap<_, _> = roots
        .into_iter()
        .map(|r| {
            (
                r.root_message_id.clone().expect("selected by root ID"),
                Box::new(r.into()),
            )
        })
        .collect();
    for m in &mut messages {
        m.topics = refs.get(&m.id).cloned().unwrap_or_default();
        m.root_topic = summaries.get(&m.id).cloned();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pontia_storage_sqlite::{connect_sqlite, run_migrations};

    #[test]
    fn title_limit_counts_trimmed_unicode_characters() {
        let title = "题".repeat(60);
        assert_eq!(validated_title(&format!(" {title}\n")).unwrap(), title);
        assert!(validated_title(&(title + "目")).is_err());
        assert!(validated_title(" \t\n").is_err());
    }

    #[tokio::test]
    async fn answered_topic_stays_busy_until_its_own_session_stops_working() {
        let pool = connect_sqlite("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES('b','bot','generic','a','m');
            INSERT INTO bot_messages(id,bot_id,kind,content) VALUES('root','b','user_input','question');
            INSERT INTO bot_topics(id,bot_id,title,root_message_id,session_ref) VALUES('topic','b','Review','root','ref');
            INSERT INTO sessions(session_id,application_id,application_ref,client_type,state) VALUES('s','bot','ref','generic','busy');")
            .execute(&pool).await.unwrap();
        let topics = TopicService::new(pool.clone());
        assert_eq!(
            topics.work_status("b", "topic").await.unwrap(),
            TopicWorkStatus::Busy
        );
        sqlx::query("UPDATE sessions SET state='idle' WHERE session_id='s'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            topics.work_status("b", "topic").await.unwrap(),
            TopicWorkStatus::Idle
        );
    }

    #[tokio::test]
    async fn topic_activity_prioritizes_processing_then_its_newest_work_then_busy() {
        let pool = connect_sqlite("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES('b','Bot','generic','a','m');
            INSERT INTO bot_messages(id,bot_id,kind,content) VALUES('root','b','user_input','question');
            INSERT INTO bot_topics(id,bot_id,title,root_message_id,session_ref,awaiting_reply) VALUES('topic','b','Review','root','ref',1);
            INSERT INTO sessions(session_id,application_id,application_ref,client_type,state) VALUES('owner','bot','ref','generic','busy');
            INSERT INTO sessions(session_id,title,client_type,state,created_at) VALUES
                ('main-helper','Main task','generic','busy','2026-03-01'),
                ('helper','Topic task','generic','busy','2026-01-01');
            INSERT INTO bot_helpers(reference,bot_id,session_id,initiator_topic_id) VALUES
                ('helper:b:1','b','main-helper',NULL), ('helper:b:2','b','helper','topic');
            INSERT INTO workflows(workflow_id,title,cwd,state,target_kind,target_application_id,target_id,updated_at) VALUES
                ('wf','Topic workflow','/work','running','application','bot_topic','b:topic','2026-02-01');")
            .execute(&pool).await.unwrap();
        let topics = TopicService::new(pool.clone());
        assert_eq!(
            topics.work_status("b", "topic").await.unwrap(),
            TopicWorkStatus::Processing
        );
        for (change, expected) in [
            (
                "UPDATE bot_topics SET awaiting_reply=0",
                TopicWorkStatus::Working {
                    title: "Topic workflow".into(),
                },
            ),
            (
                "UPDATE workflows SET state='completed'",
                TopicWorkStatus::Working {
                    title: "Topic task".into(),
                },
            ),
            (
                "UPDATE sessions SET state='idle' WHERE session_id='helper'",
                TopicWorkStatus::Busy,
            ),
            (
                "UPDATE sessions SET state='idle' WHERE session_id='owner'",
                TopicWorkStatus::Idle,
            ),
        ] {
            sqlx::query(change).execute(&pool).await.unwrap();
            assert_eq!(topics.work_status("b", "topic").await.unwrap(), expected);
        }
    }

    #[tokio::test]
    async fn context_import_skips_failed_messages_and_keeps_nearest_two_hundred() {
        let pool = connect_sqlite("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES('b','bot','generic','a','m');
            WITH RECURSIVE numbers(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM numbers WHERE n<215)
            INSERT INTO bot_messages(id,bot_id,kind,content,created_at,status)
            SELECT CAST(n AS TEXT),'b','user_input','question',strftime('%Y-%m-%dT%H:%M:%fZ',n,'unixepoch'),
                   CASE WHEN n=1 THEN 'failed' ELSE 'normal' END FROM numbers;
            UPDATE bot_messages SET thread_id='test';")
            .execute(&pool).await.unwrap();
        let topics = TopicService::new(pool);
        let created = topics
            .create_topic(
                "b",
                CreateTopicInput {
                    root_message_id: Some("0".into()),
                    first_message: None,
                    title: "topic".into(),
                    include_context: true,
                },
            )
            .await
            .unwrap();
        assert_eq!(created.imported_count, 200);
        assert_eq!(created.topic.message_count, 201);
        assert_eq!(created.topic.latest_reply.unwrap().id, "201");
        let failed = topics
            .topic_messages_page("b", &created.topic.id, None, Some("1"), 1)
            .await;
        assert!(matches!(failed, Err(Error::NotFound(_))));
    }
}
