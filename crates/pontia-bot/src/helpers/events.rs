use super::{HelperService, associate, notifications::NotificationQueue, summary};
use pontia_agent_control::{
    DurableSubscription, EventScope, PositionedEvent, SessionOwnership, SubscriptionConfig,
};
use pontia_core::{
    Result,
    domain::{EventType, FailureInfo},
};
use serde_json::Value;

impl HelperService {
    pub async fn register_events(&self) -> Result<DurableSubscription> {
        let pool = self.control.db();
        let pending: Vec<String> =
            sqlx::query_scalar("SELECT reference FROM bot_helpers WHERE session_id IS NULL")
                .fetch_all(&pool)
                .await?;
        for reference in pending {
            if let Some(session) = self
                .control
                .queries()
                .find_session_by_ownership(&SessionOwnership {
                    application_id: "bot".into(),
                    reference: reference.clone(),
                })
                .await?
            {
                associate(&pool, &reference, &session).await?;
            }
        }

        let handler = HelperEventHandler {
            queue: self.notifications.clone(),
        };
        let mut config = SubscriptionConfig::new("bot.helper_notifications");
        config.scope = EventScope::Application("bot".into());
        config.event_types = [
            EventType::TurnCompleted,
            EventType::TurnFailed,
            EventType::TurnDispatchFailed,
            EventType::SessionError,
            EventType::SessionExited,
            EventType::SessionCompactionCompleted,
            EventType::SessionCompactionFailed,
        ]
        .map(|kind| kind.to_string())
        .into();
        self.control
            .events()
            .register_durable(config, move |event| {
                let handler = handler.clone();
                async move { handler.handle(event).await }
            })
            .await
    }
}

#[derive(Clone)]
struct HelperEventHandler {
    queue: NotificationQueue,
}

impl HelperEventHandler {
    async fn handle(&self, event: PositionedEvent) -> Result<()> {
        // A launch failure can arrive before create() associates the Helper Session.
        let helper: Option<(String, Option<i64>, Option<i64>)> = sqlx::query_as(
            "UPDATE bot_helpers SET session_id = ? WHERE reference = ?
             RETURNING bot_id, bot_close_requested_after_position, user_exit_requested_after_position",
        )
        .bind(&event.session_id)
        .bind(&event.application_ref)
        .fetch_optional(&self.queue.pool)
        .await?;
        let Some((bot_id, bot_close_position, user_exit_position)) = helper else {
            return Ok(());
        };
        let exited = event.event_type == "session.exited";
        let bot_closed = (exited || event.event_type == "turn.completed")
            && bot_close_position.is_some_and(|position| event.position > position);
        let user_exit = user_exit_position.filter(|&position| exited && event.position > position);
        if !bot_closed {
            let mut content = event_notice(&event)?;
            if user_exit.is_some() {
                content.push_str("\nUser requested exit: true");
            }
            self.queue
                .enqueue(
                    &format!("event:{}", event.event_id),
                    &bot_id,
                    &event.session_id,
                    &content,
                )
                .await?;
        }
        if let Some(position) = user_exit {
            super::clear_user_exit(&self.queue.pool, &event.session_id, position).await?;
        }
        Ok(())
    }
}

fn event_notice(event: &PositionedEvent) -> Result<String> {
    let payload: Value = serde_json::from_str(&event.payload)?;
    let kind = event.event_type.as_str();
    let title = match kind {
        "turn.completed" => "Helper turn completed (idle).",
        "session.exited" => "Helper session exited.",
        "session.compaction_completed" => "Helper compaction completed.",
        "session.compaction_failed" => "Helper compaction failed.",
        _ => "Helper failure observed.",
    };
    let mut content = format!("{title}\nEvent: {kind}\nOccurred at: {}", event.occurred_at);
    match kind {
        "turn.completed" => {}
        "session.compaction_completed" | "session.compaction_failed" => {
            let trigger = payload["trigger"]
                .as_str()
                .expect("validated compaction event has a trigger");
            content.push_str(&format!("\nTrigger: {trigger}"));
            if kind == "session.compaction_failed" {
                let aborted = payload["aborted"]
                    .as_bool()
                    .expect("validated failed compaction event has an aborted flag");
                let error = payload["error_message"]
                    .as_str()
                    .map(summary)
                    .unwrap_or_else(|| "not reported".into());
                content.push_str(&format!("\nAborted: {aborted}\nError: {error}"));
            } else if payload["tokens_before"].is_number() || payload["tokens_after"].is_number() {
                let tokens = |key: &str| {
                    payload[key]
                        .as_u64()
                        .map_or_else(|| "unknown".into(), |n| n.to_string())
                };
                content.push_str(&format!(
                    "\nTokens: {} -> {}",
                    tokens("tokens_before"),
                    tokens("tokens_after")
                ));
            }
        }
        _ => content.push_str(&lifecycle_details(&payload)?),
    }
    Ok(content)
}

fn lifecycle_details(payload: &Value) -> Result<String> {
    if payload["failure"].get("category").is_some() {
        let failure: FailureInfo = serde_json::from_value(payload["failure"].clone())?;
        let mut details = format!("\nSummary: {}", failure.summary);
        if let Some(code) = failure.code {
            details.push_str(&format!("\nCode: {code}"));
        }
        return Ok(details);
    }

    let mut details = String::new();
    for (key, label) in [
        ("reason", "Reason"),
        ("failure", "Failure"),
        ("error", "Error"),
    ] {
        let value = &payload[key];
        if let Some(message) = value.as_str().or_else(|| value["message"].as_str()) {
            details.push_str(&format!("\n{label}: {}", summary(message)));
        } else if !value.is_null() {
            details.push_str(&format!("\n{label}: {}", summary(&value.to_string())));
        }
    }
    Ok(details)
}

#[cfg(test)]
mod tests {
    use super::lifecycle_details;
    use serde_json::json;

    #[test]
    fn structured_failure_replaces_raw_details() {
        let payload = json!({
            "reason": "host_exited",
            "failure": {"category": "client_process", "summary": "Process exited"},
            "error": "raw error"
        });
        assert_eq!(
            lifecycle_details(&payload).unwrap(),
            "\nSummary: Process exited"
        );
    }

    #[test]
    fn raw_details_use_message_text_without_json_quotes() {
        let payload = json!({
            "reason": "startup_failed",
            "failure": {"message": "Launch failed"},
            "error": "Permission denied"
        });
        assert_eq!(
            lifecycle_details(&payload).unwrap(),
            "\nReason: startup_failed\nFailure: Launch failed\nError: Permission denied"
        );
    }
}
