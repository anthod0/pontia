use pontia_core::{
    Result,
    domain::{DomainEvent, EventType},
};
use serde::Serialize;

use super::{Activity, ConversationService, ConversationUpdate, NOTICE_EVENTS};
use crate::{identity::BotRole, records::Bot};

struct WorkingActivity {
    title: Option<String>,
    activity_at: String,
    id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WorkStatus {
    Processing,
    Working {
        title: String,
    },
    /// The Bot's own Session is still running after it has answered.
    Busy,
    Idle,
}

impl ConversationService {
    pub(super) async fn set_awaiting_reply(
        &self,
        bot: &str,
        topic: Option<&str>,
        waiting: bool,
        position: Option<i64>,
    ) -> Result<()> {
        let (statement, id) = match topic {
            Some(id) => (
                "UPDATE bot_topics SET awaiting_reply=?, awaiting_reply_after=coalesce(?,awaiting_reply_after) WHERE id=?",
                id,
            ),
            None => (
                "UPDATE bots SET awaiting_reply=?, awaiting_reply_after=coalesce(?,awaiting_reply_after) WHERE bot_id=?",
                bot,
            ),
        };
        sqlx::query(statement)
            .bind(waiting)
            .bind(position)
            .bind(id)
            .execute(&self.control.db())
            .await?;
        Ok(())
    }

    pub async fn status(&self, bot: &Bot) -> Result<WorkStatus> {
        self.work_status(bot, &self.activity(&bot.bot_id)).await
    }

    pub(super) async fn work_status(&self, bot: &Bot, activity: &Activity) -> Result<WorkStatus> {
        if self.processing(bot, activity).await? {
            return Ok(WorkStatus::Processing);
        }
        if let Some(title) = self.working_title(bot).await? {
            return Ok(WorkStatus::Working { title });
        }
        let Some(current) = &bot.current_session_id else {
            return Ok(WorkStatus::Idle);
        };
        let busy = !self
            .control
            .queries()
            .busy_session_summaries(std::slice::from_ref(current))
            .await?
            .is_empty();
        Ok(if busy {
            WorkStatus::Busy
        } else {
            WorkStatus::Idle
        })
    }

    pub(super) async fn working_title(&self, bot: &Bot) -> Result<Option<String>> {
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT session_id FROM bot_helpers WHERE bot_id = ? AND initiator_topic_id IS NULL AND session_id IS NOT NULL AND reference GLOB ?",
        )
        .bind(&bot.bot_id)
        .bind(format!("{}*", BotRole::Helper.reference_prefix()))
        .fetch_all(&self.control.db())
        .await?;
        let helper = self
            .control
            .queries()
            .busy_session_summaries(&ids)
            .await?
            .into_iter()
            .map(|session| WorkingActivity {
                title: session.title,
                activity_at: session.created_at,
                id: session.session_id,
            })
            .max_by(|a, b| (&a.activity_at, &a.id).cmp(&(&b.activity_at, &b.id)));
        let workflow = match &self.workflows {
            Some(workflows) => {
                let target = pontia_core::delivery::DeliveryTarget::bot(&bot.bot_id);
                workflows
                    .active_workflows(&target)
                    .await
                    .map_err(|error| pontia_core::Error::Domain(error.to_string()))?
                    .into_iter()
                    .map(|workflow| WorkingActivity {
                        title: Some(workflow.node_title.unwrap_or(workflow.workflow_title)),
                        activity_at: workflow.activity_at,
                        id: workflow.node_id.unwrap_or(workflow.workflow_id),
                    })
                    .max_by(|a, b| (&a.activity_at, &a.id).cmp(&(&b.activity_at, &b.id)))
            }
            None => None,
        };
        Ok([helper, workflow]
            .into_iter()
            .flatten()
            .max_by(|a, b| (&a.activity_at, &a.id).cmp(&(&b.activity_at, &b.id)))
            .and_then(|activity| activity.title))
    }

    async fn processing(&self, bot: &Bot, activity: &Activity) -> Result<bool> {
        if !bot.awaiting_reply {
            return Ok(false);
        }
        if !activity.pending_inputs.lock().unwrap().is_empty() {
            return Ok(true);
        }
        let (Some(session), Some(position)) = (&bot.current_session_id, bot.awaiting_reply_after)
        else {
            return Ok(false);
        };
        let Some(snapshot) = self.control.queries().session_snapshot(session).await? else {
            return Ok(false);
        };
        if matches!(snapshot.state.as_str(), "exited" | "error") {
            return Ok(false);
        }
        if snapshot.has_unsettled_input
            || snapshot
                .turns
                .iter()
                .any(|turn| matches!(turn.state.as_str(), "queued" | "running"))
        {
            return Ok(true);
        }
        // Native clients can acknowledge input before publishing the next Turn.
        // Only an ending fact after delivery settles an unanswered input.
        let endings = [
            EventType::TurnCompleted,
            EventType::TurnFailed,
            EventType::TurnInterrupted,
            EventType::TurnDispatchFailed,
            EventType::SessionExited,
            EventType::SessionError,
        ]
        .map(|kind| kind.to_string());
        Ok(!self
            .control
            .events()
            .has_session_event_after(session, position, &endings)
            .await?)
    }

    pub async fn event_update(
        &self,
        bot_id: &str,
        event: &DomainEvent,
    ) -> Result<Option<ConversationUpdate>> {
        if !matches!(
            event.event_type,
            EventType::TurnCreated
                | EventType::TurnQueued
                | EventType::TurnStarted
                | EventType::TurnCompleted
                | EventType::TurnFailed
                | EventType::TurnDispatchFailed
                | EventType::TurnInterrupted
                | EventType::SessionTitleUpdated
                | EventType::InteractionBlocked
                | EventType::InteractionUnblocked
                | EventType::SessionReady
                | EventType::SessionError
                | EventType::SessionExited
        ) {
            return Ok(None);
        }
        let bot = self.records.get(bot_id).await?;
        if bot.current_session_id.as_deref() == Some(&event.session_id) {
            return Ok(Some(if NOTICE_EVENTS.contains(&event.event_type) {
                ConversationUpdate::Reset
            } else {
                ConversationUpdate::Changed
            }));
        }
        if let Some(update) = self.topic_session_update(bot_id, &event.session_id).await? {
            return Ok(Some(update));
        }
        let initiator: Option<Option<String>> = sqlx::query_scalar(
            "SELECT initiator_topic_id FROM bot_helpers WHERE session_id=? AND bot_id=?",
        )
        .bind(&event.session_id)
        .bind(bot_id)
        .fetch_optional(&self.control.db())
        .await?;
        match initiator {
            Some(Some(topic_id)) => Ok(Some(ConversationUpdate::TopicActivityChanged { topic_id })),
            Some(None) => Ok(Some(ConversationUpdate::Changed)),
            None => Ok(None),
        }
    }

    pub async fn topic_session_update(
        &self,
        bot_id: &str,
        session_id: &str,
    ) -> Result<Option<ConversationUpdate>> {
        Ok(sqlx::query_scalar(
            "SELECT t.id FROM sessions s JOIN bot_topics t ON t.session_ref=s.application_ref
            WHERE s.session_id=? AND s.application_id='bot' AND t.bot_id=? AND t.status='open'",
        )
        .bind(session_id)
        .bind(bot_id)
        .fetch_optional(&self.control.db())
        .await?
        .map(|topic_id| ConversationUpdate::TopicActivityChanged { topic_id }))
    }
}
