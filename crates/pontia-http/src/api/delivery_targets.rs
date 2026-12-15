use super::response::ApiError;
use pontia_application::AppState;
use pontia_bot::conversation::{ConversationService, WorkStatus};
use pontia_core::Error;
use pontia_schedule::DeliveryTargetKind;
use serde::Serialize;

#[derive(Clone)]
pub(crate) struct TargetOwner(DeliveryTargetKind, String, Option<String>);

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
            return Ok(Some(Self(DeliveryTargetKind::Session, id, None)));
        }
        let (bot, topic) = bots
            .require_conversation_session(&id)
            .await
            .map_err(super::bots::bot_tool_error)?;
        Ok(Some(Self(DeliveryTargetKind::Bot, bot, topic)))
    }

    pub(super) fn owns(&self, kind: DeliveryTargetKind, id: &str, topic: Option<&str>) -> bool {
        kind == self.0 && id == self.1 && self.2.as_deref().is_none_or(|own| Some(own) == topic)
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
    kind: DeliveryTargetKind,
    id: &str,
    topic_id: Option<&str>,
) -> Result<TargetSummary, ApiError> {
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
    let (target_name, target_state) = match kind {
        DeliveryTargetKind::Bot => match bots.records().get(id).await {
            Ok(bot) => {
                let state = bots.status(&bot).await?;
                (Some(bot.name), TargetState::Bot(state))
            }
            Err(Error::NotFound(_)) => (None, TargetState::Deleted),
            Err(err) => return Err(err.into()),
        },
        DeliveryTargetKind::Session => match app.control().queries().get_session(id).await? {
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
        use DeliveryTargetKind::{Bot, Session};
        let main = TargetOwner(Bot, "b".into(), None);
        let topic = TargetOwner(Bot, "b".into(), Some("t".into()));
        let session = TargetOwner(Session, "b".into(), None);
        assert!(main.owns(Bot, "b", None));
        assert!(main.owns(Bot, "b", Some("t")));
        assert!(!main.owns(Bot, "other", None));
        assert!(!main.owns(Session, "b", None));
        assert!(topic.owns(Bot, "b", Some("t")));
        assert!(!topic.owns(Bot, "b", None));
        assert!(!topic.owns(Bot, "b", Some("other")));
        assert!(!topic.owns(Bot, "other", Some("t")));
        assert!(session.owns(Session, "b", None));
        assert!(!session.owns(Bot, "b", None));
        assert!(!session.owns(Session, "other", None));
    }
}
