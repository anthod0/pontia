use pontia_agent_control::{SendMode, queries::TimePage};
use pontia_core::{Error, Result, delivery::source_message};
use serde::{Deserialize, Serialize};
use sqlx::{Executor, FromRow, Sqlite};

use super::{ConversationService, ConversationUpdate, WorkStatus};
use crate::{delivery::BotInputDelivery, records::Bot};

const MAX_HOPS: i64 = 6;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerSend {
    pub to_bot_id: Option<String>,
    pub reply_to_id: Option<String>,
    pub message: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopicSend {
    pub topic_id: Option<String>,
    #[serde(default)]
    pub to_main: bool,
    pub reply_to_id: Option<String>,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct PeerBot {
    pub bot_id: String,
    pub name: String,
    pub description: Option<String>,
    pub status: WorkStatus,
}

#[derive(Debug, FromRow, Serialize)]
pub struct PeerMessage {
    pub id: String,
    pub thread_id: String,
    pub reply_to_id: Option<String>,
    pub from_bot_id: String,
    pub to_bot_id: String,
    pub from_topic_id: Option<String>,
    pub to_topic_id: Option<String>,
    #[sqlx(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_topic_title: Option<String>,
    #[sqlx(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_topic_title: Option<String>,
    pub content: String,
    pub hop: i64,
    pub delivery_status: String,
    #[sqlx(json(nullable))]
    pub failure: Option<pontia_core::domain::FailureInfo>,
    pub created_at: String,
    #[serde(skip)]
    pub(crate) timeline_ms: i64,
}

impl ConversationService {
    /// Called before accepting requests after daemon startup. Replaying a send whose receipt
    /// was lost could duplicate a delivered prompt.
    pub async fn recover_peer_deliveries(&self) -> Result<()> {
        sqlx::query("UPDATE bot_peer_messages SET delivery_status='unknown' WHERE delivery_status='pending'")
            .execute(&self.control.db()).await?;
        Ok(())
    }

    pub async fn peer_list(&self, session: &str) -> Result<Vec<PeerBot>> {
        let (sender, topic) = self.require_conversation_session(session).await?;
        let mut peers = Vec::new();
        for bot in self.records.list().await? {
            if topic.is_some() || bot.bot_id != sender {
                peers.push(PeerBot {
                    status: self.status(&bot).await?,
                    bot_id: bot.bot_id,
                    name: bot.name,
                    description: bot.description,
                });
            }
        }
        Ok(peers)
    }

    pub async fn peer_send(&self, session: &str, input: PeerSend) -> Result<PeerMessage> {
        let (bot, topic) = self.require_conversation_session(session).await?;
        let sender = self.records.get(&bot).await?;
        self.send_internal(session, sender, topic.as_deref(), None, input)
            .await
    }

    pub async fn topic_send(&self, session: &str, input: TopicSend) -> Result<PeerMessage> {
        let (bot, from_topic) = self.require_conversation_session(session).await?;
        let sender = self.records.get(&bot).await?;
        let to_topic = input.topic_id;
        match (&to_topic, input.to_main) {
            (Some(_), false) => (),
            (None, true) if from_topic.is_some() => (),
            (None, true) => {
                return Err(Error::Conflict {
                    code: "bot_session_required",
                    message: "An active Topic Session is required".into(),
                });
            }
            _ => return Err(Error::Domain("Choose either topic_id or to_main".into())),
        }
        let request = PeerSend {
            to_bot_id: input.to_main.then_some(bot),
            reply_to_id: input.reply_to_id,
            message: input.message,
        };
        self.send_internal(
            session,
            sender,
            from_topic.as_deref(),
            to_topic.as_deref(),
            request,
        )
        .await
    }

    async fn send_internal(
        &self,
        session: &str,
        sender: Bot,
        from_topic: Option<&str>,
        to_topic: Option<&str>,
        input: PeerSend,
    ) -> Result<PeerMessage> {
        let message = self
            .record_peer_message(session, &sender, from_topic, to_topic, input)
            .await?;
        self.activity(&sender.bot_id)
            .notify(ConversationUpdate::Changed);
        if message.to_bot_id != sender.bot_id {
            self.activity(&message.to_bot_id)
                .notify(ConversationUpdate::Changed);
        }
        let reply = match (from_topic, to_topic) {
            (Some(id), _) => format!("topic send --topic-id {id}"),
            (_, Some(_)) if message.to_bot_id == sender.bot_id => "topic send --to-main".into(),
            _ => "peer send".into(),
        };
        let hop = format!("{}/{MAX_HOPS}", message.hop);
        let reply = format!("pontia bot {reply} --reply-to {}", message.id);
        let mut attributes = vec![
            ("sender_bot_id", sender.bot_id.as_str()),
            ("sender_name", sender.name.as_str()),
        ];
        if let Some(topic) = from_topic {
            attributes.push(("sender_topic_id", topic));
        }
        attributes.extend([
            ("message_id", message.id.as_str()),
            ("thread_id", message.thread_id.as_str()),
            ("hop", &hop),
            ("reply", &reply),
        ]);
        let prompt = source_message("bot", &attributes, &message.content);
        let service = self.clone();
        let id = message.id.clone();
        let target = message.to_bot_id.clone();
        let source_topic = message.from_topic_id.clone();
        let target_topic = message.to_topic_id.clone();
        tokio::spawn(async move {
            service
                .deliver_peer(
                    &id,
                    &sender.bot_id,
                    &target,
                    target_topic.as_deref(),
                    &prompt,
                )
                .await;
            if let Some(topic_id) = target_topic {
                service
                    .activity(&target)
                    .notify(ConversationUpdate::TopicChanged { topic_id });
            }
            if let Some(topic_id) = source_topic {
                service
                    .activity(&sender.bot_id)
                    .notify(ConversationUpdate::TopicChanged { topic_id });
            }
        });
        Ok(message)
    }

    async fn record_peer_message(
        &self,
        session: &str,
        sender: &Bot,
        from_topic: Option<&str>,
        to_topic: Option<&str>,
        input: PeerSend,
    ) -> Result<PeerMessage> {
        if input.message.trim().is_empty() {
            return Err(Error::Domain("Peer message is empty".into()));
        }
        let pool = self.control.db();
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let current: bool = if let Some(topic) = from_topic {
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM bot_topics t JOIN sessions s ON s.application_ref=t.session_ref WHERE t.bot_id=? AND t.id=? AND t.status='open' AND s.session_id=? AND s.state NOT IN ('error','exited'))")
                .bind(&sender.bot_id).bind(topic).bind(session).fetch_one(&mut *tx).await?
        } else {
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM bots WHERE bot_id=? AND current_session_id=?)",
            )
            .bind(&sender.bot_id)
            .bind(session)
            .fetch_one(&mut *tx)
            .await?
        };
        if !current {
            return Err(Error::Conflict {
                code: "bot_session_required",
                message: "Bot Session changed".into(),
            });
        }
        let requested_bot = if let Some(topic) = to_topic {
            let (owner, status): (String, String) =
                sqlx::query_as("SELECT bot_id,status FROM bot_topics WHERE id=?")
                    .bind(topic)
                    .fetch_optional(&mut *tx)
                    .await?
                    .ok_or_else(|| Error::NotFound("Topic not found".into()))?;
            if status != "open" {
                return Err(Error::StateConflict("Topic is archived".into()));
            }
            Some(owner)
        } else {
            input.to_bot_id
        };
        let id = format!("bpmsg_{}", uuid::Uuid::now_v7());
        let (target, thread, hop) = if let Some(reply) = &input.reply_to_id {
            let parent: PeerMessage = sqlx::query_as(
                "SELECT * FROM bot_peer_messages WHERE id = ? AND ((from_bot_id = ? AND from_topic_id IS ? AND to_topic_id IS ?) OR
                    (to_bot_id = ? AND to_topic_id IS ? AND from_topic_id IS ?))"
            )
                .bind(reply)
                .bind(&sender.bot_id).bind(from_topic).bind(to_topic)
                .bind(&sender.bot_id).bind(from_topic).bind(to_topic)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| Error::NotFound("Peer message not found".into()))?;
            let other = if parent.from_bot_id == sender.bot_id
                && parent.from_topic_id.as_deref() == from_topic
            {
                parent.to_bot_id
            } else {
                parent.from_bot_id
            };
            if requested_bot.is_some_and(|bot| bot != other) {
                return Err(Error::Domain(
                    "Reply target differs from the other Bot in this thread".into(),
                ));
            }
            (other, parent.thread_id, parent.hop + 1)
        } else {
            (
                requested_bot.ok_or_else(|| {
                    Error::Domain("A peer Bot or reply target is required".into())
                })?,
                id.clone(),
                1,
            )
        };
        if target == sender.bot_id && from_topic == to_topic {
            return Err(Error::Domain("A Bot cannot send to itself".into()));
        }
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM bots WHERE bot_id=?)")
            .bind(&target)
            .fetch_one(&mut *tx)
            .await?;
        if !exists {
            return Err(Error::NotFound(format!("Bot {target} not found")));
        }
        if hop > MAX_HOPS {
            return Err(Error::StateConflict("Peer thread reached six hops".into()));
        }
        // The user message ID distinguishes resets even when consecutive inserts share a timestamp.
        let last_user: Option<String> = sqlx::query_scalar(
            "SELECT id FROM bot_messages WHERE rowid = max(
                coalesce((SELECT max(rowid) FROM bot_messages WHERE bot_id=? AND kind='user_input'), 0),
                coalesce((SELECT max(rowid) FROM bot_messages WHERE bot_id=? AND kind='user_input'), 0)
            )"
        )
            .bind(&sender.bot_id)
            .bind(&target)
            .fetch_optional(&mut *tx)
            .await?;
        let marker = last_user.unwrap_or_default();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM bot_peer_messages WHERE last_user_message_id=? AND
            ((from_bot_id=? AND to_bot_id=? AND from_topic_id IS ? AND to_topic_id IS ?) OR (from_bot_id=? AND to_bot_id=? AND from_topic_id IS ? AND to_topic_id IS ?))",
        )
        .bind(&marker)
        .bind(&sender.bot_id)
        .bind(&target).bind(from_topic).bind(to_topic)
        .bind(&target)
        .bind(&sender.bot_id).bind(to_topic).bind(from_topic)
        .fetch_one(&mut *tx)
        .await?;
        if count >= 6 {
            return Err(Error::StateConflict(
                "Pair needs a new user message before continuing".into(),
            ));
        }
        let recent: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM bot_peer_messages WHERE from_bot_id=? AND from_topic_id IS ?
             AND timeline_ms > round(unixepoch('now','subsec') * 1000) - 300000",
        )
        .bind(&sender.bot_id)
        .bind(from_topic)
        .fetch_one(&mut *tx)
        .await?;
        if recent >= 10 {
            return Err(Error::StateConflict(
                "Bot reached ten peer messages in five minutes".into(),
            ));
        }
        let message: PeerMessage = sqlx::query_as("INSERT INTO bot_peer_messages (id, thread_id, reply_to_id, from_bot_id, to_bot_id, from_topic_id, to_topic_id, content, hop, last_user_message_id)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING *")
            .bind(&id)
            .bind(&thread)
            .bind(input.reply_to_id)
            .bind(&sender.bot_id)
            .bind(&target)
            .bind(from_topic).bind(to_topic)
            .bind(&input.message)
            .bind(hop)
            .bind(marker)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(message)
    }

    async fn deliver_peer(
        &self,
        id: &str,
        sender: &str,
        target: &str,
        topic: Option<&str>,
        prompt: &str,
    ) {
        let (status, failure) = match self
            .deliver_input_with_mode(target, topic, prompt, SendMode::Queue)
            .await
        {
            Ok(BotInputDelivery::Accepted) => ("accepted", None),
            Ok(BotInputDelivery::Queued) => ("queued", None),
            Err(Error::ControlUnknown(reason)) => {
                tracing::warn!(%id, %reason, "Peer delivery unconfirmed");
                ("unknown", None)
            }
            Err(error) => {
                tracing::warn!(%id, %error, "Peer delivery failed");
                (
                    "failed",
                    Some(pontia_core::domain::FailureInfo::from_message(
                        &error.to_string(),
                    )),
                )
            }
        };
        if let Err(error) =
            sqlx::query("UPDATE bot_peer_messages SET delivery_status=?, failure=? WHERE id=?")
                .bind(status)
                .bind(failure.map(sqlx::types::Json))
                .bind(id)
                .execute(&self.control.db())
                .await
        {
            tracing::error!(%id, %error, "Cannot record peer delivery status");
        }
        self.activity(target).notify(ConversationUpdate::Changed);
        if sender != target {
            self.activity(sender).notify(ConversationUpdate::Changed);
        }
    }
}

pub(crate) enum PeerScope<'a> {
    Bot(&'a str),
    Topic { bot: &'a str, topic: &'a str },
    OtherBots(&'a str),
}

pub(crate) async fn peer_page<'e>(
    db: impl Executor<'e, Database = Sqlite>,
    scope: PeerScope<'_>,
    page: TimePage<'_>,
    limit: u32,
    id: Option<&str>,
) -> Result<Vec<PeerMessage>> {
    let mut q = sqlx::QueryBuilder::new(
        "SELECT p.*,
        (SELECT title FROM bot_topics WHERE id=p.from_topic_id) AS from_topic_title,
        (SELECT title FROM bot_topics WHERE id=p.to_topic_id) AS to_topic_title
        FROM bot_peer_messages p WHERE ",
    );
    match scope {
        PeerScope::Bot(bot) => {
            q.push("(from_bot_id=")
                .push_bind(bot)
                .push(" OR to_bot_id=")
                .push_bind(bot)
                .push(")");
        }
        PeerScope::OtherBots(bot) => {
            q.push("from_bot_id <> to_bot_id AND ((from_bot_id=")
                .push_bind(bot)
                .push(" AND from_topic_id IS NULL) OR (to_bot_id=")
                .push_bind(bot)
                .push(" AND to_topic_id IS NULL))");
        }
        PeerScope::Topic { bot, topic } => {
            q.push("((from_bot_id=")
                .push_bind(bot)
                .push(" AND from_topic_id=")
                .push_bind(topic)
                .push(") OR (to_bot_id=")
                .push_bind(bot)
                .push(" AND to_topic_id=")
                .push_bind(topic)
                .push("))");
        }
    }
    if let Some(id) = id {
        q.push(" AND id=").push_bind(id);
    }
    if let TimePage::Before(ms, id) | TimePage::After(ms, id) = page {
        q.push(if matches!(page, TimePage::After(..)) {
            " AND (timeline_ms,id) > ("
        } else {
            " AND (timeline_ms,id) < ("
        });
        q.push_bind(ms).push(",").push_bind(id).push(")");
    }
    q.push(if matches!(page, TimePage::After(..)) {
        " ORDER BY timeline_ms,id LIMIT "
    } else {
        " ORDER BY timeline_ms DESC,id DESC LIMIT "
    })
    .push_bind(limit);
    Ok(q.build_query_as().fetch_all(db).await?)
}
