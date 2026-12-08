use super::{BotRole, ConversationService};
use crate::messages::{Attachment, BotMessage, SearchType};
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChatQuery {
    Search {
        query: String,
        #[serde(default, rename = "type")]
        kind: SearchType,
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
    Search(ChatSearchPage),
    Topic(Box<crate::messages::topics::TopicMessagesPage>),
    Context { messages: Vec<BotMessage> },
}

#[derive(Serialize)]
pub struct ChatSearchPage {
    messages: Vec<ChatSearchHit>,
    next_before: Option<String>,
}

#[derive(Serialize)]
pub struct ChatSearchHit {
    id: String,
    created_at: String,
    sender: &'static str,
    content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    attachments: Option<Vec<Attachment>>,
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
            ChatQuery::Search {
                query,
                kind,
                before,
                limit,
            } => {
                let bot_id = self.history_reader_bot_id(session_id).await?;
                let page = self
                    .search_messages(&bot_id, &query, kind, before.as_deref(), limit)
                    .await?;
                Ok(ChatResult::Search(ChatSearchPage {
                    messages: page
                        .messages
                        .into_iter()
                        .map(|hit| ChatSearchHit {
                            id: hit.message.id,
                            created_at: hit.message.created_at,
                            sender: match hit.message.kind {
                                crate::messages::MessageKind::UserInput => "user",
                                crate::messages::MessageKind::BotReply => "bot",
                            },
                            content: hit.message.content,
                            attachments: hit.attachments,
                        })
                        .collect(),
                    next_before: page.next_before,
                }))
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
