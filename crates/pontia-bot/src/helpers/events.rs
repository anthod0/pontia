use super::{HelperService, associate, notifications::NotificationQueue, summary};
use pontia_agent_control::{
    DurableSubscription, EventScope, PositionedEvent, SessionOwnership, SubscriptionConfig,
};
use pontia_core::{Result, domain::EventType};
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
                content.push_str("\nUser requested session exit.");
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
    Ok(match event.event_type.as_str() {
        "turn.completed" => {
            "Helper completed its turn and became idle. Check its status or output.".into()
        }
        "session.compaction_completed" => compaction_completed(&payload),
        "session.compaction_failed" => compaction_failed(&payload),
        _ => {
            match pontia_core::domain::FailureInfo::from_event(event.event_type.parse()?, &payload)?
            {
                Some(failure) => format!(
                    "Observed {} at {} (event {}).\n{}{}",
                    event.event_type,
                    event.occurred_at,
                    event.event_id,
                    failure.summary,
                    failure
                        .code
                        .map(|code| format!("\nCode: {code}"))
                        .unwrap_or_default()
                ),
                None => lifecycle_notice(event, &payload),
            }
        }
    })
}

fn compaction_completed(payload: &Value) -> String {
    let operation = payload["operation_id"]
        .as_str()
        .expect("validated compaction event has an operation ID");
    let trigger = payload["trigger"]
        .as_str()
        .expect("validated compaction event has a trigger");
    let mut content = format!(
        "Helper compaction completed.\nOperation ID: {operation}\nTrigger: {trigger}\nResult: completed"
    );
    if let Some(id) = payload["native_compaction_id"].as_str() {
        content.push_str(&format!("\nNative compaction ID: {id}"));
    }
    if payload["tokens_before"].is_number() || payload["tokens_after"].is_number() {
        let before = payload["tokens_before"]
            .as_u64()
            .map_or_else(|| "unknown".into(), |tokens| tokens.to_string());
        let after = payload["tokens_after"]
            .as_u64()
            .map_or_else(|| "unknown".into(), |tokens| tokens.to_string());
        content.push_str(&format!("\nTokens: {before} -> {after}"));
    }
    content
}

fn compaction_failed(payload: &Value) -> String {
    let operation = payload["operation_id"]
        .as_str()
        .expect("validated compaction event has an operation ID");
    let trigger = payload["trigger"]
        .as_str()
        .expect("validated compaction event has a trigger");
    let aborted = payload["aborted"]
        .as_bool()
        .expect("validated failed compaction event has an aborted flag");
    let error = payload["error_message"]
        .as_str()
        .map(summary)
        .unwrap_or_else(|| "not reported".into());
    format!(
        "Helper compaction failed.\nOperation ID: {operation}\nTrigger: {trigger}\nResult: failed\nAborted: {aborted}\nError: {error}"
    )
}

fn lifecycle_notice(event: &PositionedEvent, payload: &Value) -> String {
    let detail = ["reason", "failure", "error"]
        .into_iter()
        .filter_map(|key| {
            payload
                .get(key)
                .filter(|value| !value.is_null())
                .map(|value| format!("\nKnown {key}: {value}"))
        })
        .collect::<String>();
    let qualification = if event.event_type == "session.exited" {
        "\nSession exit does not establish task failure or termination of native execution or a shared client process."
    } else {
        ""
    };
    format!(
        "Observed {} at {} (event {}).{detail}{qualification}",
        event.event_type, event.occurred_at, event.event_id
    )
}
