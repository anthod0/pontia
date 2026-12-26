use pontia_core::Result;

use super::{ConversationService, ConversationUpdate};
use crate::messages::{BotMessage, TodoAction, TodoList, TodoScope};

impl ConversationService {
    pub async fn todos(&self, bot_id: &str) -> Result<TodoList> {
        self.scoped_todos(bot_id, TodoScope::All).await
    }

    pub async fn scoped_todos(&self, bot_id: &str, scope: TodoScope<'_>) -> Result<TodoList> {
        self.records.get(bot_id).await?;
        self.messages.todos(bot_id, scope).await
    }

    pub async fn change_todo(
        &self,
        bot_id: &str,
        id: &str,
        action: TodoAction,
    ) -> Result<BotMessage> {
        let activity = self.activity(bot_id);
        let _recording = activity.recording.lock().await;
        self.records.active(bot_id).await?;
        let (message, changed, previous) = self
            .messages
            .change_todo(bot_id, id, action, "user", None)
            .await?;
        if changed {
            let speaker = message.kind.speaker();
            let description = match (action, previous) {
                (TodoAction::Mark, Some(crate::messages::Todo::Done { by, .. })) => format!(
                    "User reopened todo on {speaker} message {id} (previously closed by {by})"
                ),
                (TodoAction::Mark, _) => format!("User marked {speaker} message {id} as todo"),
                (TodoAction::Resolve, _) => {
                    format!("User cancelled todo on {speaker} message {id}")
                }
            };
            let summary = crate::messages::summary(message.kind, &message.content, 80);
            let _ = self.notices.send(crate::system_notices::BotNotice {
                topics: message.topics.iter().map(|t| t.id.clone()).collect(),
                bot_id: bot_id.into(),
                key: format!("todo:{id}"),
                text: format!("{description}: {summary:?}"),
            });
            self.activity(bot_id).notify(ConversationUpdate::Message {
                message: message.clone(),
            });
        }
        Ok(message)
    }

    pub async fn session_todo(
        &self,
        session_id: &str,
        id: &str,
        action: TodoAction,
    ) -> Result<(BotMessage, bool)> {
        let (bot, topic) = self.require_conversation_session(session_id).await?;
        let (message, changed, _) = self
            .messages
            .change_todo(&bot, id, action, "bot", topic.as_deref())
            .await?;
        if changed {
            self.target_activity(&bot, topic.as_deref())
                .notify(ConversationUpdate::Message {
                    message: message.clone(),
                });
        }
        Ok((message, changed))
    }
}
