use pontia_agent_control::{DeliveryError, InputPayload, SendMode};
use pontia_core::{
    Error, Result,
    delivery::{DeliveryTarget, source_message},
};

use super::{Activity, ConversationService, ConversationUpdate, SentBotMessage};
use crate::{
    delivery::{BotInputDelivery, send_input},
    messages::MessageKind,
    records::Bot,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DeliveryMode {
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
            topics: vec![],
            bot_id: bot_id.into(),
            key: key.into(),
            text,
        });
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
        let topic_id = match &input {
            Input::New(_, topic) => topic.clone(),
            Input::Retry(id) => self
                .topics()
                .user_reply_topic(bot_id, id)
                .await?
                .map(|topic| topic.id),
        };
        let main = self.activity(bot_id);
        let _lifecycle = if topic_id.is_some() {
            Some(main.topic_lifecycle.read().await)
        } else {
            None
        };
        let activity = self.target_activity(bot_id, topic_id.as_deref());
        // Serialize topic archive with both recording and delivery.
        let topic_gate = if topic_id.is_some() {
            Some(activity.delivery.lock().await)
        } else {
            None
        };
        let recording = activity.recording.lock().await;
        let message = match input {
            Input::New(content, topic) => {
                self.messages
                    .append_in_topic(bot_id, MessageKind::UserInput, &content, topic.as_deref())
                    .await?
            }
            Input::Retry(id) => {
                if let Some(topic) = &topic_id {
                    let open: bool = sqlx::query_scalar(
                        "SELECT status='open' FROM bot_topics WHERE id=? AND bot_id=?",
                    )
                    .bind(topic)
                    .bind(bot_id)
                    .fetch_one(&self.control.db())
                    .await?;
                    if !open {
                        return Err(Error::StateConflict(
                            "Reopen the archived topic before retrying".into(),
                        ));
                    }
                }
                self.messages.retry(bot_id, &id).await?
            }
        };
        self.deliver_recorded_input(bot_id, &activity, message, recording, topic_gate)
            .await
    }

    pub(super) async fn deliver_recorded_input(
        &self,
        bot_id: &str,
        activity: &Activity,
        message: crate::messages::BotMessage,
        recording: tokio::sync::MutexGuard<'_, ()>,
        topic_gate: Option<tokio::sync::MutexGuard<'_, ()>>,
    ) -> Result<SentBotMessage> {
        let pending = activity.track_input(&message.id);
        self.set_awaiting_reply(bot_id, activity.topic_id.as_deref(), true, None)
            .await?;
        activity.notify(ConversationUpdate::Message {
            message: message.clone(),
        });
        drop(recording);
        let _delivery = match topic_gate {
            Some(guard) => guard,
            None => activity.delivery.lock().await,
        };
        let result = self
            .deliver(
                bot_id,
                &message.content,
                activity,
                None,
                DeliveryMode::StartIfNeeded(SendMode::Immediate),
                Some(&message.id),
            )
            .await;
        let _recording = activity.recording.lock().await;
        drop(pending);
        match result {
            Ok(delivery) => {
                activity.notify(ConversationUpdate::Changed);
                Ok(SentBotMessage { message, delivery })
            }
            Err(error) => {
                tracing::warn!(%bot_id, message_id = %message.id, %error, "Bot input delivery failed");
                let failed = self
                    .messages
                    .fail(&message, activity.topic_id.as_deref(), &error)
                    .await?;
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

    pub async fn notify_mcp_connected(
        &self,
        target: DeliveryTarget,
        preset_id: &str,
    ) -> Result<()> {
        self.deliver_system_notification(target, &format!("mcp:{preset_id} connected."))
            .await
    }

    pub async fn deliver_system_notification(
        &self,
        target: DeliveryTarget,
        message: &str,
    ) -> Result<()> {
        let input = source_message("system_notification", &[], message);
        if let Some((bot, topic)) = target.as_bot_topic() {
            self.deliver_topic_input(bot, topic, &input).await?;
        } else if let Some(bot) = target.as_bot() {
            self.deliver_input(bot, &input).await?;
        } else {
            return Err(Error::Domain("Invalid system notification target".into()));
        }
        Ok(())
    }

    /// Routes input by stable Bot identity, resolving the current Session at delivery time.
    pub async fn deliver_input(&self, bot_id: &str, input: &str) -> Result<BotInputDelivery> {
        self.deliver_input_with_mode(bot_id, None, input, SendMode::Immediate)
            .await
    }

    pub async fn deliver_topic_input(
        &self,
        bot: &str,
        topic: &str,
        input: &str,
    ) -> Result<BotInputDelivery> {
        self.deliver_input_with_mode(bot, Some(topic), input, SendMode::Immediate)
            .await
    }

    pub(super) async fn deliver_input_with_mode(
        &self,
        bot_id: &str,
        topic: Option<&str>,
        input: &str,
        mode: SendMode,
    ) -> Result<BotInputDelivery> {
        self.deliver_notification(bot_id, topic, input, DeliveryMode::StartIfNeeded(mode))
            .await
            .map(|delivery| delivery.expect("StartIfNeeded resolves a Bot Session"))
    }

    pub(crate) async fn deliver_helper_input(
        &self,
        bot: &str,
        initiator: Option<&str>,
        input: &str,
    ) -> Result<BotInputDelivery> {
        match initiator {
            Some(topic) => self.deliver_topic_input(bot, topic, input).await,
            None => self.deliver_input(bot, input).await,
        }
    }

    pub(crate) async fn deliver_to_topic_session(
        &self,
        bot: &str,
        topic: &str,
        session: &str,
        input: &str,
    ) -> Result<BotInputDelivery> {
        let main = self.activity(bot);
        let _lifecycle = main.topic_lifecycle.read().await;
        let activity = self.target_activity(bot, Some(topic));
        let _delivery = activity.delivery.lock().await;
        if self.topic_owner(session).await?.is_none() {
            return Err(Error::NotFound(format!(
                "Topic Session {session} is no longer active"
            )));
        }
        let delivery = self
            .submit_to_session(
                bot,
                session,
                &activity,
                input.into(),
                None,
                SendMode::Immediate,
            )
            .await?;
        activity.notify(ConversationUpdate::Changed);
        Ok(delivery)
    }

    pub(crate) async fn deliver_system_notice(&self, bot_id: &str, input: &str) -> Result<()> {
        self.deliver_notification(bot_id, None, input, DeliveryMode::LiveOnly)
            .await
            .map(|_| ())
    }

    async fn deliver_notification(
        &self,
        bot_id: &str,
        topic: Option<&str>,
        input: &str,
        mode: DeliveryMode,
    ) -> Result<Option<BotInputDelivery>> {
        let main = self.activity(bot_id);
        let _lifecycle = if topic.is_some() {
            Some(main.topic_lifecycle.read().await)
        } else {
            None
        };
        let activity = self.target_activity(bot_id, topic);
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
        self.deliver_notification_locked(bot_id, &activity, input, mode, Some(revision))
            .await
    }

    pub(super) async fn deliver_notification_locked(
        &self,
        bot_id: &str,
        activity: &Activity,
        input: &str,
        mode: DeliveryMode,
        revision: Option<u64>,
    ) -> Result<Option<BotInputDelivery>> {
        let id = uuid::Uuid::now_v7().to_string();
        let pending = activity.track_input(&id);
        self.set_awaiting_reply(bot_id, activity.topic_id.as_deref(), true, None)
            .await?;
        activity.notify(ConversationUpdate::Changed);
        let result = self
            .deliver(bot_id, input, activity, revision, mode, None)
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
        self.set_awaiting_reply(bot_id, activity.topic_id.as_deref(), true, None)
            .await?;
        let send_mode = match mode {
            DeliveryMode::StartIfNeeded(mode) => mode,
            DeliveryMode::LiveOnly => SendMode::Immediate,
        };
        let payload = |retry: bool| {
            let payload = InputPayload::from(input);
            if retry {
                payload.with_metadata(serde_json::json!({"retry_on_unavailable": true}))
            } else {
                payload
            }
        };
        if let Some(topic) = &activity.topic_id {
            let bot = self.records.get(bot_id).await?;
            let result = async {
                let (id, reused) = self.topic_session(&bot, topic, user_message).await?;
                let retry = user_message.is_none() && reused && self.supports_bot_client(&bot.client_type, &bot.client_key);
                let submit = async |id: &str, retry: bool| {
                    self.control.session_commands().await_ready(id).await?;
                    self.submit_to_session(bot_id, id, activity, payload(retry), user_message, send_mode).await
                };
                let result = submit(&id, retry).await;
                if retry && matches!(result, Err(Error::Unavailable(_))) {
                    if let Err(error) = self.control.session_commands().terminate_session(&id).await {
                        tracing::warn!(%bot_id,%topic,%id,%error,"Cannot terminate the replaced Topic Session");
                    }
                    self.clear_topic_session(bot_id, topic).await?;
                    let (id, _) = self.topic_session(&bot, topic, user_message).await?;
                    return submit(&id, false).await;
                }
                result
            }.await;
            if result.is_err() && !matches!(result, Err(Error::ControlUnknown(_))) {
                self.set_awaiting_reply(bot_id, Some(topic), false, None)
                    .await?;
            }
            return result.map(Some);
        }
        self.rotate(bot_id, activity, time::OffsetDateTime::now_utc())
            .await?;
        let bot = self.records.get(bot_id).await?;
        let previous = bot.current_session_id.clone();
        let supported = self.supports_bot_client(&bot.client_type, &bot.client_key);
        let Some(session_id) = self.delivery_session(bot, activity, mode).await? else {
            return Ok(None);
        };
        let retry =
            mode != DeliveryMode::LiveOnly && previous.as_deref() == Some(&session_id) && supported;
        let result = self
            .submit_to_session(
                bot_id,
                &session_id,
                activity,
                payload(retry),
                user_message,
                send_mode,
            )
            .await;
        let Err(Error::Unavailable(reason)) = &result else {
            return result.map(Some);
        };
        if !retry {
            return result.map(Some);
        }
        tracing::warn!(%bot_id, %session_id, %reason, "Replacing a Bot Session that cannot accept input");
        self.control
            .session_commands()
            .terminate_session(&session_id)
            .await?;
        let bot = self.records.set_current_session(bot_id, None).await?;
        activity.notify(ConversationUpdate::Reset);
        let Some(session_id) = self.delivery_session(bot, activity, mode).await? else {
            return Ok(None);
        };
        self.submit_to_session(
            bot_id,
            &session_id,
            activity,
            payload(false),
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
        let session = bot.current_session_id.clone();
        let result = self.current_session(bot, activity).await.map(Some);
        if let Err(error) = &result {
            self.generation_error(&bot_id, activity, session, error)
                .await?;
        }
        result
    }

    async fn quote_in_context(
        &self,
        bot_id: &str,
        session_id: &str,
        activity: &Activity,
        target_id: &str,
    ) -> Result<bool> {
        if activity
            .handoff_messages
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|(id, messages)| id == session_id && messages.contains(target_id))
        {
            return Ok(true);
        }
        let created_at: Option<String> = sqlx::query_scalar(
            "SELECT created_at FROM bot_messages m WHERE bot_id=? AND id=? AND status='normal'
             AND (SELECT topic_id FROM bot_topic_messages WHERE message_id=m.id AND membership='reply' LIMIT 1) IS ?",
        )
        .bind(bot_id)
        .bind(target_id).bind(activity.topic_id.as_deref())
        .fetch_optional(&self.control.db())
        .await?;
        let Some(created_at) = created_at else {
            return Ok(false);
        };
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
        mut payload: InputPayload,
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
        let remind_topic = if let Some(topic) = &activity.topic_id {
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM bot_topic_messages tm
                 JOIN bot_messages m ON m.id=tm.message_id JOIN bot_topics t ON t.id=tm.topic_id
                 WHERE t.id=? AND tm.membership='reply' AND m.kind='bot_reply'
                   AND tm.message_timeline_ms > coalesce(round(unixepoch(t.summary_updated_at,'subsec') * 1000), -1)
                 LIMIT 1 OFFSET 2)",
            )
            .bind(topic)
            .fetch_one(&self.control.db())
            .await?
        } else {
            false
        };
        if let Some(id) = user_message {
            let content = if let Some(quote) = crate::quote::Quote::for_prompt(&payload.text) {
                quote.format_for_prompt(
                    self.quote_in_context(bot_id, session_id, activity, &quote.target.0)
                        .await?,
                )
            } else {
                payload.text.as_str().into()
            };
            payload.text = user_prompt(id, &content);
        }
        if remind_topic {
            let body_start = payload.text.find("\n\n").map_or(0, |end| end + 2);
            payload.text.insert_str(
                body_start,
                "Reminder: If progress has changed, refresh the topic summary.\n\n",
            );
        }
        self.set_awaiting_reply(bot_id, activity.topic_id.as_deref(), true, Some(position))
            .await?;
        let result = send_input(&self.control, session_id, payload, send_mode).await;
        if result.is_err() && !matches!(&result, Err(DeliveryError::Uncertain(_))) {
            self.set_awaiting_reply(bot_id, activity.topic_id.as_deref(), false, None)
                .await?;
        }
        result.map(BotInputDelivery::from).map_err(Error::from)
    }
}

fn user_prompt(id: &str, content: &str) -> String {
    let (uploads, message) = if content.starts_with("<user_uploads ")
        && let Some((_, rest)) = content.split_once("</user_uploads>\n")
    {
        (&content[..content.len() - rest.len()], rest)
    } else {
        ("", content)
    };
    if let Some((header, body)) = crate::messages::cowork_parts(message) {
        let header = header.replacen(
            "type=\"cowork\"",
            &format!("type=\"cowork\" message_id=\"{id}\""),
            1,
        );
        return format!("{header}\n{uploads}{body}");
    }
    source_message("user", &[("message_id", id)], content)
}
