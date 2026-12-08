use pontia_agent_control::SessionOwnership;
use pontia_core::{Error, Result};

use super::{APPLICATION_ID, ConversationService};
use crate::{identity::BotRole, records::Bot, session_reference::BotSessionRef};

impl ConversationService {
    pub(crate) async fn live_topic_sessions(&self) -> Result<Vec<(String, String, String)>> {
        Ok(sqlx::query_as("SELECT t.bot_id,t.id,s.session_id FROM bot_topics t JOIN sessions s ON s.application_ref=t.session_ref
            WHERE t.status='open' AND s.application_id='bot' AND s.state NOT IN ('error','exited')")
            .fetch_all(&self.control.db()).await?)
    }

    pub(super) async fn topic_owner(&self, session: &str) -> Result<Option<(String, String)>> {
        let Some(owner) = self.control.queries().session_ownership(session).await? else {
            return Ok(None);
        };
        let Some(binding) = BotSessionRef::from_ownership(&owner) else {
            return Ok(None);
        };
        let Some(topic) = binding.topic_id else {
            return Ok(None);
        };
        let active: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM bot_topics t JOIN sessions s ON s.application_ref=t.session_ref
             WHERE t.bot_id=? AND t.id=? AND t.status='open' AND t.session_ref=? AND s.session_id=? AND s.state NOT IN ('error','exited'))")
            .bind(binding.bot_id).bind(topic).bind(&owner.reference).bind(session).fetch_one(&self.control.db()).await?;
        Ok(active.then(|| (binding.bot_id.to_owned(), topic.to_owned())))
    }

    pub(super) async fn topic_session_id(&self, reference: &str) -> Result<Option<String>> {
        self.control
            .queries()
            .find_session_by_ownership(&SessionOwnership {
                application_id: APPLICATION_ID.into(),
                reference: reference.into(),
            })
            .await
    }

    pub(super) async fn topic_session(
        &self,
        bot: &Bot,
        topic: &str,
        message: Option<&str>,
    ) -> Result<(String, bool)> {
        let (title, reference, status, config_changed): (String, Option<String>, String, bool) = sqlx::query_as(
            "SELECT title,session_ref,status,config_changed FROM bot_topics WHERE bot_id=? AND id=?",
        )
        .bind(&bot.bot_id)
        .bind(topic)
        .fetch_optional(&self.control.db())
        .await?
        .ok_or_else(|| Error::NotFound(format!("Topic {topic}")))?;
        if status != "open" {
            return Err(Error::Conflict {
                code: "topic_archived",
                message: format!("Topic {topic} is archived"),
            });
        }
        if let Some(reference) = reference
            && let Some(id) = self.topic_session_id(&reference).await?
            && let Some(snapshot) = self.control.queries().session_snapshot(&id).await?
            && !matches!(snapshot.state.as_str(), "error" | "exited")
            && !(config_changed
                && snapshot.state == "idle"
                && self.control.session_commands().exit_if_idle(&id).await?)
        {
            return Ok((id, true));
        }
        if !self.supports_bot_client(&bot.client_type, &bot.client_key) {
            return Err(Error::Unsupported("Client cannot run a Bot Session".into()));
        }
        self.records.initialize(&bot.bot_id).await?;
        let directory = self.records.directory(&bot.bot_id).await?;
        let default_workspace =
            crate::workspaces::initialize_default(&self.control.db(), self.default_workspace()?)
                .await?;
        let activity = self.target_activity(&bot.bot_id, Some(topic));
        let (instructions, included) = self
            .handoff
            .topic_instructions(
                bot,
                topic,
                &title,
                message,
                &crate::helpers::contexts(&self.control, &bot.bot_id, Some(topic)).await?,
                &self.helper_profiles().await?,
                &default_workspace.workspace_id,
            )
            .await
            .map_err(|error| Error::Domain(format!("Cannot prepare Topic handoff: {error}")))?;
        let reference = BotRole::new_topic_session_reference(&bot.bot_id, topic);
        sqlx::query(
            "UPDATE bot_topics SET session_ref=?, idle_since=NULL, idle_turn_id=NULL, awaiting_reply_after=NULL,
                config_changed=EXISTS(SELECT 1 FROM bots WHERE bot_id=bot_topics.bot_id
                    AND (client_type IS NOT ? OR client_key IS NOT ? OR model IS NOT ? OR reasoning_effort IS NOT ?))
             WHERE id=? AND status='open'",
        )
        .bind(&reference)
        .bind(&bot.client_type)
        .bind(&bot.client_key)
        .bind(&bot.model)
        .bind(&bot.reasoning_effort)
        .bind(topic)
        .execute(&self.control.db())
        .await?;
        let id = self
            .create_chat_session(bot, &directory, instructions, reference)
            .await?;
        *activity.handoff_messages.lock().unwrap() = Some((id.clone(), included));
        Ok((id, false))
    }

    pub async fn reload_topic(&self, bot: &str, topic: &str) -> Result<()> {
        let main = self.activity(bot);
        let _lifecycle = main.topic_lifecycle.read().await;
        let activity = self.target_activity(bot, Some(topic));
        let _delivery = activity.delivery.lock().await;
        let _recording = activity.recording.lock().await;
        let reference: Option<String> = sqlx::query_scalar(
            "SELECT session_ref FROM bot_topics WHERE bot_id=? AND id=? AND status='open'",
        )
        .bind(bot)
        .bind(topic)
        .fetch_optional(&self.control.db())
        .await?
        .ok_or_else(|| Error::StateConflict("Reload requires an open topic".into()))?;
        if let Some(reference) = reference
            && let Some(session) = self.topic_session_id(&reference).await?
        {
            self.control
                .session_commands()
                .abort_session(&session)
                .await?;
        }
        self.clear_topic_session(bot, topic).await?;
        self.settle_reply_checks(bot, &activity).await?;
        sqlx::query("UPDATE bot_no_reply_notices SET reloaded=1 WHERE id=(SELECT id FROM bot_no_reply_notices WHERE bot_id=? AND topic_id=? ORDER BY timeline_ms DESC,id DESC LIMIT 1)")
            .bind(bot).bind(topic).execute(&self.control.db()).await?;
        activity.notify(super::ConversationUpdate::TopicChanged {
            topic_id: topic.into(),
        });
        Ok(())
    }

    pub(super) async fn close_topic_session(&self, bot: &str, topic: &str) -> Result<()> {
        let reference: Option<String> =
            sqlx::query_scalar("SELECT session_ref FROM bot_topics WHERE bot_id=? AND id=?")
                .bind(bot)
                .bind(topic)
                .fetch_optional(&self.control.db())
                .await?
                .flatten();
        if let Some(reference) = reference
            && let Some(id) = self.topic_session_id(&reference).await?
            && let Some(snapshot) = self.control.queries().session_snapshot(&id).await?
            && snapshot.state != "exited"
        {
            self.control
                .session_commands()
                .terminate_session(&id)
                .await?;
        }
        self.clear_topic_session(bot, topic).await
    }

    pub(super) async fn clear_topic_session(&self, bot: &str, topic: &str) -> Result<()> {
        sqlx::query("UPDATE bot_topics SET session_ref=NULL, idle_since=NULL,idle_turn_id=NULL,config_changed=0, awaiting_reply=0, awaiting_reply_after=NULL WHERE bot_id=? AND id=?")
            .bind(bot).bind(topic).execute(&self.control.db()).await?;
        self.target_activity(bot, Some(topic))
            .handoff_messages
            .lock()
            .unwrap()
            .take();
        Ok(())
    }
}
