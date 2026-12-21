use crate::{
    source::{PollContext, age},
    *,
};
use pontia_core::delivery::TargetDispatcher;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{Notify, watch},
    task::JoinSet,
};

struct LiveProbe {
    checked: String,
    next: String,
    live_state: Value,
    version: i64,
}

#[derive(Default)]
pub(crate) struct Runtime {
    pub wake: Notify,
    pub push: Notify,
    pub x_stream: Arc<Notify>,
    probes: Mutex<HashMap<String, LiveProbe>>,
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Runtime {
    pub fn invalidate(&self, id: &str) {
        self.probes.lock().unwrap().remove(id);
        self.notify_change()
    }

    pub fn notify_change(&self) {
        self.wake.notify_one();
        self.x_stream.notify_waiters();
    }

    pub fn overlay(&self, row: &mut TriggerRow) {
        if let Some(p) = self.probes.lock().unwrap().get(&row.trigger_id)
            && row.enabled
            && row.poll_interval_sec.is_some()
            && p.version == row.target_version
            && row.last_error.is_none()
            && row
                .last_checked_at
                .as_ref()
                .is_none_or(|at| at <= &p.checked)
        {
            row.last_checked_at = Some(p.checked.clone());
            row.next_check_at = Some(p.next.clone());
            row.source_state = Json(p.live_state.clone());
        }
    }

    pub fn lock(&self, id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.locks.lock().unwrap();
        locks.retain(|_, v| Arc::strong_count(v) > 1);
        locks.entry(id.into()).or_default().clone()
    }
}

impl TriggerService {
    pub fn x_stream_wakeup(&self) -> Arc<Notify> {
        self.runtime.x_stream.clone()
    }

    pub async fn run_engine(
        self,
        dispatcher: impl TargetDispatcher,
        mut shutdown: watch::Receiver<bool>,
    ) {
        let dispatcher = Arc::new(dispatcher);
        let mut workers = JoinSet::new();
        let service = self.clone();
        let sender = dispatcher.clone();
        let rx = shutdown.clone();
        workers.spawn(async move { service.push_worker(sender, rx).await });
        let service = self.clone();
        let rx = shutdown.clone();
        workers.spawn(async move { service.run_x_streams(rx).await });
        while !*shutdown.borrow() {
            let now = Timestamp::now();
            let ids = sqlx::query_scalar::<_, String>(
                "SELECT trigger_id FROM triggers WHERE enabled=1 AND poll_interval_sec IS
                 NOT NULL AND (next_check_at IS NULL OR next_check_at<=?)",
            )
            .bind(stamp(now))
            .fetch_all(&self.db)
            .await;
            match ids {
                Err(e) => tracing::error!(%e,"trigger scan failed"),
                Ok(ids) => {
                    for id in ids {
                        if self
                            .runtime
                            .probes
                            .lock()
                            .unwrap()
                            .get(&id)
                            .is_some_and(|p| p.next > stamp(now))
                        {
                            continue;
                        }
                        let service = self.clone();
                        let dispatcher = dispatcher.clone();
                        let rx = shutdown.clone();
                        workers.spawn(async move {
                            if let Err(e) = service.poll(&id, now, &*dispatcher, rx).await {
                                tracing::warn!(%e,%id,"trigger poll failed")
                            }
                        });
                    }
                }
            }
            while let Some(result) = workers.try_join_next() {
                if let Err(e) = result {
                    tracing::error!(%e,"trigger worker failed")
                }
            }
            tokio::select! {
                _ = shutdown.changed() => break,
                _ = self.runtime.wake.notified() => {},
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
        }
        workers.join_all().await;
    }

    pub async fn poll(
        &self,
        id: &str,
        now: Timestamp,
        dispatcher: &impl TargetDispatcher,
        shutdown: watch::Receiver<bool>,
    ) -> Result<()> {
        let lock = self.runtime.lock(id);
        let mut row = self.get(id).await?;
        let Some(interval_sec) = row.poll_interval_sec else {
            return Ok(());
        };
        let persisted = row.last_checked_at.clone();
        self.runtime.overlay(&mut row);
        let checked = stamp(now);
        if !row.enabled || row.next_check_at.as_ref().is_some_and(|t| t > &checked) {
            return Ok(());
        }
        let next = stamp(now + Duration::from_secs(interval_sec.into()));
        let decision = self
            .sources
            .get(&row.source_kind)?
            .evaluate_poll(PollContext {
                row: &row,
                now,
                interval_sec,
            })
            .await;
        // Sampling can block on the filesystem. Recheck the row after taking
        // the lock so edits made during sampling win.
        let guard = lock.lock_owned().await;
        let mut current = self.get(id).await?;
        self.runtime.overlay(&mut current);
        if current != row {
            return Ok(());
        }
        let probe = |live_state| LiveProbe {
            checked: checked.clone(),
            next: next.clone(),
            live_state,
            version: row.target_version,
        };
        if let Ok(d) = &decision
            && d.can_defer_write
            && d.event.is_none()
            && row.last_error.is_none()
            && age(now, persisted.as_deref())? < 60000
        {
            self.runtime
                .probes
                .lock()
                .unwrap()
                .insert(id.into(), probe(d.state.clone()));
            return Ok(());
        }
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        // Bot deletion and Topic archival run in an external transaction.
        if !repository::get(&mut tx, id).await?.enabled {
            return Ok(());
        }
        let d = match decision {
            Ok(d) => d,
            Err(e) => {
                sqlx::query(
                    "UPDATE triggers SET next_check_at=?, last_error=?,
                     consecutive_errors=consecutive_errors+1 WHERE trigger_id=?",
                )
                .bind(next)
                .bind(e.to_string())
                .bind(id)
                .execute(&mut *tx)
                .await?;
                tx.commit().await?;
                self.runtime.probes.lock().unwrap().remove(id);
                return Ok(());
            }
        };
        let mut delivery = None;
        let mut cooldown = row.cooldown_until.clone();
        let mut fired = row.last_triggered_at.clone();
        if let Some(event) = d.event {
            if event.starts_cooldown {
                fired = Some(checked.clone());
                cooldown = Some(stamp(now + Duration::from_secs(row.cooldown_sec.into())));
            }
            if let Some(event_id) = repository::record(&mut tx, &row, now, &event).await? {
                delivery = Some((
                    event_id,
                    self.format_message(&row, event.kind, &event.raw_body, &event.payload),
                ));
            }
        }
        sqlx::query(
            "UPDATE triggers SET source_state=?, last_checked_at=?, next_check_at=?,
             last_triggered_at=?, cooldown_until=?, last_error=NULL, consecutive_errors=0
             WHERE trigger_id=?",
        )
        .bind(Json(&d.state))
        .bind(&checked)
        .bind(&next)
        .bind(fired)
        .bind(cooldown)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.runtime
            .probes
            .lock()
            .unwrap()
            .insert(id.into(), probe(d.state));
        drop(guard);
        if let Some((event, message)) = delivery {
            let _ = self.changes.send(row.delivery_target());
            self.deliver(&row, &event, &message, dispatcher, Some(shutdown))
                .await?;
        }
        Ok(())
    }
}
