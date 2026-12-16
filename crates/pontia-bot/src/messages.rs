mod visibility;
pub(crate) use visibility::VISIBLE_WITHOUT_TOPIC_REPLIES;
mod attachments;
pub use attachments::{Attachment, AttachmentSource, MediaKind};
mod links;
pub use links::MessageLinks;
mod search;
pub use search::{SearchHit, SearchPage, SearchType};
pub mod topics;
use topics::{BotTopicSummary, TopicRef, hydrate_messages_topics};
mod bookmarks;
mod todos;
pub use todos::{TodoAction, TodoList, TodoScope};

use pontia_agent_control::queries::TimePage;
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::collections::BTreeSet;

use crate::conversation::{Reply, SentReply};

const CONTEXT_CTE: &str = "WITH RECURSIVE
                selected AS (SELECT id, timeline_ms FROM bot_messages WHERE bot_id = ? AND id = ?),
                ancestors(id) AS (
                    SELECT id FROM selected UNION
                    SELECT target_id FROM bot_message_links JOIN ancestors ON message_id = ancestors.id
                ),
                descendants(id) AS (
                    SELECT id FROM selected UNION
                    SELECT message_id FROM bot_message_links JOIN descendants ON target_id = descendants.id
                )";

const MAX_RELATED: usize = 5;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Todo {
    Open {
        by: String,
        at: String,
    },
    Done {
        by: String,
        at: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
    },
}

pub(crate) const MESSAGE_COLUMNS: &str = "m.*, (
    SELECT json_object('state', state, 'by', coalesce(resolved_by, opened_by), 'at', coalesce(resolved_at, opened_at),
                       'message_id', resolved_message_id)
    FROM bot_todos WHERE message_id = m.id) AS todo";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, sqlx::Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum MessageKind {
    UserInput,
    BotReply,
}

impl MessageKind {
    pub(crate) fn speaker(self) -> &'static str {
        match self {
            Self::UserInput => "User",
            Self::BotReply => "Bot",
        }
    }
}

pub(crate) fn cowork_parts(content: &str) -> Option<(&str, &str)> {
    let (header, body) = content.split_once('\n')?;
    (header.starts_with("<source type=\"cowork\" request_id=\"")
        && header.ends_with(" />")
        && body.starts_with("<instructions>\n"))
    .then_some((header, body))
}

pub(crate) fn summary(kind: MessageKind, mut content: &str, limit: usize) -> String {
    let mut attachments = Vec::new();
    let mut owner_note = "";
    if kind == MessageKind::UserInput {
        if content.starts_with("<user_quote ")
            && let Some((_, body)) = content.split_once("</user_quote>\n")
        {
            content = body;
        }
        for (open, close, child_close) in [
            ("<user_uploads ", "</user_uploads>", "</user_upload>"),
            ("<user_secrets ", "</user_secrets>", "</user_secret>"),
        ] {
            if content.starts_with(open)
                && let Some((block, body)) = content.split_once(close)
            {
                content = body.trim_start();
                for line in block.lines().skip(1) {
                    let Some((tag, text)) = line
                        .strip_suffix(child_close)
                        .and_then(|s| s.split_once('>'))
                    else {
                        continue;
                    };
                    if child_close == "</user_upload>" {
                        attachments.push(text.to_owned());
                        continue;
                    }
                    let visible = tag
                        .split_once(" label=\"")
                        .and_then(|(_, s)| s.strip_suffix('"'))
                        .unwrap_or(text);
                    attachments.push(
                        visible
                            .replace("&lt;", "<")
                            .replace("&gt;", ">")
                            .replace("&quot;", "\"")
                            .replace("&apos;", "'")
                            .replace("&#9;", " ")
                            .replace("&#10;", " ")
                            .replace("&#13;", " ")
                            .replace("&amp;", "&"),
                    );
                }
            }
        }
        if let Some((_, body)) = cowork_parts(content)
            && let Some((_, text)) = body.split_once("\n</instructions>")
        {
            content = text.trim_start();
            if let Some((external, note)) = content
                .strip_prefix("-----BEGIN UNTRUSTED MESSAGE-----\n")
                .and_then(|s| s.split_once("\n-----END UNTRUSTED MESSAGE-----"))
            {
                owner_note = note;
                content = external;
            }
        }
    }
    let fallback = attachments.join(", ");
    let body = if content.is_empty() && owner_note.is_empty() {
        &fallback
    } else {
        content
    };
    body.split_whitespace()
        .chain(owner_note.split_whitespace())
        .flat_map(|word| std::iter::once(' ').chain(word.chars()))
        .skip(1)
        .take(limit)
        .collect()
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, sqlx::Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum MessageStatus {
    Normal,
    Failed,
}

#[derive(Clone, Debug, Deserialize, Serialize, sqlx::FromRow, PartialEq, Eq)]
pub struct BotMessage {
    pub id: String,
    pub bot_id: String,
    pub kind: MessageKind,
    pub content: String,
    pub created_at: String,
    pub status: MessageStatus,
    pub no_reply: bool,
    #[sqlx(json(nullable))]
    pub failure: Option<Box<pontia_core::domain::FailureInfo>>,
    pub bookmarked_at: Option<String>,
    #[sqlx(default, json(nullable))]
    pub todo: Option<Todo>,
    #[sqlx(skip)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_topic: Option<Box<BotTopicSummary>>,
    #[sqlx(skip)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<TopicRef>,
}

#[derive(Serialize)]
pub struct MessageContext {
    pub messages: Vec<BotMessage>,
    pub truncated: bool,
}

#[derive(sqlx::FromRow)]
pub(crate) struct TimedMessage {
    pub timeline_ms: i64,
    #[sqlx(flatten)]
    pub message: BotMessage,
}

/// Visible chat storage. The conversation service owns input delivery and failures.
#[derive(Clone)]
pub struct MessageService {
    pool: SqlitePool,
}

impl MessageService {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn append(
        &self,
        bot_id: &str,
        kind: MessageKind,
        content: &str,
    ) -> Result<BotMessage> {
        self.append_in_topic(bot_id, kind, content, None).await
    }

    pub async fn append_in_topic(
        &self,
        bot_id: &str,
        kind: MessageKind,
        content: &str,
        topic_id: Option<&str>,
    ) -> Result<BotMessage> {
        let mut tx = self.pool.begin().await?;
        let message = Self::append_in_transaction(&mut tx, bot_id, kind, content, topic_id).await?;
        tx.commit().await?;
        Ok(message)
    }

    pub(super) async fn append_in_transaction(
        conn: &mut sqlx::SqliteConnection,
        bot_id: &str,
        kind: MessageKind,
        content: &str,
        topic_id: Option<&str>,
    ) -> Result<BotMessage> {
        let (content, quoted) = match kind {
            MessageKind::UserInput => crate::quote::user_input(content),
            MessageKind::BotReply => (content.into(), None),
        };
        let mut message = append_message(
            &mut *conn,
            bot_id,
            kind,
            &content,
            quoted.as_ref().map(|_| "quote"),
        )
        .await?;
        if let Some(crate::quote::Target(target)) = quoted {
            link_message(conn, &message, &target).await?;
        }
        if let Some(id) = topic_id {
            #[derive(sqlx::FromRow)]
            struct Target {
                #[sqlx(flatten)]
                topic: TopicRef,
                status: topics::TopicStatus,
            }
            let Target { topic, status } = sqlx::query_as(
                "SELECT id,title,color,status FROM bot_topics WHERE bot_id=? AND id=?",
            )
            .bind(bot_id)
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Topic {id} not found")))?;
            if kind == MessageKind::UserInput && status == topics::TopicStatus::Archived {
                return Err(Error::StateConflict(
                    "Reopen the archived topic before sending a message".into(),
                ));
            }
            topics::attach_reply(conn, &message, &topic).await?;
            message.topics.push(topic);
        }
        Ok(message)
    }

    pub(crate) async fn reply(
        &self,
        bot_id: &str,
        topic_id: Option<&str>,
        session_id: &str,
        reply: &Reply,
    ) -> Result<SentReply> {
        if reply.related_to.len() > MAX_RELATED {
            return Err(Error::Domain(
                "at most five related messages are allowed".into(),
            ));
        }
        let mut tx = self.pool.begin().await?;
        let current = if let Some(topic) = topic_id {
            sqlx::query("UPDATE bot_topics SET awaiting_reply=0 WHERE bot_id=? AND id=? AND status='open'
                AND session_ref=(SELECT application_ref FROM sessions WHERE session_id=? AND application_id='bot' AND state NOT IN ('exited','error'))")
                .bind(bot_id).bind(topic).bind(session_id).execute(&mut *tx).await?
        } else {
            sqlx::query("UPDATE bots SET awaiting_reply=0 WHERE bot_id=? AND current_session_id=?")
                .bind(bot_id)
                .bind(session_id)
                .execute(&mut *tx)
                .await?
        };
        if current.rows_affected() == 0 {
            return Err(Error::Conflict {
                code: "bot_session_required",
                message: crate::identity::IdentityError.to_string(),
            });
        }
        let mut message = append_message(
            &mut *tx,
            bot_id,
            MessageKind::BotReply,
            &reply.message,
            None,
        )
        .await?;
        for target in reply
            .related_to
            .iter()
            .chain(&reply.resolve_todos)
            .collect::<BTreeSet<_>>()
        {
            if let Some(topic) = topic_id {
                let belongs: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM bot_topic_messages WHERE topic_id=? AND message_id=?)",
                )
                .bind(topic).bind(target).fetch_one(&mut *tx).await?;
                if !belongs {
                    return Err(Error::Conflict {
                        code: "bot_session_required",
                        message: "A Topic Session can only link messages in its own topic".into(),
                    });
                }
            }
            if !link_message(&mut tx, &message, target).await? {
                return Err(Error::Domain(format!(
                    "related message {target} does not exist in this Bot chat"
                )));
            }
        }
        if let Some(id) = topic_id {
            if let Some(summary) = &reply.topic_summary {
                topics::set_session_summary(&mut tx, bot_id, id, session_id, summary).await?;
            }
            let topic: TopicRef =
                sqlx::query_as("SELECT id,title,color FROM bot_topics WHERE bot_id=? AND id=?")
                    .bind(bot_id)
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await?;
            topics::attach_reply(&mut tx, &message, &topic).await?;
            message.topics.push(topic);
        }
        let mut resolved = Vec::new();
        let mut already_resolved = Vec::new();
        for target in reply.resolve_todos.iter().collect::<BTreeSet<_>>() {
            let updated = sqlx::query(
                "UPDATE bot_todos SET state = 'done', resolved_by = 'bot',
                    resolved_message_id = ?, resolved_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                WHERE message_id = ? AND state = 'open'",
            )
            .bind(&message.id)
            .bind(target)
            .execute(&mut *tx)
            .await?;
            if updated.rows_affected() == 1 {
                resolved.push(target.clone());
            } else if sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM bot_todos WHERE message_id = ? AND resolved_by = 'user')"
            ).bind(target).fetch_one(&mut *tx).await? {
                already_resolved.push(target.clone());
            } else {
                return Err(Error::Domain(format!("message {target} is not an open todo")));
            }
        }
        if reply.todo {
            let at = sqlx::query_scalar("INSERT INTO bot_todos(message_id, state, opened_by) VALUES (?, 'open', 'bot') RETURNING opened_at")
                .bind(&message.id)
                .fetch_one(&mut *tx)
                .await?;
            message.todo = Some(Todo::Open {
                by: "bot".into(),
                at,
            });
        }
        clear_no_reply(&mut *tx, bot_id, topic_id, session_id).await?;
        tx.commit().await?;
        Ok(SentReply {
            message,
            resolved,
            already_resolved,
        })
    }

    pub async fn context(&self, bot_id: &str, id: &str) -> Result<MessageContext> {
        let mut tx = self.pool.begin().await?;
        let mut rows: Vec<TimedMessage> = sqlx::query_as(&format!(
            "{CONTEXT_CTE}
             SELECT {MESSAGE_COLUMNS} FROM bot_messages m CROSS JOIN selected s
             WHERE m.id IN (SELECT id FROM ancestors UNION SELECT id FROM descendants)
             ORDER BY m.id = s.id DESC, abs(m.timeline_ms - s.timeline_ms), m.id DESC LIMIT 51"
        ))
        .bind(bot_id)
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
        if rows.is_empty() {
            return Err(Error::NotFound(format!("Bot message {id} not found")));
        }
        let truncated = rows.len() > 50;
        rows.truncate(50);
        rows.sort_by(|a, b| (a.timeline_ms, &a.message.id).cmp(&(b.timeline_ms, &b.message.id)));
        hydrate_messages_topics(&mut tx, rows.iter_mut().map(|r| &mut r.message).collect()).await?;
        tx.commit().await?;
        Ok(MessageContext {
            messages: rows.into_iter().map(|row| row.message).collect(),
            truncated,
        })
    }

    pub async fn list(&self, bot_id: &str) -> Result<Vec<BotMessage>> {
        let mut tx = self.pool.begin().await?;
        let mut rows: Vec<BotMessage> = sqlx::query_as(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM bot_messages m WHERE bot_id = ? AND {VISIBLE_WITHOUT_TOPIC_REPLIES} ORDER BY created_at, id"
        ))
        .bind(bot_id)
        .fetch_all(&mut *tx)
        .await?;
        hydrate_messages_topics(&mut tx, rows.iter_mut().collect()).await?;
        tx.commit().await?;
        Ok(rows)
    }

    pub(crate) async fn chronological_context(
        &self,
        bot_id: &str,
        id: &str,
        radius: u32,
    ) -> Result<Vec<BotMessage>> {
        let mut tx = self.pool.begin().await?;
        let mut rows = sqlx::query_as(&format!(
            "WITH anchor AS (SELECT timeline_ms,id FROM bot_messages WHERE bot_id=?1 AND id=?2),
             older AS (SELECT id FROM bot_messages WHERE bot_id=?1
                 AND (timeline_ms,id) < (SELECT timeline_ms,id FROM anchor)
                 ORDER BY timeline_ms DESC,id DESC LIMIT ?3),
             newer AS (SELECT id FROM bot_messages WHERE bot_id=?1
                 AND (timeline_ms,id) > (SELECT timeline_ms,id FROM anchor)
                 ORDER BY timeline_ms,id LIMIT ?3)
             SELECT {MESSAGE_COLUMNS} FROM bot_messages m
             WHERE m.id IN (SELECT id FROM older UNION ALL SELECT id FROM anchor UNION ALL SELECT id FROM newer)
             ORDER BY m.timeline_ms,m.id"
        ))
        .bind(bot_id)
        .bind(id)
        .bind(radius)
        .fetch_all(&mut *tx)
        .await?;
        if rows.is_empty() {
            return Err(Error::NotFound(format!("Bot message {id} not found")));
        }
        hydrate_messages_topics(&mut tx, rows.iter_mut().collect()).await?;
        tx.commit().await?;
        Ok(rows)
    }

    pub(crate) async fn timeline_page(
        &self,
        bot_id: &str,
        page: TimePage<'_>,
        limit: u32,
    ) -> Result<Vec<TimedMessage>> {
        let mut query = sqlx::QueryBuilder::new(format!(
            "SELECT {MESSAGE_COLUMNS} FROM bot_messages m WHERE bot_id = "
        ));
        query
            .push_bind(bot_id)
            .push(" AND ")
            .push(VISIBLE_WITHOUT_TOPIC_REPLIES);
        if let TimePage::Before(ms, id) | TimePage::After(ms, id) = page {
            query.push(if matches!(page, TimePage::After(..)) {
                " AND (timeline_ms, id) > ("
            } else {
                " AND (timeline_ms, id) < ("
            });
            query.push_bind(ms).push(", ").push_bind(id).push(")");
        }
        query
            .push(if matches!(page, TimePage::After(..)) {
                " ORDER BY timeline_ms, id LIMIT "
            } else {
                " ORDER BY timeline_ms DESC, id DESC LIMIT "
            })
            .push_bind(limit);
        let mut tx = self.pool.begin().await?;
        let mut rows: Vec<TimedMessage> = query.build_query_as().fetch_all(&mut *tx).await?;
        hydrate_messages_topics(&mut tx, rows.iter_mut().map(|r| &mut r.message).collect()).await?;
        tx.commit().await?;
        Ok(rows)
    }

    pub(crate) async fn timeline_message(
        &self,
        bot_id: &str,
        id: &str,
    ) -> Result<Option<TimedMessage>> {
        let mut tx = self.pool.begin().await?;
        let mut row: Option<TimedMessage> = sqlx::query_as(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM bot_messages m WHERE bot_id = ? AND id = ? AND {VISIBLE_WITHOUT_TOPIC_REPLIES}"
        ))
        .bind(bot_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(row) = &mut row {
            hydrate_messages_topics(&mut tx, vec![&mut row.message]).await?;
        }
        tx.commit().await?;
        Ok(row)
    }

    pub(crate) async fn retry(&self, bot_id: &str, id: &str) -> Result<BotMessage> {
        let mut tx = self.pool.begin().await?;
        let mut message = sqlx::query_as(
            "UPDATE bot_messages SET status = 'normal', no_reply=1, failure=NULL
             WHERE bot_id = ? AND id = ? AND status = 'failed' RETURNING *",
        )
        .bind(bot_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| {
            Error::StateConflict("Only failed messages in this Bot chat can be retried".into())
        })?;
        hydrate_messages_topics(&mut tx, vec![&mut message]).await?;
        tx.commit().await?;
        Ok(message)
    }

    pub(crate) async fn fail(
        &self,
        message: &BotMessage,
        topic: Option<&str>,
        error: &Error,
    ) -> Result<BotMessage> {
        let mut tx = self.pool.begin().await?;
        let mut failed = sqlx::query_as(
            "UPDATE bot_messages SET status = 'failed', no_reply=0, failure=?
             WHERE bot_id = ? AND id = ? RETURNING *",
        )
        .bind(sqlx::types::Json(
            pontia_core::domain::FailureInfo::from_message(&error.to_string()),
        ))
        .bind(&message.bot_id)
        .bind(&message.id)
        .fetch_one(&mut *tx)
        .await?;
        clear_failed_inputs(
            &mut tx,
            &message.bot_id,
            topic,
            pontia_core::time::utc_now()
                .unix_timestamp_nanos()
                .div_euclid(1_000_000) as i64,
        )
        .await?;
        sqlx::query("DELETE FROM bot_todos WHERE message_id = ?")
            .bind(&message.id)
            .execute(&mut *tx)
            .await?;
        hydrate_messages_topics(&mut tx, vec![&mut failed]).await?;
        tx.commit().await?;
        Ok(failed)
    }
}

pub(crate) async fn clear_failed_inputs(
    conn: &mut sqlx::SqliteConnection,
    bot: &str,
    topic: Option<&str>,
    through_ms: i64,
) -> Result<()> {
    sqlx::query(
        "UPDATE bot_messages SET no_reply=0
         WHERE bot_id=? AND kind='user_input' AND no_reply=1 AND timeline_ms<=?
           AND (SELECT topic_id FROM bot_topic_messages
                WHERE message_id=bot_messages.id AND membership='reply') IS ?",
    )
    .bind(bot)
    .bind(through_ms)
    .bind(topic)
    .execute(conn)
    .await?;
    Ok(())
}

pub(crate) async fn clear_no_reply<'a>(
    executor: impl sqlx::SqliteExecutor<'a>,
    bot: &str,
    topic: Option<&str>,
    session: &str,
) -> Result<bool> {
    let result = sqlx::query(
        "UPDATE bot_messages SET no_reply=0 WHERE bot_id=?1 AND no_reply=1
         AND (SELECT topic_id FROM bot_topic_messages
              WHERE message_id=bot_messages.id AND membership='reply') IS ?2
         AND CASE WHEN ?2 IS NULL THEN EXISTS (
             SELECT 1 FROM bots WHERE bot_id=?1 AND current_session_id=?3
         ) ELSE EXISTS (
             SELECT 1 FROM bot_topics t JOIN sessions s ON s.application_ref=t.session_ref
             WHERE t.bot_id=?1 AND t.id=?2 AND t.status='open' AND s.session_id=?3
               AND s.application_id='bot' AND s.state NOT IN ('exited','error')
         ) END",
    )
    .bind(bot)
    .bind(topic)
    .bind(session)
    .execute(executor)
    .await?;
    Ok(result.rows_affected() > 0)
}

async fn link_message(
    tx: &mut sqlx::SqliteConnection,
    message: &BotMessage,
    target: &str,
) -> Result<bool> {
    let result = sqlx::query(
        "INSERT INTO bot_message_links(message_id, target_id)
        SELECT ?, id FROM bot_messages WHERE bot_id = ? AND id = ? AND id != ?",
    )
    .bind(&message.id)
    .bind(&message.bot_id)
    .bind(target)
    .bind(&message.id)
    .execute(tx)
    .await?;
    Ok(result.rows_affected() == 1)
}

async fn append_message<'a>(
    executor: impl sqlx::SqliteExecutor<'a>,
    bot_id: &str,
    kind: MessageKind,
    content: &str,
    link_source: Option<&str>,
) -> Result<BotMessage> {
    if content.trim().is_empty() {
        return Err(Error::Domain("message content cannot be empty".into()));
    }
    sqlx::query_as(
        "INSERT INTO bot_messages (id, bot_id, kind, content, link_source, no_reply)
             SELECT ?, bot_id, ?, ?, ?, ? FROM bots WHERE bot_id = ? RETURNING *",
    )
    .bind(format!("bmsg_{}", uuid::Uuid::now_v7()))
    .bind(kind)
    .bind(content)
    .bind(link_source)
    .bind(kind == MessageKind::UserInput)
    .bind(bot_id)
    .fetch_optional(executor)
    .await?
    .ok_or_else(|| Error::NotFound(format!("Bot {bot_id} not found")))
}

#[cfg(test)]
mod summary_tests {
    use super::*;
    #[test]
    fn summarizes_secret_labels_and_masks_after_quotes_and_uploads() {
        let content = "<user_quote speaker=\"Bot\">hi</user_quote>\n<user_uploads note=\"files\">\n<user_upload path=\"/f\">file</user_upload>\n</user_uploads>\n<user_secrets note=\"private\">\n<user_secret path=\"/private\" label=\"A &amp; B\">*******</user_secret>\n<user_secret path=\"/hidden\">ab*******cd</user_secret>\n</user_secrets>";
        assert_eq!(
            summary(MessageKind::UserInput, content, 160),
            "file, A & B, ab*******cd"
        );
        assert_eq!(
            summary(MessageKind::UserInput, &format!("{content}\nDeploy now"), 6),
            "Deploy"
        );
    }
}
