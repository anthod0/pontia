use std::sync::Arc;

use pontia_agent_control::{
    SessionMessagesPage, SessionMessagesQuery, TurnTimelineService, TurnTimelineServiceError,
};
use serde::Deserialize;

use crate::identity::{BotIdentity, BotRole, IdentityError};

pub const DEFAULT_LIMIT: u32 = 5;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionMessagesRequest {
    pub session_id: String,
    #[serde(deserialize_with = "session_messages_input")]
    pub input: SessionMessagesQuery,
}

fn session_messages_input<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<SessionMessagesQuery, D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        #[serde(default = "default_limit")]
        limit: usize,
        #[serde(flatten)]
        query: SessionMessagesQuery,
    }

    fn default_limit() -> usize {
        DEFAULT_LIMIT as usize
    }

    let Input { limit, query } = Input::deserialize(deserializer)?;
    Ok(SessionMessagesQuery { limit, ..query })
}

#[derive(Debug)]
pub enum Error {
    Forbidden,
    Timeline(TurnTimelineServiceError),
}

impl From<IdentityError> for Error {
    fn from(_: IdentityError) -> Self {
        Self::Forbidden
    }
}

#[derive(Clone)]
pub struct SessionMessages {
    timeline: TurnTimelineService,
    identity: Arc<dyn BotIdentity>,
}

impl SessionMessages {
    pub fn new(timeline: TurnTimelineService, identity: Arc<dyn BotIdentity>) -> Self {
        Self { timeline, identity }
    }

    pub async fn execute(
        &self,
        request: SessionMessagesRequest,
    ) -> Result<SessionMessagesPage, Error> {
        let access = self.identity.resolve(&request.session_id).await?;
        if !matches!(
            access.role,
            BotRole::Bot | BotRole::Topic | BotRole::Retrieval | BotRole::Dreaming
        ) {
            return Err(Error::Forbidden);
        }
        self.timeline
            .messages(request.input)
            .await
            .map_err(Error::Timeline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn session_messages_input_defaults_to_five_turns() {
        let parse = |input| {
            serde_json::from_value::<SessionMessagesRequest>(json!({
                "session_id": "caller",
                "input": input
            }))
        };
        assert_eq!(
            parse(json!({"session_id":"target"})).unwrap().input.limit,
            5
        );
        assert_eq!(
            parse(json!({"session_id":"target", "limit":8}))
                .unwrap()
                .input
                .limit,
            8
        );
        assert!(parse(json!({"session_id":"target", "unknown":true})).is_err());
    }
}
