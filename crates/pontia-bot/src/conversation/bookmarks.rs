use super::{ConversationService, ConversationUpdate};
use crate::messages::BotMessage;
use pontia_core::Result;

impl ConversationService {
    pub async fn bookmarks(&self, bot_id: &str) -> Result<Vec<BotMessage>> {
        self.records.get(bot_id).await?;
        self.messages.bookmarks(bot_id).await
    }

    pub async fn change_bookmark(
        &self,
        bot_id: &str,
        id: &str,
        marked: bool,
    ) -> Result<BotMessage> {
        let activity = self.activity(bot_id);
        let _recording = activity.recording.lock().await;
        self.records.active(bot_id).await?;
        let (message, changed) = self.messages.change_bookmark(bot_id, id, marked).await?;
        if changed {
            self.activity(bot_id).notify(ConversationUpdate::Message {
                message: message.clone(),
            });
        }
        Ok(message)
    }
}
