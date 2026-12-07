use pontia_agent_control::{DeliveryError, InputPayload, SendMode};
use pontia_core::{Error, Result};

use super::{Activity, ConversationService, ConversationUpdate, SentBotMessage};
use crate::{
    delivery::{BotInputDelivery, send_input},
    messages::MessageKind,
    records::Bot,
    user::{ReplaceUser, UserFile, UserService},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeliveryMode {
    StartIfNeeded(SendMode),
    LiveOnly,
}

enum Input {
    New(String, Option<String>),
    Retry(String),
}

struct PendingInput<'a> {
    activity: &'a Activity,
    id: &'a str,
}

impl Drop for PendingInput<'_> {
    fn drop(&mut self) {
        self.activity.pending_inputs.lock().unwrap().remove(self.id);
    }
}

impl Activity {
    fn track_input<'a>(&'a self, id: &'a str) -> PendingInput<'a> {
        self.pending_inputs.lock().unwrap().insert(id.into());
        PendingInput { activity: self, id }
    }
}

impl ConversationService {
    pub fn system_notices(&self) -> crate::system_notices::SystemNoticeService {
        crate::system_notices::SystemNoticeService::new(
            self.clone(),
            self.control.clone(),
            self.notices.subscribe(),
        )
    }

    pub fn notify_system(&self, bot_id: &str, key: &str, text: String) {
        let _ = self.notices.send(crate::system_notices::BotNotice {
            bot_id: Some(bot_id.into()),
            key: key.into(),
            text,
        });
    }

    /// Saves a Dashboard edit of USER.md and tells every live Bot about the new
    /// text, so none keeps working from the copy in its handoff context.
    pub async fn replace_user_file(
        &self,
        user: &UserService,
        input: ReplaceUser,
    ) -> std::result::Result<UserFile, crate::user::Error> {
        let (file, changed) = user.replace(input).await?;
        if changed {
            let _ = self.notices.send(crate::system_notices::BotNotice {
                bot_id: None,
                key: "user".into(),
                text: crate::handoff::user_edited_notice(&file.text),
            });
        }
        Ok(file)
    }

    pub async fn send(&self, bot_id: &str, content: &str) -> Result<SentBotMessage> {
        self.send_in_topic(bot_id, content, None).await
    }

    pub async fn send_in_topic(
        &self,
        bot_id: &str,
        content: &str,
        topic_id: Option<&str>,
    ) -> Result<SentBotMessage> {
        self.start_delivery(
            bot_id,
            Input::New(content.to_owned(), topic_id.map(str::to_owned)),
        )
        .await
    }

    pub async fn retry(&self, bot_id: &str, message_id: &str) -> Result<SentBotMessage> {
        self.start_delivery(bot_id, Input::Retry(message_id.into()))
            .await
    }

    async fn start_delivery(&self, bot_id: &str, input: Input) -> Result<SentBotMessage> {
        let service = self.clone();
        let bot_id = bot_id.to_owned();
        tokio::spawn(async move { service.submit(&bot_id, input).await })
            .await
            .map_err(|error| Error::Domain(format!("Bot delivery task failed: {error}")))?
    }

    async fn submit(&self, bot_id: &str, input: Input) -> Result<SentBotMessage> {
        self.records.get(bot_id).await?;
        let activity = self.activity(bot_id);
        let recording = activity.recording.lock().await;
        let message = match input {
            Input::New(content, topic) => {
                self.messages
                    .append_in_topic(bot_id, MessageKind::UserInput, &content, topic.as_deref())
                    .await?
            }
            Input::Retry(id) => self.messages.retry(bot_id, &id).await?,
        };
        let pending = activity.track_input(&message.id);
        self.await_reply(bot_id).await?;
        activity.notify(ConversationUpdate::Message {
            message: message.clone(),
        });
        drop(recording);
        let _delivery = activity.delivery.lock().await;
        let result = self
            .deliver(
                bot_id,
                &message.content,
                &activity,
                None,
                DeliveryMode::StartIfNeeded(SendMode::Immediate),
                Some(&message.id),
            )
            .await;
        // The generation worker skips the Bot while delivery owns the gate. Catch
        // a client that finished before acknowledging input; the worker retries on error.
        if result.is_ok()
            && let Err(error) = self.settle_reply_checks(bot_id, &activity).await
        {
            tracing::warn!(%bot_id, %error, "Could not settle Bot reply checks after delivery");
        }
        let _recording = activity.recording.lock().await;
        drop(pending);
        match result {
            Ok(delivery) => {
                if let Some(message) = self.messages.resolve_quoted_todo(&message).await? {
                    activity.notify(ConversationUpdate::Message { message });
                }
                activity.notify(ConversationUpdate::Changed);
                Ok(SentBotMessage { message, delivery })
            }
            Err(error) => {
                tracing::warn!(%bot_id, message_id = %message.id, %error, "Bot input delivery failed");
                let failed = self.messages.fail(&message).await?;
                activity.notify(ConversationUpdate::Message {
                    message: failed.clone(),
                });
                Ok(SentBotMessage {
                    message: failed,
                    delivery: None,
                })
            }
        }
    }

    /// Routes input by stable Bot identity, resolving the current Session at delivery time.
    pub async fn deliver_input(&self, bot_id: &str, input: &str) -> Result<BotInputDelivery> {
        self.deliver_input_with_mode(bot_id, input, SendMode::Immediate)
            .await
    }

    pub(super) async fn deliver_input_with_mode(
        &self,
        bot_id: &str,
        input: &str,
        mode: SendMode,
    ) -> Result<BotInputDelivery> {
        self.deliver_notification(bot_id, input, DeliveryMode::StartIfNeeded(mode))
            .await
            .map(|delivery| delivery.expect("StartIfNeeded resolves a Bot Session"))
    }

    pub(crate) async fn deliver_system_notice(&self, bot_id: &str, input: &str) -> Result<()> {
        self.deliver_notification(bot_id, input, DeliveryMode::LiveOnly)
            .await
            .map(|_| ())
    }

    async fn deliver_notification(
        &self,
        bot_id: &str,
        input: &str,
        mode: DeliveryMode,
    ) -> Result<Option<BotInputDelivery>> {
        let activity = self.activity(bot_id);
        let revision = activity.switch_failure.lock().unwrap().0;
        let _guard = activity.delivery.lock().await;
        let bot = self.records.get(bot_id).await?;
        if mode == DeliveryMode::LiveOnly {
            let Some(id) = bot.current_session_id else {
                return Ok(None);
            };
            let session = self.control.queries().session_snapshot(&id).await?;
            if !session.is_some_and(|s| !matches!(s.state.as_str(), "exited" | "error")) {
                return Ok(None);
            }
        }
        let id = uuid::Uuid::now_v7().to_string();
        let pending = activity.track_input(&id);
        self.await_reply(bot_id).await?;
        activity.notify(ConversationUpdate::Changed);
        let result = self
            .deliver(bot_id, input, &activity, Some(revision), mode, None)
            .await;
        drop(pending);
        activity.notify(ConversationUpdate::Changed);
        result
    }

    async fn deliver(
        &self,
        bot_id: &str,
        input: &str,
        activity: &Activity,
        revision: Option<u64>,
        mode: DeliveryMode,
        user_message: Option<&str>,
    ) -> Result<Option<BotInputDelivery>> {
        if let Some(revision) = revision {
            let failure = activity.switch_failure.lock().unwrap();
            if failure.0 != revision {
                return Err(failure
                    .1
                    .as_ref()
                    .expect("failed switch has a reason")
                    .error());
            }
        }
        self.await_reply(bot_id).await?;
        self.rotate(bot_id, activity, time::OffsetDateTime::now_utc())
            .await?;
        let bot = self.records.get(bot_id).await?;
        let previous = bot.current_session_id.clone();
        let Some(session_id) = self.delivery_session(bot, activity, mode).await? else {
            return Ok(None);
        };
        let send_mode = match mode {
            DeliveryMode::StartIfNeeded(mode) => mode,
            DeliveryMode::LiveOnly => SendMode::Immediate,
        };
        let result = self
            .submit_to_session(
                bot_id,
                &session_id,
                activity,
                input,
                user_message,
                send_mode,
            )
            .await;
        let Err(Error::Unavailable(reason)) = &result else {
            return result.map(Some);
        };
        let bot = self.records.get(bot_id).await?;
        // Only a reused Session that the client can no longer serve is replaced, and only once.
        if previous.as_deref() != Some(&session_id)
            || !self.supports_bot_client(&bot.client_type, &bot.client_key)
        {
            return result.map(Some);
        }
        tracing::warn!(%bot_id, %session_id, %reason, "Replacing a Bot Session that cannot accept input");
        if let Err(error) = self
            .control
            .session_commands()
            .terminate_session(&session_id)
            .await
        {
            tracing::warn!(%bot_id, %session_id, %error, "Cannot terminate the replaced Bot Session");
        }
        let bot = self.records.set_current_session(bot_id, None).await?;
        activity.notify(ConversationUpdate::Reset);
        let Some(session_id) = self.delivery_session(bot, activity, mode).await? else {
            return Ok(None);
        };
        self.submit_to_session(
            bot_id,
            &session_id,
            activity,
            input,
            user_message,
            send_mode,
        )
        .await
        .map(Some)
    }

    async fn delivery_session(
        &self,
        bot: Bot,
        activity: &Activity,
        mode: DeliveryMode,
    ) -> Result<Option<String>> {
        if mode == DeliveryMode::LiveOnly {
            return Ok(bot.current_session_id);
        }
        let bot_id = bot.bot_id.clone();
        self.current_session(bot, activity)
            .await
            .map(Some)
            .inspect_err(|error| self.generation_error(&bot_id, activity, error))
    }

    async fn quote_in_context(
        &self,
        bot_id: &str,
        session_id: &str,
        activity: &Activity,
        target_id: &str,
    ) -> Result<bool> {
        let created_at: Option<String> = sqlx::query_scalar(
            "SELECT created_at FROM bot_messages WHERE bot_id = ? AND id = ? AND status = 'normal'",
        )
        .bind(bot_id)
        .bind(target_id)
        .fetch_optional(&self.control.db())
        .await?;
        let Some(created_at) = created_at else {
            return Ok(false);
        };
        if activity
            .handoff_messages
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|(id, messages)| id == session_id && messages.contains(target_id))
        {
            return Ok(true);
        }
        let queries = self.control.queries();
        let sessions = queries
            .session_creation_summaries(&[session_id.to_owned()])
            .await?;
        if !sessions.first().is_some_and(|s| created_at >= s.created_at) {
            return Ok(false);
        }
        Ok(queries
            .session_event_page(
                session_id,
                &[pontia_core::domain::EventType::SessionCompactionCompleted],
                pontia_agent_control::queries::TimePage::Latest,
                1,
            )
            .await?
            .is_empty())
    }

    async fn submit_to_session(
        &self,
        bot_id: &str,
        session_id: &str,
        activity: &Activity,
        input: &str,
        user_message: Option<&str>,
        send_mode: SendMode,
    ) -> Result<BotInputDelivery> {
        let snapshot = self
            .control
            .queries()
            .session_snapshot(session_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Session {session_id} not found")))?;
        let position = snapshot.event_position;
        let payload = if let Some(id) = user_message {
            let content = if let Some(quote) = crate::quote::Quote::for_prompt(input) {
                quote.format_for_prompt(
                    self.quote_in_context(bot_id, session_id, activity, &quote.target.0)
                        .await?,
                )
            } else {
                input.into()
            };
            let topic_header = self
                .topics()
                .user_reply_topic(bot_id, id)
                .await?
                .map(|t| {
                    format!(
                        "\nTopic: {} ({})",
                        t.title.split_whitespace().collect::<Vec<_>>().join(" "),
                        t.id
                    )
                })
                .unwrap_or_default();
            self.track_user_delivery(bot_id, session_id, id, position)
                .await?;
            InputPayload::from(format!(
                "Source: User\nMessage: {id}{topic_header}\n\n{content}"
            ))
            .with_metadata(serde_json::json!({"correlation_id": id}))
        } else {
            InputPayload::from(input)
        };
        sqlx::query(
            "UPDATE bots SET awaiting_reply = 1, awaiting_reply_after = ? WHERE bot_id = ?",
        )
        .bind(position)
        .bind(bot_id)
        .execute(&self.control.db())
        .await?;
        let result = send_input(&self.control, session_id, payload, send_mode).await;
        if result.is_err()
            && let Some(id) = user_message
        {
            self.drop_reply_check(id).await?;
        }
        if result.is_err() && !matches!(&result, Err(DeliveryError::Uncertain(_))) {
            sqlx::query("UPDATE bots SET awaiting_reply = 0 WHERE bot_id = ?")
                .bind(bot_id)
                .execute(&self.control.db())
                .await?;
        }
        result.map(BotInputDelivery::from).map_err(Error::from)
    }
}
