use crate::{repository::*, *};
use pontia_core::delivery::{DeliveryOutcome, TargetDispatcher};
use tokio::{
    sync::watch,
    time::{Duration, sleep},
};

impl TriggerService {
    pub async fn test_fire(
        &self,
        id: &str,
        dispatcher: &impl TargetDispatcher,
    ) -> Result<TriggerEvent> {
        self.test_fire_sample(id, dispatcher, None).await
    }
    pub async fn test_fire_sample(
        &self,
        id: &str,
        dispatcher: &impl TargetDispatcher,
        sample: Option<Value>,
    ) -> Result<TriggerEvent> {
        let row = self.get(id).await?;
        require_target(&mut *self.db.acquire().await?, &row.delivery_target()).await?;
        let source = self.sources.get(&row.source_kind)?;
        let preview = source
            .dry_run(source::DryRunContext {
                row: &row,
                now: Timestamp::now(),
                evaluation: sample,
            })
            .await?;
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let current = get(&mut tx, id).await?;
        if current.target_version != row.target_version
            || current.source_config != row.source_config
        {
            return Err(Error::StateConflict("trigger changed during test".into()));
        }
        require_target(&mut tx, &current.delivery_target()).await?;
        // Render the sampled result with the latest name, note and cooldown.
        let emitted = source
            .build_test_event(source::DryRunContext {
                row: &current,
                now: Timestamp::now(),
                evaluation: Some(preview.evaluation),
            })
            .await?;
        let event = record(&mut tx, &current, Timestamp::now(), &emitted)
            .await?
            .unwrap();
        tx.commit().await?;
        let _ = self.changes.send(current.delivery_target());
        let message =
            self.format_message(&current, emitted.kind, &emitted.raw_body, &emitted.payload);
        self.deliver(&current, &event, &message, dispatcher, None)
            .await?;
        Ok(
            sqlx::query_as("SELECT * FROM trigger_events WHERE event_id=?")
                .bind(event)
                .fetch_one(&self.db)
                .await?,
        )
    }
    pub(crate) async fn deliver(
        &self,
        row: &TriggerRow,
        event: &str,
        message: &str,
        dispatcher: &impl TargetDispatcher,
        mut shutdown: Option<watch::Receiver<bool>>,
    ) -> Result<()> {
        let target = row.delivery_target();
        let mut delays = [2, 5, 15].into_iter();
        let mut invalid = None;
        let (status, error) = loop {
            match dispatcher.dispatch(&target, message).await {
                DeliveryOutcome::Delivered => break ("delivered", None),
                DeliveryOutcome::Uncertain => break ("uncertain", Some("delivery uncertain")),
                DeliveryOutcome::PermanentFailure => {
                    invalid = inspect_target_invalidation(&mut *self.db.acquire().await?, &target)
                        .await?;
                    if invalid.is_some() {
                        break ("target_unavailable", invalid);
                    }
                    break (
                        "permanent_failure",
                        Some("target rejected delivery due to configuration or runtime error"),
                    );
                }
                DeliveryOutcome::RetryableFailure => {
                    let (Some(rx), Some(delay)) = (shutdown.as_mut(), delays.next()) else {
                        break ("retryable_failure", Some("delivery failed"));
                    };
                    tokio::select! {
                        _ = rx.wait_for(|stop| *stop) => {
                            break ("retryable_failure", Some("aborted: shutdown"));
                        }
                        _ = sleep(Duration::from_secs(delay)) => {}
                    }
                    let valid: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM triggers WHERE trigger_id=? AND
                         enabled AND target_version=?)",
                    )
                    .bind(&row.trigger_id)
                    .bind(row.target_version)
                    .fetch_one(&self.db)
                    .await?;
                    if !valid {
                        break (
                            "retryable_failure",
                            Some("aborted: trigger updated or disabled"),
                        );
                    }
                }
            }
        };
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query(
            "UPDATE trigger_events SET delivery_status=?, delivery_error=?, delivered_at=?
             WHERE event_id=?",
        )
        .bind(status)
        .bind(error)
        .bind((status == "delivered").then(|| stamp(Timestamp::now())))
        .bind(event)
        .execute(&mut *tx)
        .await?;
        let disable = invalid.filter(|_| shutdown.is_some());
        if let Some(reason) = disable {
            sqlx::query(&format!(
                "UPDATE triggers SET enabled=0, disabled_reason=?, next_check_at=NULL,
                 source_state={DISABLED_STATE}, updated_at=?
                 WHERE trigger_id=? AND enabled AND target_version=? AND target_kind=? AND
                 target_application_id IS ? AND target_id=?"
            ))
            .bind(reason)
            .bind(stamp(Timestamp::now()))
            .bind(&row.trigger_id)
            .bind(row.target_version)
            .bind(&row.target_kind)
            .bind(&row.target_application_id)
            .bind(&row.target_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        let _ = self.changes.send(target);
        if disable.is_some() {
            self.runtime.invalidate(&row.trigger_id);
        }
        Ok(())
    }
}
