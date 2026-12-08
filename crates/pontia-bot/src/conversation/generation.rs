use super::{Activity, ConversationService, ConversationUpdate, Notice};
use crate::identity::BotRole;
use pontia_core::{
    Error, Result,
    domain::{DomainEvent, EventType},
};
use std::{future::pending, pin::Pin};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::{
    sync::watch,
    time::{Instant, sleep, sleep_until},
};

const IDLE_ROTATION_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_secs(15);
const RECOVERY_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);
const RECOVERY_ATTEMPTS: u32 = 3;
const REPLY_CHECK_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);
const RETIRE_RETRY_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);
const RETIRE_ATTEMPTS: u32 = 3;
const IDLE_TOKEN_LIMIT: u64 = 95_000;
const IDLE_DURATION: time::Duration = time::Duration::minutes(5);

enum GenerationWake {
    IdleRotation(OffsetDateTime),
    Session {
        session_id: String,
        settle_reply_checks: bool,
        reconcile: bool,
    },
    Lagged,
    RetryRecovery,
    RetryReplyChecks,
}

#[derive(Clone, Copy)]
struct IdleRotationWake {
    at: OffsetDateTime,
    instant: Instant,
}

#[derive(Clone, Copy)]
enum IdleTimeoutCheck {
    Skip,
    Apply,
}

fn nearest_idle_rotation<'a>(
    timers: impl Iterator<Item = &'a str>,
) -> Result<Option<OffsetDateTime>> {
    timers
        .map(|since| {
            OffsetDateTime::parse(since, &Rfc3339)
                .map(|since| since + IDLE_DURATION)
                .map_err(|error| {
                    Error::Domain(format!("Invalid Bot idle_since timestamp: {error}"))
                })
        })
        .collect::<Result<Vec<_>>>()
        .map(|deadlines| deadlines.into_iter().min())
}

fn idle_rotation_wake<'a>(
    timers: impl Iterator<Item = &'a str>,
    now: OffsetDateTime,
    instant: Instant,
) -> Result<Option<IdleRotationWake>> {
    let Some(at) = nearest_idle_rotation(timers)? else {
        return Ok(None);
    };
    let wait = if at > now {
        (at - now).unsigned_abs()
    } else {
        std::time::Duration::ZERO
    };
    Ok(Some(IdleRotationWake {
        at,
        instant: instant + wait,
    }))
}

fn should_reconcile(event: &DomainEvent) -> bool {
    matches!(
        event.event_type,
        EventType::SessionReady
            | EventType::SessionExited
            | EventType::SessionError
            | EventType::SessionCompactionCompleted
            | EventType::SessionContextUsageUpdated
            | EventType::InboxMessageDispatched
            | EventType::TurnStarted
            | EventType::TurnCompleted
            | EventType::TurnFailed
            | EventType::TurnInterrupted
    )
}

fn should_settle_reply_checks(event: &DomainEvent) -> bool {
    matches!(
        event.event_type,
        EventType::SessionExited
            | EventType::SessionError
            | EventType::InboxMessageDispatched
            | EventType::TurnStarted
            | EventType::TurnCompleted
            | EventType::TurnFailed
            | EventType::TurnDispatchFailed
            | EventType::TurnInterrupted
    )
}

fn needs_reply_check_retry(result: Result<bool>) -> bool {
    match result {
        Ok(settled) => !settled,
        Err(error) => {
            tracing::warn!(%error, "Could not settle Bot reply checks");
            true
        }
    }
}

fn schedule_reply_check_retry(retry: Pin<&mut tokio::time::Sleep>, retry_pending: &mut bool) {
    if !*retry_pending {
        retry.reset(tokio::time::Instant::now() + REPLY_CHECK_RETRY_INTERVAL);
        *retry_pending = true;
    }
}

pub(super) enum SwitchFailure {
    Failed(String),
    Unknown(String),
}

impl SwitchFailure {
    pub(super) fn error(&self) -> Error {
        match self {
            Self::Failed(reason) => Error::Domain(reason.clone()),
            Self::Unknown(reason) => Error::ControlUnknown(reason.clone()),
        }
    }
}

#[derive(Clone, Copy)]
pub struct GenerationLimits {
    token_limit: u64,
    window_percent: u8,
}

impl Default for GenerationLimits {
    fn default() -> Self {
        Self {
            token_limit: 258_000,
            window_percent: 80,
        }
    }
}

impl GenerationLimits {
    pub fn new(token_limit: u64, window_percent: u8) -> Result<Self> {
        if token_limit == 0 || !(1..=100).contains(&window_percent) {
            return Err(Error::Domain(
                "Bot token limit must be positive and window percent must be between 1 and 100"
                    .into(),
            ));
        }
        Ok(Self {
            token_limit,
            window_percent,
        })
    }

    fn exceeded(self, used: u64, window: Option<u64>) -> bool {
        let limit = window
            .filter(|window| *window > 0)
            .map(|window| (u128::from(window) * u128::from(self.window_percent) / 100) as u64)
            .unwrap_or(self.token_limit)
            .min(self.token_limit);
        used > limit
    }
}

impl ConversationService {
    pub fn with_generation_limits(mut self, limits: GenerationLimits) -> Self {
        self.generation_limits = limits;
        self
    }

    pub async fn reload(&self, bot_id: &str) -> Result<()> {
        let activity = self.activity(bot_id);
        let _delivery = activity.delivery.lock().await;
        if let Some(session) = self.records.get(bot_id).await?.current_session_id {
            let switch_failed =
                |error: &Error| self.record_switch_failure(bot_id, &activity, error);
            self.control
                .session_commands()
                .abort_session(&session)
                .await
                .inspect_err(switch_failed)?;
            self.switch_generation(bot_id, &activity, None)
                .await
                .inspect_err(switch_failed)?;
            self.retire_obsolete(bot_id, &activity).await?;
        }
        self.settle_reply_checks(bot_id, &activity).await?;
        let updated = sqlx::query("UPDATE bot_no_reply_notices SET reloaded = 1 WHERE reloaded = 0 AND id = (SELECT id FROM bot_no_reply_notices WHERE bot_id = ? AND topic_id IS NULL ORDER BY timeline_ms DESC, id DESC LIMIT 1)")
            .bind(bot_id).execute(&self.control.db()).await?;
        if updated.rows_affected() != 0 {
            activity.notify(ConversationUpdate::Changed);
        }
        Ok(())
    }

    pub async fn run_generations(self, mut shutdown: watch::Receiver<bool>) {
        let mut records = self.records.subscribe();
        let mut events = self.control.agent_events().subscribe();
        let reply_check_retry = tokio::time::sleep(REPLY_CHECK_RETRY_INTERVAL);
        tokio::pin!(reply_check_retry);
        let recovery_retry = tokio::time::sleep(RECOVERY_RETRY_INTERVAL);
        tokio::pin!(recovery_retry);
        let mut retry_pending = false;
        let mut recovery_attempts = 0;
        let mut idle_rotation_retry = None;
        if needs_reply_check_retry(self.settle_all_reply_checks().await) {
            schedule_reply_check_retry(reply_check_retry.as_mut(), &mut retry_pending);
        }
        if let Err(error) = self.recover_generations(OffsetDateTime::now_utc()).await {
            tracing::warn!(%error, "Bot generation recovery failed");
            recovery_attempts = 1;
            recovery_retry
                .as_mut()
                .reset(Instant::now() + RECOVERY_RETRY_INTERVAL);
        }
        loop {
            if *shutdown.borrow() {
                break;
            }
            let mut idle_rotation = match self.next_idle_rotation().await {
                Ok(deadline) => deadline,
                Err(error) => {
                    tracing::warn!(%error, "Bot idle rotation scheduling failed");
                    None
                }
            };
            if let (Some(deadline), Some(retry)) = (&mut idle_rotation, idle_rotation_retry)
                && deadline.instant < retry
            {
                deadline.instant = retry;
            }
            let wake = tokio::select! {
                _ = shutdown.changed() => break,
                _ = async {
                    match idle_rotation {
                        Some(deadline) => sleep_until(deadline.instant).await,
                        None => pending().await,
                    }
                } => GenerationWake::IdleRotation(
                    idle_rotation
                        .expect("idle deadline is present")
                        .at
                        .max(OffsetDateTime::now_utc())
                ),
                _ = &mut recovery_retry,
                    if recovery_attempts > 0 && recovery_attempts < RECOVERY_ATTEMPTS =>
                {
                    GenerationWake::RetryRecovery
                }
                _ = &mut reply_check_retry, if retry_pending => GenerationWake::RetryReplyChecks,
                change = records.recv() => {
                    match change {
                        Ok(crate::records::BotRecordChange::Updated(bot)) => {
                            if let Err(error) = self.reconcile_topics(Some(&bot), OffsetDateTime::now_utc()).await {
                                tracing::warn!(%error, "Topic configuration reconciliation failed");
                            }
                            continue;
                        }
                        Ok(_) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => GenerationWake::Lagged,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
                event = events.recv() => match event {
                    Ok(event)
                        if !should_reconcile(&event) && !should_settle_reply_checks(&event) =>
                    {
                        continue;
                    }
                    Ok(event) => {
                        let settle_reply_checks = should_settle_reply_checks(&event);
                        let reconcile = should_reconcile(&event);
                        GenerationWake::Session {
                            session_id: event.session_id,
                            settle_reply_checks,
                            reconcile,
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => GenerationWake::Lagged,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            };
            match wake {
                GenerationWake::Session {
                    session_id,
                    settle_reply_checks,
                    reconcile,
                } => {
                    idle_rotation_retry = None;
                    if settle_reply_checks
                        && needs_reply_check_retry(
                            self.settle_session_reply_checks(&session_id).await,
                        )
                    {
                        schedule_reply_check_retry(reply_check_retry.as_mut(), &mut retry_pending);
                    }
                    if reconcile
                        && let Err(error) = self
                            .reconcile_session_generation(&session_id, OffsetDateTime::now_utc())
                            .await
                    {
                        tracing::warn!(%error, "Bot generation reconciliation failed");
                    }
                }
                GenerationWake::IdleRotation(now) => {
                    if let Err(error) = self.reconcile_idle_rotations(now).await {
                        tracing::warn!(%error, "Bot idle rotation failed");
                        idle_rotation_retry = Some(Instant::now() + IDLE_ROTATION_RETRY_INTERVAL);
                    } else {
                        idle_rotation_retry = None;
                    }
                }
                GenerationWake::Lagged => {
                    idle_rotation_retry = None;
                    retry_pending = false;
                    if needs_reply_check_retry(self.settle_all_reply_checks().await) {
                        schedule_reply_check_retry(reply_check_retry.as_mut(), &mut retry_pending);
                    }
                    if let Err(error) = self.reconcile_generations(OffsetDateTime::now_utc()).await
                    {
                        tracing::warn!(%error, "Bot generation reconciliation failed");
                    }
                }
                GenerationWake::RetryRecovery => {
                    recovery_attempts += 1;
                    if let Err(error) = self.recover_generations(OffsetDateTime::now_utc()).await {
                        tracing::warn!(attempt = recovery_attempts, %error, "Bot generation recovery failed");
                        if recovery_attempts < RECOVERY_ATTEMPTS {
                            recovery_retry.as_mut().reset(
                                Instant::now()
                                    + RECOVERY_RETRY_INTERVAL * 2_u32.pow(recovery_attempts - 1),
                            );
                        }
                    } else {
                        recovery_attempts = 0;
                    }
                }
                GenerationWake::RetryReplyChecks => {
                    retry_pending = false;
                    if needs_reply_check_retry(self.settle_all_reply_checks().await) {
                        schedule_reply_check_retry(reply_check_retry.as_mut(), &mut retry_pending);
                    }
                }
            }
        }
    }

    async fn settle_all_reply_checks(&self) -> Result<bool> {
        let mut settled = true;
        let mut first_error = None;
        let targets: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT DISTINCT bot_id,topic_id FROM bot_reply_checks")
                .fetch_all(&self.control.db())
                .await?;
        for (bot, topic) in targets {
            let activity = self.target_activity(&bot, topic.as_deref());
            let Ok(_delivery) = activity.delivery.try_lock() else {
                settled = false;
                continue;
            };
            if let Err(error) = self.settle_reply_checks(&bot, &activity).await
                && first_error.is_none()
            {
                first_error = Some(error);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(settled),
        }
    }

    async fn settle_session_reply_checks(&self, session_id: &str) -> Result<bool> {
        let Some(owner) = self.control.queries().session_ownership(session_id).await? else {
            return Ok(true);
        };
        let Some(binding) = crate::session_reference::BotSessionRef::from_ownership(&owner) else {
            return Ok(true);
        };
        if !matches!(binding.role, BotRole::Bot | BotRole::Topic) {
            return Ok(true);
        }
        let bot_id = binding.bot_id;
        let activity = self.target_activity(bot_id, binding.topic_id);
        let Ok(_delivery) = activity.delivery.try_lock() else {
            return Ok(false);
        };
        self.settle_reply_checks(bot_id, &activity).await?;
        Ok(true)
    }

    pub async fn reconcile_generations(&self, now: OffsetDateTime) -> Result<()> {
        for bot in self.records.list().await? {
            self.reconcile_generation(&bot.bot_id, now, IdleTimeoutCheck::Apply)
                .await?;
        }
        self.reconcile_topics(None, now).await
    }

    async fn reconcile_topics(&self, only_bot: Option<&str>, now: OffsetDateTime) -> Result<()> {
        let topics: Vec<(String, String)> = sqlx::query_as(
            "SELECT bot_id,id FROM bot_topics WHERE status='open' AND session_ref IS NOT NULL
             AND (?1 IS NULL OR (bot_id=?1 AND config_changed))",
        )
        .bind(only_bot)
        .fetch_all(&self.control.db())
        .await?;
        let mut first_error = None;
        for (bot, topic) in topics {
            if let Err(error) = self.reconcile_topic(&bot, &topic, now).await {
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    async fn reconcile_topic(&self, bot: &str, topic: &str, now: OffsetDateTime) -> Result<()> {
        let main = self.activity(bot);
        let _lifecycle = main.topic_lifecycle.read().await;
        let activity = self.target_activity(bot, Some(topic));
        let _delivery = activity.delivery.lock().await;
        self.rotate_inner(bot, &activity, now, IdleTimeoutCheck::Apply)
            .await
    }

    async fn recover_generations(&self, now: OffsetDateTime) -> Result<()> {
        let mut first_error = None;
        for bot in self.records.list().await? {
            if let Err(error) = self
                .reconcile_generation(&bot.bot_id, now, IdleTimeoutCheck::Skip)
                .await
                && first_error.is_none()
            {
                first_error = Some(error);
            }
            let activity = self.activity(&bot.bot_id);
            let _delivery = activity.delivery.lock().await;
            if let Err(error) = self.retire_obsolete(&bot.bot_id, &activity).await
                && first_error.is_none()
            {
                first_error = Some(error);
            }
        }
        self.reconcile_topics(None, now).await?;
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    async fn next_idle_rotation(&self) -> Result<Option<IdleRotationWake>> {
        let timers = self.records.idle_timers().await?;
        idle_rotation_wake(
            timers.iter().map(|(_, _, since)| since.as_str()),
            OffsetDateTime::now_utc(),
            Instant::now(),
        )
    }

    async fn reconcile_idle_rotations(&self, now: OffsetDateTime) -> Result<()> {
        let mut first_error = None;
        for (bot_id, topic, _) in self.records.idle_timers().await? {
            let result = if let Some(topic) = topic {
                self.reconcile_topic(&bot_id, &topic, now).await
            } else {
                let activity = self.activity(&bot_id);
                let _delivery = activity.delivery.lock().await;
                self.rotate(&bot_id, &activity, now).await
            };
            if let Err(error) = result
                && first_error.is_none()
            {
                first_error = Some(error);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    async fn reconcile_session_generation(
        &self,
        session_id: &str,
        now: OffsetDateTime,
    ) -> Result<()> {
        let Some(owner) = self.control.queries().session_ownership(session_id).await? else {
            return Ok(());
        };
        let Some(binding) = crate::session_reference::BotSessionRef::from_ownership(&owner) else {
            return Ok(());
        };
        match binding.role {
            BotRole::Bot => {
                self.reconcile_generation(binding.bot_id, now, IdleTimeoutCheck::Skip)
                    .await
            }
            BotRole::Topic => {
                self.reconcile_topic(
                    binding.bot_id,
                    binding.topic_id.expect("topic reference"),
                    now,
                )
                .await
            }
            _ => Ok(()),
        }
    }

    async fn reconcile_generation(
        &self,
        bot_id: &str,
        now: OffsetDateTime,
        idle_timeout: IdleTimeoutCheck,
    ) -> Result<()> {
        let activity = self.activity(bot_id);
        // Input delivery owns the same gate; skip Bots already handling an operation.
        let Ok(_delivery) = activity.delivery.try_lock() else {
            return Ok(());
        };
        // rotate exposes failures through the conversation notice and log.
        let _ = self
            .rotate_inner(bot_id, &activity, now, idle_timeout)
            .await
            .inspect_err(|error| self.record_switch_failure(bot_id, &activity, error));
        Ok(())
    }

    pub(super) async fn rotate(
        &self,
        bot_id: &str,
        activity: &Activity,
        now: OffsetDateTime,
    ) -> Result<()> {
        self.rotate_inner(bot_id, activity, now, IdleTimeoutCheck::Apply)
            .await
            .inspect_err(|error| self.record_switch_failure(bot_id, activity, error))
    }

    fn record_switch_failure(&self, bot_id: &str, activity: &Activity, error: &Error) {
        let mut failure = activity.switch_failure.lock().unwrap();
        failure.0 += 1;
        failure.1 = Some(match error {
            Error::ControlUnknown(reason) => SwitchFailure::Unknown(reason.clone()),
            error => SwitchFailure::Failed(error.to_string()),
        });
        self.generation_error(bot_id, activity, error);
    }

    pub(super) fn generation_error(&self, bot_id: &str, activity: &Activity, error: &Error) {
        tracing::warn!(%bot_id, %error, "Bot generation operation failed");
        let mut notice = activity.generation_notice.lock().unwrap();
        if notice.is_none() {
            *notice = Some(Notice {
                reloaded: None,
                id: uuid::Uuid::now_v7().to_string(),
                kind: "bot.generation_failed".into(),
                created_at: pontia_core::time::utc_now()
                    .format(&Rfc3339)
                    .expect("UTC timestamp"),
            });
            activity.notify(ConversationUpdate::Changed);
        }
    }

    async fn rotate_inner(
        &self,
        bot_id: &str,
        activity: &Activity,
        now: OffsetDateTime,
        idle_timeout: IdleTimeoutCheck,
    ) -> Result<()> {
        let bot = self.records.get(bot_id).await?;
        let topic = activity.topic_id.as_deref();
        let current = match topic {
            Some(topic) => {
                sqlx::query_as(
                    "SELECT s.session_id,t.config_changed FROM bot_topics t JOIN sessions s
                 ON s.application_id='bot' AND s.application_ref=t.session_ref
                 WHERE t.bot_id=? AND t.id=? AND t.status='open'",
                )
                .bind(bot_id)
                .bind(topic)
                .fetch_optional(&self.control.db())
                .await?
            }
            None => bot.current_session_id.clone().map(|id| (id, false)),
        };
        let Some((ref session, config_changed)) = current else {
            return Ok(());
        };
        let snapshot = self
            .control
            .queries()
            .session_snapshot(session)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Session {session} not found")))?;
        if snapshot.state == "exited" {
            if let Some(topic) = topic {
                return self.clear_topic_session(bot_id, topic).await;
            }
            self.records.set_current_session(bot_id, None).await?;
            activity.notify(ConversationUpdate::Reset);
            self.retire_obsolete(bot_id, activity).await?;
            return Ok(());
        }
        if snapshot.state != "idle"
            || snapshot.has_unsettled_input
            || snapshot
                .turns
                .iter()
                .any(|turn| matches!(turn.state.as_str(), "queued" | "running"))
        {
            self.records.clear_idle_timer(bot_id, topic).await?;
            return Ok(());
        }

        let session_view = self
            .control
            .queries()
            .get_session(session)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Session {session} not found")))?;
        let used = session_view
            .context_usage
            .as_ref()
            .and_then(|usage| usage.used_tokens);
        let window = session_view
            .context_usage
            .as_ref()
            .and_then(|usage| usage.max_tokens);
        let compacted = self
            .control
            .queries()
            .list_session_events(session)
            .await?
            .iter()
            .any(|event| event.event_type == "session.compaction_completed");
        let immediate = config_changed
            || compacted
            || used.is_some_and(|used| self.generation_limits.exceeded(used, window));
        let lower = if immediate {
            false
        } else if used.is_some_and(|used| used > IDLE_TOKEN_LIMIT) {
            let timer = self.records.idle_timer(bot_id, topic).await?;
            let current_turn = snapshot.current_turn_id.as_deref();
            match timer {
                Some(timer) if timer.turn_id.as_deref() == current_turn => {
                    let since = OffsetDateTime::parse(&timer.since, &Rfc3339).map_err(|error| {
                        Error::Domain(format!("Invalid Bot idle_since timestamp: {error}"))
                    })?;
                    matches!(idle_timeout, IdleTimeoutCheck::Apply) && now - since >= IDLE_DURATION
                }
                _ => {
                    let timestamp = now.format(&Rfc3339).expect("UTC timestamp");
                    self.records
                        .set_idle_timer(bot_id, topic, &timestamp, current_turn)
                        .await?;
                    false
                }
            }
        } else {
            self.records.clear_idle_timer(bot_id, topic).await?;
            false
        };
        if !immediate && !lower {
            return Ok(());
        }
        if let Some(topic) = topic {
            if self
                .control
                .session_commands()
                .exit_if_idle(session)
                .await?
            {
                self.clear_topic_session(bot_id, topic).await?;
                if immediate && !config_changed {
                    self.topic_session(&bot, topic, None).await?;
                }
                activity.notify(ConversationUpdate::TopicChanged {
                    topic_id: topic.to_owned(),
                });
            }
            return Ok(());
        }
        let next = if immediate {
            Some(self.start_session(&bot, activity).await?)
        } else {
            None
        };
        let switched = match self
            .switch_if_idle(bot_id, activity, session, next.as_deref())
            .await
        {
            Err(error @ Error::ControlUnknown(_)) => return Err(error),
            result => result,
        };
        let retired = self.retire_obsolete(bot_id, activity).await;
        if !switched? {
            self.records.clear_idle_timer(bot_id, topic).await?;
        }
        retired?;
        Ok(())
    }

    async fn switch_if_idle(
        &self,
        bot_id: &str,
        activity: &Activity,
        session: &str,
        next: Option<&str>,
    ) -> Result<bool> {
        if !self
            .control
            .session_commands()
            .exit_if_idle(session)
            .await?
        {
            return Ok(false);
        }
        self.switch_generation(bot_id, activity, next).await?;
        Ok(true)
    }

    async fn switch_generation(
        &self,
        bot_id: &str,
        activity: &Activity,
        next: Option<&str>,
    ) -> Result<()> {
        self.records.set_current_session(bot_id, next).await?;
        activity.generation_notice.lock().unwrap().take();
        activity.notify(ConversationUpdate::Reset);
        Ok(())
    }

    async fn retire_obsolete(&self, bot_id: &str, activity: &Activity) -> Result<()> {
        let current = self.records.get(bot_id).await?.current_session_id;
        let prefix = BotRole::Bot.bot_reference_prefix(bot_id);
        for session in self
            .control
            .queries()
            .owned_session_candidates("bot", &prefix, current.as_deref())
            .await?
        {
            let mut result = Ok(());
            for attempt in 0..RETIRE_ATTEMPTS {
                result = if matches!(session.state.as_str(), "error" | "interrupted") {
                    self.control
                        .session_commands()
                        .terminate_session(&session.session_id)
                        .await
                        .map(|_| ())
                } else {
                    self.control
                        .session_commands()
                        .exit_if_idle(&session.session_id)
                        .await
                        .map(|_| ())
                };
                if result.is_ok()
                    || matches!(result, Err(Error::ControlUnknown(_)))
                    || attempt + 1 == RETIRE_ATTEMPTS
                {
                    break;
                }
                sleep(RETIRE_RETRY_INTERVAL * 2_u32.pow(attempt)).await;
            }
            if let Err(error) = result {
                self.generation_error(bot_id, activity, &error);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_idle_rotation_uses_the_earliest_bot_deadline() {
        let first = "2026-11-30T01:02:03Z";
        let second = "2026-11-30T01:04:03Z";

        assert_eq!(
            nearest_idle_rotation([second, first].into_iter()).unwrap(),
            Some(OffsetDateTime::parse(first, &Rfc3339).unwrap() + IDLE_DURATION)
        );
    }

    #[test]
    fn nearest_idle_rotation_has_no_deadline_without_idle_bots() {
        assert_eq!(nearest_idle_rotation(std::iter::empty()).unwrap(), None);
    }

    #[test]
    fn idle_rotation_wake_converts_the_deadline_to_a_precise_instant() {
        let now = OffsetDateTime::parse("2026-11-30T01:00:00Z", &Rfc3339).unwrap();
        let instant = Instant::now();
        let wake = idle_rotation_wake(
            ["2026-11-30T00:56:00Z", "2026-11-30T00:57:00Z"].into_iter(),
            now,
            instant,
        )
        .unwrap()
        .unwrap();

        assert_eq!(wake.at, now + time::Duration::minutes(1));
        assert_eq!(wake.instant, instant + std::time::Duration::from_secs(60));
    }

    #[test]
    fn idle_rotation_wake_recomputes_from_changed_timers() {
        let now = OffsetDateTime::parse("2026-11-30T01:00:00Z", &Rfc3339).unwrap();
        let instant = Instant::now();
        let initial = idle_rotation_wake(["2026-11-30T00:56:00Z"].into_iter(), now, instant)
            .unwrap()
            .unwrap();
        let changed = idle_rotation_wake(["2026-11-30T01:00:00Z"].into_iter(), now, instant)
            .unwrap()
            .unwrap();

        assert_eq!(
            initial.instant,
            instant + std::time::Duration::from_secs(60)
        );
        assert_eq!(
            changed.instant,
            instant + std::time::Duration::from_secs(300)
        );
    }
}
