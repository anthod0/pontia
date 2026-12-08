use pontia_agent_control::AgentControl;
use pontia_bot::conversation::ConversationService;
use pontia_core::Error;
use pontia_core::delivery::{DeliveryOutcome, DeliveryTarget, TargetDispatcher};

#[derive(Clone)]
pub(crate) struct AppTargetDispatcher {
    pub control: AgentControl,
    pub bots: ConversationService,
}

impl TargetDispatcher for AppTargetDispatcher {
    async fn dispatch(&self, target: &DeliveryTarget, input: &str) -> DeliveryOutcome {
        let result = match target {
            DeliveryTarget::Session { session_id } => {
                self.control
                    .inbox_commands()
                    .enqueue_if_live(session_id, input)
                    .await
            }
            DeliveryTarget::Application {
                application_id,
                target_id,
            } if application_id == "bot" => self
                .bots
                .deliver_input(target_id, input)
                .await
                .map(|_| true),
            _ => {
                let Some((bot, topic)) = target.as_bot_topic() else {
                    return DeliveryOutcome::PermanentFailure;
                };
                self.bots
                    .deliver_topic_input(bot, topic, input)
                    .await
                    .map(|_| true)
            }
        };
        match result {
            Ok(true) => DeliveryOutcome::Delivered,
            Ok(false) => DeliveryOutcome::PermanentFailure,
            Err(error) => {
                tracing::warn!(?target, %error, "Target dispatch failed");
                match error {
                    Error::ControlUnknown(_) => DeliveryOutcome::Uncertain,
                    Error::Conflict {
                        code: "topic_archived",
                        ..
                    }
                    | Error::NotFound(_)
                    | Error::Domain(_)
                    | Error::Unsupported(_)
                    | Error::InvalidConfig { .. } => DeliveryOutcome::PermanentFailure,
                    _ => DeliveryOutcome::RetryableFailure,
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "app_target_dispatcher_tests.rs"]
mod tests;
