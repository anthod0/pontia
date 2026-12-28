use super::{BotRole, ConversationService};
use crate::messages::BotMessage;
use pontia_agent_control::queries::TimePage;
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChatQuery {
    Search {
        #[serde(skip_serializing_if = "Option::is_none")]
        bot_id: Option<String>,
        query: String,
        before: Option<String>,
        limit: u32,
    },
    Main {
        #[serde(skip_serializing_if = "Option::is_none")]
        bot_id: Option<String>,
        before: Option<String>,
        limit: u32,
    },
    Topic {
        #[serde(skip_serializing_if = "Option::is_none")]
        bot_id: Option<String>,
        topic_id: String,
        before: Option<String>,
        limit: u32,
    },
    Context {
        #[serde(skip_serializing_if = "Option::is_none")]
        bot_id: Option<String>,
        message_id: String,
        radius: u32,
    },
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum ChatResult {
    Search(crate::memory::ChatSearchPage),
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
        self.require_history_reader(session_id).await?;
        match query {
            ChatQuery::Search {
                bot_id,
                query,
                before,
                limit,
            } => {
                let page = self
                    .messages
                    .search(
                        bot_id.as_deref(),
                        &query,
                        crate::messages::SearchType::All,
                        before.as_deref(),
                        limit,
                    )
                    .await?;
                Ok(ChatResult::Search(page.into()))
            }
            ChatQuery::Topic {
                bot_id,
                topic_id,
                before,
                limit,
            } => {
                let page = self
                    .topics()
                    .topic_chat_history(bot_id.as_deref(), &topic_id, before.as_deref(), limit)
                    .await?;
                Ok(ChatResult::Topic(Box::new(page)))
            }
            ChatQuery::Main {
                bot_id,
                before,
                limit,
            } => {
                if !(1..=100).contains(&limit) {
                    return Err(Error::Domain("limit must be between 1 and 100".into()));
                }
                let bound = match before.as_deref() {
                    Some(id) => {
                        let anchor = self
                            .messages
                            .timeline_message(bot_id.as_deref(), id)
                            .await?
                            .ok_or_else(|| Error::Domain("Invalid chat history cursor".into()))?;
                        TimePage::Before(anchor.timeline_ms, id)
                    }
                    None => TimePage::Latest,
                };
                let mut rows = self
                    .messages
                    .timeline_page(bot_id.as_deref(), bound, limit + 1)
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
            ChatQuery::Context {
                bot_id,
                message_id,
                radius,
            } => {
                if radius > 50 {
                    return Err(Error::Domain("radius must be between 0 and 50".into()));
                }
                Ok(ChatResult::Context {
                    messages: self
                        .messages
                        .chronological_context(bot_id.as_deref(), &message_id, radius)
                        .await?,
                })
            }
        }
    }

    async fn require_history_reader(&self, session_id: &str) -> Result<()> {
        if self.bot_for_session(session_id).await?.is_some()
            || self.topic_owner(session_id).await?.is_some()
            || matches!(
                self.active_helper(session_id).await?,
                Some((_, BotRole::Retrieval))
            )
        {
            Ok(())
        } else {
            Err(Error::Conflict {
                code: "bot_session_required",
                message: "Chat history requires an active Main Bot, Topic Bot, or retrieval helper"
                    .into(),
            })
        }
    }
}
