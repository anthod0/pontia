use super::{BotRole, ConversationService};
use crate::messages::BotMessage;
use pontia_agent_control::queries::TimePage;
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChatQuery {
    Main {
        before: Option<String>,
        limit: u32,
    },
    Topic {
        topic_id: String,
        before: Option<String>,
        limit: u32,
    },
    Context {
        message_id: String,
        radius: u32,
    },
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum ChatResult {
    Main {
        messages: Vec<BotMessage>,
        next_before: Option<String>,
    },
    Topic(Box<crate::messages::topics::TopicMessagesPage>),
    Context {
        messages: Vec<BotMessage>,
    },
}

impl ConversationService {
    pub async fn chat_history(&self, session_id: &str, query: ChatQuery) -> Result<ChatResult> {
        match query {
            ChatQuery::Topic {
                topic_id,
                before,
                limit,
            } => {
                let bot_id = match self.topic_owner(session_id).await? {
                    Some((bot, _)) => bot,
                    None => self.require_bot(session_id).await?.bot_id,
                };
                let page = self
                    .topics()
                    .topic_chat_history(&bot_id, &topic_id, before.as_deref(), limit)
                    .await?;
                Ok(ChatResult::Topic(Box::new(page)))
            }
            ChatQuery::Main { before, limit } => {
                let bot_id = self.history_reader_bot_id(session_id).await?;
                if !(1..=100).contains(&limit) {
                    return Err(Error::Domain("limit must be between 1 and 100".into()));
                }
                let bound = match before.as_deref() {
                    Some(id) => {
                        let anchor = self
                            .messages
                            .timeline_message(&bot_id, id)
                            .await?
                            .ok_or_else(|| Error::Domain("Invalid chat history cursor".into()))?;
                        TimePage::Before(anchor.timeline_ms, id)
                    }
                    None => TimePage::Latest,
                };
                let mut rows = self
                    .messages
                    .timeline_page(&bot_id, bound, limit + 1)
                    .await?;
                let more = rows.len() > limit as usize;
                rows.truncate(limit as usize);
                let next_before = more.then(|| rows.last().unwrap().message.id.clone());
                let messages = rows.into_iter().rev().map(|row| row.message).collect();
                Ok(ChatResult::Main {
                    messages,
                    next_before,
                })
            }
            ChatQuery::Context { message_id, radius } => {
                let bot_id = self.history_reader_bot_id(session_id).await?;
                if radius > 50 {
                    return Err(Error::Domain("radius must be between 0 and 50".into()));
                }
                Ok(ChatResult::Context {
                    messages: self
                        .messages
                        .chronological_context(&bot_id, &message_id, radius)
                        .await?,
                })
            }
        }
    }

    async fn history_reader_bot_id(&self, session_id: &str) -> Result<String> {
        if let Some(bot) = self.bot_for_session(session_id).await? {
            Ok(bot.bot_id)
        } else if let Some((bot_id, _)) = self.topic_owner(session_id).await? {
            Ok(bot_id)
        } else if let Some((bot_id, BotRole::Retrieval)) = self.active_helper(session_id).await? {
            Ok(bot_id)
        } else {
            Err(Error::Conflict {
                code: "bot_session_required",
                message: "Chat history requires an active Main Bot, Topic Bot, or retrieval helper"
                    .into(),
            })
        }
    }
}
