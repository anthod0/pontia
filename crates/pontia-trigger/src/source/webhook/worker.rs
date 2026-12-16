use super::*;
use pontia_core::delivery::TargetDispatcher;
use tokio::{
    sync::watch,
    task::JoinSet,
    time::{Duration, interval},
};

impl TriggerService {
    pub(crate) async fn webhook_worker(
        &self,
        dispatcher: Arc<impl TargetDispatcher>,
        mut shutdown: watch::Receiver<bool>,
    ) {
        let mut daily = interval(Duration::from_secs(86400));
        let mut jobs = JoinSet::new();
        let mut active = std::collections::HashMap::new();
        while !*shutdown.borrow() {
            tokio::select! {
                _ = shutdown.changed() => break,
                _ = daily.tick() => {
                    if let Err(e) = self.reminders(Timestamp::now()).await {
                        tracing::error!(%e,"webhook reminder failed")
                    }
                },
                Some(result) = jobs.join_next_with_id(), if !jobs.is_empty() => {
                    let task = match result {
                        Ok((task,())) => task,
                        Err(e) => {
                            tracing::error!(%e,"webhook delivery task failed");
                            e.id()
                        }
                    };
                    active.remove(&task);
                },
                _ = self.runtime.webhook.notified() => {},
                _ = tokio::time::sleep(Duration::from_secs(5)) => {}
            }
            if jobs.len() >= 16 {
                continue;
            }
            let pending = sqlx::query_as::<_, TriggerEvent>(
                "SELECT e.* FROM trigger_events e JOIN triggers USING(trigger_id)
                 WHERE poll_interval_sec IS NULL AND delivery_status='pending' AND event_kind='fired'
                 ORDER BY occurred_at,event_id LIMIT 16",
            )
            .fetch_all(&self.db)
            .await;
            match pending {
                Err(e) => tracing::error!(%e,"webhook queue scan failed"),
                Ok(events) => {
                    for event in events {
                        if jobs.len() == 16 {
                            break;
                        }
                        if active.values().any(|id| id == &event.event_id) {
                            continue;
                        }
                        let service = self.clone();
                        let dispatcher = dispatcher.clone();
                        let rx = shutdown.clone();
                        let id = event.event_id.clone();
                        let task = jobs.spawn(async move {
                            if let Err(e) = service.send_pending(&event, &*dispatcher, rx).await {
                                tracing::error!(%e,"webhook delivery failed")
                            }
                        });
                        active.insert(task.id(), id);
                    }
                }
            }
        }
    }
    async fn send_pending(
        &self,
        event: &TriggerEvent,
        dispatcher: &impl TargetDispatcher,
        rx: watch::Receiver<bool>,
    ) -> Result<()> {
        let row = self.get(&event.trigger_id).await?;
        if !row.enabled || event.payload["version"] != row.target_version {
            sqlx::query(
                "UPDATE trigger_events SET delivery_status='retryable_failure',
                 delivery_error='trigger disabled or transferred' WHERE event_id=?",
            )
            .bind(&event.event_id)
            .execute(&self.db)
            .await?;
        } else {
            let message = self.format_message(
                &row,
                "fired",
                event.payload["text"].as_str().unwrap_or(&event.summary),
                &event.payload,
            );
            self.deliver(&row, &event.event_id, &message, dispatcher, Some(rx))
                .await?;
        }
        repository::trim_history(&mut *self.db.acquire().await?, &row).await
    }

    async fn reminders(&self, now: Timestamp) -> Result<()> {
        self.github_reminders(now).await?;
        let ids=sqlx::query_scalar::<_,String>(
            "SELECT trigger_id FROM triggers JOIN webhook_hooks USING(trigger_id)
             WHERE enabled AND target_kind='application' AND token_expires_at>? AND token_expires_at<=?",
        )
            .bind(stamp(now)).bind(stamp(now+Duration::from_secs(30*86400))).fetch_all(&self.db).await?;
        for id in ids {
            let _guard = self.runtime.lock(&id).lock_owned().await;
            let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
            let row = repository::get::<Value>(&mut tx, &id).await?;
            let expires: String =
                sqlx::query_scalar("SELECT token_expires_at FROM webhook_hooks WHERE trigger_id=?")
                    .bind(&id)
                    .fetch_one(&mut *tx)
                    .await?;
            let remaining = parse(&expires)?.as_second() - now.as_second();
            if !row.enabled
                || row.target_kind != "application"
                || !(1..=30 * 86400).contains(&remaining)
            {
                continue;
            }
            let days = if remaining <= 7 * 86400 { 7 } else { 30 };
            if row.source_state["reminded_days"]
                .as_i64()
                .is_some_and(|d| d <= days)
            {
                continue;
            }
            let text = format!(
                "Webhook URL expires on {expires}. Renew with pontia trigger webhook renew {id} and update the sender URL."
            );
            repository::record(
                &mut tx,
                &row,
                now,
                &EmittedEvent {
                    kind: "fired",
                    dedup_key: Some(format!("expiry:{expires}:{days}")),
                    summary: "Webhook URL expiring".into(),
                    payload: json!({"text":text,"version":row.target_version}),
                    raw_body: text,
                    starts_cooldown: false,
                },
            )
            .await?;
            sqlx::query(
                "UPDATE triggers SET source_state=json_set(source_state,'$.reminded_days',?)
                 WHERE trigger_id=?",
            )
            .bind(days)
            .bind(id)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
        }
        Ok(())
    }
}
