use std::future::Future;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DeliveryTarget {
    Session {
        session_id: String,
    },
    Application {
        application_id: String,
        target_id: String,
    },
}

impl DeliveryTarget {
    pub fn bot_topic(bot_id: &str, topic_id: &str) -> Self {
        Self::Application {
            application_id: "bot_topic".into(),
            target_id: format!("{bot_id}:{topic_id}"),
        }
    }

    pub fn as_bot_topic(&self) -> Option<(&str, &str)> {
        let Self::Application {
            application_id,
            target_id,
        } = self
        else {
            return None;
        };
        let (bot, topic) = target_id.split_once(':')?;
        (application_id == "bot_topic"
            && !bot.is_empty()
            && !topic.is_empty()
            && !topic.contains(':'))
        .then_some((bot, topic))
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum DeliveryOutcome {
    Delivered,
    RetryableFailure,
    PermanentFailure,
    Uncertain,
}

pub trait TargetDispatcher: Send + Sync + 'static {
    fn dispatch(
        &self,
        target: &DeliveryTarget,
        input: &str,
    ) -> impl Future<Output = DeliveryOutcome> + Send;
}
