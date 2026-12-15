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
        let row = self.get(id).await?;
        require_target(&mut *self.db.acquire().await?, &row.delivery_target()).await?;
        let eval = self
            .source
            .dry_run(Timestamp::now(), &row.source_config)
            .await?;
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let current = get(&mut tx, id).await?;
        if current.target_version != row.target_version
            || current.source_config != row.source_config
        {
            return Err(Error::StateConflict("trigger changed during test".into()));
        }
        require_target(&mut tx, &current.delivery_target()).await?;
        let event = record(&mut tx, &current, Timestamp::now(), "test", None, &eval)
            .await?
            .unwrap();
        tx.commit().await?;
        let message = self.source.format_event(&current, "test", &eval, 0);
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
        if shutdown.is_some()
            && let Some(reason) = invalid
        {
            sqlx::query(
                "UPDATE triggers SET enabled=0, disabled_reason=?, next_check_at=NULL,
                 source_state=json_remove(source_state, '$.phase', '$.breach_since',
                 '$.alerted_at', '$.notified_in_cycle'), updated_at=?
                 WHERE trigger_id=? AND enabled AND target_version=? AND target_kind=? AND
                 target_application_id IS ? AND target_id=?",
            )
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
        Ok(())
    }
}
