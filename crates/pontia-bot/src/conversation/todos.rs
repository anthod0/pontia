use pontia_core::Result;

use super::{ConversationService, ConversationUpdate};
use crate::messages::{BotMessage, TodoAction, TodoList};

impl ConversationService {
    pub async fn todos(&self, bot_id: &str) -> Result<TodoList> {
        self.todos_in_topic(bot_id, None).await
    }

    pub async fn todos_in_topic(&self, bot_id: &str, topic: Option<&str>) -> Result<TodoList> {
        self.records.get(bot_id).await?;
        self.messages.todos(bot_id, topic).await
    }

    pub async fn change_todo(
        &self,
        bot_id: &str,
        id: &str,
        action: TodoAction,
    ) -> Result<BotMessage> {
        let (message, changed, previous) = self
            .messages
            .change_todo(bot_id, id, action, "user")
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
                bot_id: Some(bot_id.into()),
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
        let bot = self.require_bot(session_id).await?;
        let (message, changed, _) = self
            .messages
            .change_todo(&bot.bot_id, id, action, "bot")
            .await?;
        if changed {
            self.activity(&bot.bot_id)
                .notify(ConversationUpdate::Message {
                    message: message.clone(),
                });
        }
        Ok((message, changed))
    }
}
