use super::*;
use pontia_core::delivery::TargetDispatcher;
use tokio::{sync::watch, task::JoinSet, time::Duration};

impl TriggerService {
    pub(crate) async fn push_worker(
        &self,
        dispatcher: Arc<impl TargetDispatcher>,
        mut shutdown: watch::Receiver<bool>,
    ) {
        let mut jobs = JoinSet::new();
        let mut active = std::collections::HashMap::new();
        self.runtime.push.notify_one();
        while !*shutdown.borrow() {
            tokio::select! {
                _ = shutdown.changed() => break,
                Some(result) = jobs.join_next_with_id(), if !jobs.is_empty() => {
                    let task = match result {
                        Ok((task,())) => task,
                        Err(e) => {
                            tracing::error!(%e,"push delivery task failed");
                            e.id()
                        }
                    };
                    active.remove(&task);
                },
                _ = self.runtime.push.notified() => {},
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
                Err(e) => tracing::error!(%e,"push queue scan failed"),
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
                                tracing::error!(%e,"push delivery failed")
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
            if let Some(application_id) = &event.target_application_id {
                let _ = self
                    .changes
                    .send(pontia_core::delivery::DeliveryTarget::Application {
                        application_id: application_id.clone(),
                        target_id: event.target_id.clone(),
                    });
            }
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
}
