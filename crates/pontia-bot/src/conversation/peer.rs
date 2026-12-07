use pontia_agent_control::{SendMode, queries::TimePage};
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use subtle::ConstantTimeEq;

use super::{ConversationService, ConversationUpdate, WorkStatus};
use crate::{delivery::BotInputDelivery, records::Bot};

const MAX_HOPS: i64 = 6;
pub const PEER_TOKEN_ENV: &str = "PONTIA_BOT_PEER_TOKEN";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerSend {
    pub to_bot_id: Option<String>,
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
    pub content: String,
    pub hop: i64,
    pub delivery_status: String,
    pub created_at: String,
    #[serde(skip)]
    pub(super) timeline_ms: i64,
}

impl ConversationService {
    /// Called before accepting requests after daemon startup. Replaying a send whose receipt
    /// was lost could duplicate a delivered prompt.
    pub async fn recover_peer_deliveries(&self) -> Result<()> {
        sqlx::query("UPDATE bot_peer_messages SET delivery_status='unknown' WHERE delivery_status='pending'")
            .execute(&self.control.db()).await?;
        Ok(())
    }

    pub async fn authenticate_peer(&self, session: &str, token: Option<&str>) -> Result<()> {
        let denied = || Error::Conflict {
            code: "bot_session_required",
            message: "Peer tools require the current Bot main Session".into(),
        };
        let token = token.ok_or_else(denied)?;
        self.require_bot(session).await?;
        let env = self.control.queries().runtime_environment(session).await?;
        let expected = env.get(PEER_TOKEN_ENV).ok_or_else(denied)?;
        bool::from(expected.as_bytes().ct_eq(token.as_bytes()))
            .then_some(())
            .ok_or_else(denied)
    }

    pub async fn peer_list(&self, session: &str) -> Result<Vec<PeerBot>> {
        let sender = self.require_bot(session).await?;
        let mut peers = Vec::new();
        for bot in self.records.list().await? {
            if bot.bot_id != sender.bot_id {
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
        let sender = self.require_bot(session).await?;
        let message = self.record_peer_message(session, &sender, input).await?;
        self.activity(&sender.bot_id)
            .notify(ConversationUpdate::Changed);
        self.activity(&message.to_bot_id)
            .notify(ConversationUpdate::Changed);
        let prompt = format!(
            "Source: Bot\nSender bot_id: {}\nSender name: {}\nMessage ID: {}\nThread ID: {}\nHop: {}/{MAX_HOPS}\nReply: pontia bot peer send --reply-to {}\n\n{}",
            sender.bot_id,
            serde_json::to_string(&sender.name)?,
            message.id,
            message.thread_id,
            message.hop,
            message.id,
            message.content
        );
        let service = self.clone();
        let id = message.id.clone();
        let target = message.to_bot_id.clone();
        tokio::spawn(async move {
            service
                .deliver_peer(&id, &sender.bot_id, &target, &prompt)
                .await;
        });
        Ok(message)
    }

    async fn record_peer_message(
        &self,
        session: &str,
        sender: &Bot,
        input: PeerSend,
    ) -> Result<PeerMessage> {
        if input.message.trim().is_empty() {
            return Err(Error::Domain("Peer message is empty".into()));
        }
        let pool = self.control.db();
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let current: Option<String> = sqlx::query_scalar(
            "SELECT bot_id FROM bots WHERE bot_id = ? AND current_session_id = ?",
        )
        .bind(&sender.bot_id)
        .bind(session)
        .fetch_optional(&mut *tx)
        .await?;
        if current.is_none() {
            return Err(Error::Conflict {
                code: "bot_session_required",
                message: "Bot Session changed".into(),
            });
        }
        let id = format!("bpmsg_{}", uuid::Uuid::now_v7());
        let (target, thread, hop) = if let Some(reply) = &input.reply_to_id {
            let parent: PeerMessage = sqlx::query_as(
                "SELECT * FROM bot_peer_messages WHERE id = ? AND (from_bot_id = ? OR to_bot_id = ?)"
            )
                .bind(reply)
                .bind(&sender.bot_id)
                .bind(&sender.bot_id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| Error::NotFound("Peer message not found".into()))?;
            let other = if parent.from_bot_id == sender.bot_id {
                parent.to_bot_id
            } else {
                parent.from_bot_id
            };
            if input.to_bot_id.is_some_and(|bot| bot != other) {
                return Err(Error::Domain(
                    "Reply target differs from the other Bot in this thread".into(),
                ));
            }
            (other, parent.thread_id, parent.hop + 1)
        } else {
            (
                input.to_bot_id.ok_or_else(|| {
                    Error::Domain("A peer Bot or reply target is required".into())
                })?,
                id.clone(),
                1,
            )
        };
        if target == sender.bot_id {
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
            ((from_bot_id=? AND to_bot_id=?) OR (from_bot_id=? AND to_bot_id=?))",
        )
        .bind(&marker)
        .bind(&sender.bot_id)
        .bind(&target)
        .bind(&target)
        .bind(&sender.bot_id)
        .fetch_one(&mut *tx)
        .await?;
        if count >= 6 {
            return Err(Error::StateConflict(
                "Pair needs a new user message before continuing".into(),
            ));
        }
        let recent: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM bot_peer_messages WHERE from_bot_id=?
             AND timeline_ms > round(unixepoch('now','subsec') * 1000) - 300000",
        )
        .bind(&sender.bot_id)
        .fetch_one(&mut *tx)
        .await?;
        if recent >= 10 {
            return Err(Error::StateConflict(
                "Bot reached ten peer messages in five minutes".into(),
            ));
        }
        let message: PeerMessage = sqlx::query_as("INSERT INTO bot_peer_messages (id, thread_id, reply_to_id, from_bot_id, to_bot_id, content, hop, last_user_message_id)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING *")
            .bind(&id)
            .bind(&thread)
            .bind(input.reply_to_id)
            .bind(&sender.bot_id)
            .bind(&target)
            .bind(&input.message)
            .bind(hop)
            .bind(marker)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(message)
    }

    async fn deliver_peer(&self, id: &str, sender: &str, target: &str, prompt: &str) {
        let status = match self
            .deliver_input_with_mode(target, prompt, SendMode::Queue)
            .await
        {
            Ok(BotInputDelivery::Accepted) => "accepted",
            Ok(BotInputDelivery::Queued) => "queued",
            Err(Error::ControlUnknown(reason)) => {
                tracing::warn!(%id, %reason, "Peer delivery unconfirmed");
                "unknown"
            }
            Err(error) => {
                tracing::warn!(%id, %error, "Peer delivery failed");
                "failed"
            }
        };
        if let Err(error) = sqlx::query("UPDATE bot_peer_messages SET delivery_status=? WHERE id=?")
            .bind(status)
            .bind(id)
            .execute(&self.control.db())
            .await
        {
            tracing::error!(%id, %error, "Cannot record peer delivery status");
        }
        for bot in [target, sender] {
            self.activity(bot).notify(ConversationUpdate::Changed);
        }
    }
}

pub(crate) async fn peer_page(
    pool: &SqlitePool,
    bot: &str,
    page: TimePage<'_>,
    limit: u32,
    id: Option<&str>,
) -> Result<Vec<PeerMessage>> {
    let mut q = sqlx::QueryBuilder::new("SELECT * FROM bot_peer_messages WHERE (from_bot_id=");
    q.push_bind(bot)
        .push(" OR to_bot_id=")
        .push_bind(bot)
        .push(")");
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
    Ok(q.build_query_as().fetch_all(pool).await?)
}
