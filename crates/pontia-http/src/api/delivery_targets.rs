use super::response::ApiError;
use pontia_application::AppState;
use pontia_bot::conversation::{ConversationService, WorkStatus};
use pontia_core::Error;
use pontia_core::delivery::DeliveryTarget;
use serde::{Deserialize, Serialize};

#[derive(Clone)]
pub(crate) struct TargetOwner(DeliveryTarget);

impl TargetOwner {
    pub(super) async fn resolve(
        app: &AppState,
        bots: &ConversationService,
        headers: &axum::http::HeaderMap,
    ) -> Result<Option<Self>, ApiError> {
        let super::authentication::Principal::Session(id) =
            super::authentication::principal(app, headers).await?
        else {
            return Ok(None);
        };
        if app
            .control()
            .queries()
            .session_ownership(&id)
            .await?
            .is_none()
        {
            return Ok(Some(Self(DeliveryTarget::Session { session_id: id })));
        }
        let (bot, topic) = bots
            .require_conversation_session(&id)
            .await
            .map_err(super::bots::bot_tool_error)?;
        Ok(Some(Self(bot_target(&bot, topic.as_deref()))))
    }

    pub(super) fn owns(&self, target: &DeliveryTarget) -> bool {
        self.0 == *target
            || target
                .as_bot_topic()
                .is_some_and(|(bot, _)| self.0.as_bot() == Some(bot))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NotifyTarget {
    bot_id: String,
    topic_id: Option<String>,
}
impl NotifyTarget {
    pub(super) fn target(self) -> DeliveryTarget {
        bot_target(&self.bot_id, self.topic_id.as_deref())
    }
}

pub(super) fn bot_target(bot: &str, topic: Option<&str>) -> DeliveryTarget {
    match topic {
        Some(topic) => DeliveryTarget::bot_topic(bot, topic),
        None => DeliveryTarget::bot(bot),
    }
}

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum TargetState {
    Bot(WorkStatus),
    Session(String),
    Deleted,
}

pub(super) struct TargetSummary {
    pub target_name: Option<String>,
    pub target_state: TargetState,
    pub topic_title: Option<String>,
    pub topic_status: Option<String>,
}

pub(super) async fn target_summary(
    app: &AppState,
    bots: &ConversationService,
    target: &DeliveryTarget,
) -> Result<TargetSummary, ApiError> {
    let (id, topic_id) = match target {
        DeliveryTarget::Session { session_id } => (session_id.as_str(), None),
        _ => {
            if let Some((bot, topic)) = target.as_bot_topic() {
                (bot, Some(topic))
            } else {
                (
                    target
                        .as_bot()
                        .ok_or_else(|| ApiError::invalid_request("unknown delivery target"))?,
                    None,
                )
            }
        }
    };
    let topic: Option<(String, String)> = if let Some(topic) = topic_id {
        sqlx::query_as("SELECT title,status FROM bot_topics WHERE id=? AND bot_id=?")
            .bind(topic)
            .bind(id)
            .fetch_optional(&app.control().db())
            .await
            .map_err(Error::from)?
    } else {
        None
    };
    let (topic_title, topic_status) = topic.unzip();
    let (target_name, target_state) = match target {
        DeliveryTarget::Application { .. } => match bots.records().get(id).await {
            Ok(bot) => {
                let state = bots.status(&bot).await?;
                (Some(bot.name), TargetState::Bot(state))
            }
            Err(Error::NotFound(_)) => (None, TargetState::Deleted),
            Err(err) => return Err(err.into()),
        },
        DeliveryTarget::Session { .. } => match app.control().queries().get_session(id).await? {
            Some(session) => (session.title, TargetState::Session(session.state)),
            None => (None, TargetState::Deleted),
        },
    };
    Ok(TargetSummary {
        target_name,
        target_state,
        topic_title,
        topic_status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ownership_is_scoped_by_kind_id_and_topic() {
        let session_target = |id: &str| DeliveryTarget::Session {
            session_id: id.into(),
        };
        let main = TargetOwner(DeliveryTarget::bot("b"));
        let topic = TargetOwner(DeliveryTarget::bot_topic("b", "t"));
        let session = TargetOwner(session_target("b"));
        assert!(main.owns(&DeliveryTarget::bot("b")));
        assert!(main.owns(&DeliveryTarget::bot_topic("b", "t")));
        assert!(!main.owns(&DeliveryTarget::bot("other")));
        assert!(!main.owns(&session_target("b")));
        assert!(topic.owns(&DeliveryTarget::bot_topic("b", "t")));
        assert!(!topic.owns(&DeliveryTarget::bot("b")));
        assert!(!topic.owns(&DeliveryTarget::bot_topic("b", "other")));
        assert!(!topic.owns(&DeliveryTarget::bot_topic("other", "t")));
        assert!(session.owns(&session_target("b")));
        assert!(!session.owns(&DeliveryTarget::bot("b")));
        assert!(!session.owns(&session_target("other")));
    }
}
