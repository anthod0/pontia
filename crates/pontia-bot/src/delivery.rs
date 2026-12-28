use pontia_agent_control::SendOutcome;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BotInputDelivery {
    Accepted,
    Queued,
}

impl From<SendOutcome> for BotInputDelivery {
    fn from(outcome: SendOutcome) -> Self {
        match outcome {
            SendOutcome::Delivered
            | SendOutcome::Queued {
                interrupting: true, ..
            } => Self::Accepted,
            SendOutcome::Queued { .. } => Self::Queued,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_non_interrupting_queued_input_is_shown_as_queued() {
        for (interrupting, expected) in [
            (true, BotInputDelivery::Accepted),
            (false, BotInputDelivery::Queued),
        ] {
            let outcome = SendOutcome::Queued {
                message_id: "input".into(),
                interrupting,
            };
            assert_eq!(BotInputDelivery::from(outcome), expected);
        }
    }
}
