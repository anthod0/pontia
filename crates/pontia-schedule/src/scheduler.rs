use crate::{ScheduleService, cron::Cron, service::TriggerOrigin, utc_millis};
use jiff::{Timestamp, tz::TimeZone};
use pontia_core::Result;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex as StdMutex, Weak},
    time::Duration,
};
use tokio::{
    sync::{Mutex, Notify, OwnedMutexGuard, watch},
    task::JoinSet,
};

#[derive(Default)]
pub(crate) struct ScheduleRuntime {
    pub(crate) wakeup: Notify,
    locks: StdMutex<HashMap<String, Weak<Mutex<()>>>>,
}

impl ScheduleRuntime {
    pub(crate) async fn lock(&self, id: &str) -> OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self.locks.lock().unwrap();
            if let Some(lock) = locks.get(id).and_then(Weak::upgrade) {
                lock
            } else {
                locks.retain(|_, lock| lock.strong_count() > 0);
                let lock = Arc::new(Mutex::new(()));
                locks.insert(id.to_owned(), Arc::downgrade(&lock));
                lock
            }
        };
        lock.lock_owned().await
    }
}

pub(crate) fn minute(now: Timestamp) -> Timestamp {
    Timestamp::from_second(now.as_second().div_euclid(60) * 60).expect("representable UTC minute")
}

impl ScheduleService {
    pub async fn run_scheduler(self, shutdown: watch::Receiver<bool>) -> Result<()> {
        self.run_with_clock(shutdown, Timestamp::now).await
    }

    pub(crate) async fn run_with_clock(
        self,
        mut shutdown: watch::Receiver<bool>,
        now: impl Fn() -> Timestamp,
    ) -> Result<()> {
        let mut last_checked = minute(now());
        let mut tasks = JoinSet::new();
        let mut in_flight = HashSet::new();
        while !*shutdown.borrow() && shutdown.has_changed().is_ok() {
            let enabled = self.repository.enabled().await?;
            let checked_at = now();
            let current = minute(checked_at);
            let advanced = advanced_minute(&mut last_checked, current);
            let zone = TimeZone::system();
            let local = zone.to_datetime(current);
            let next_minute =
                Timestamp::from_second(current.as_second() + 60).expect("next minute");
            let next_local = zone.to_datetime(next_minute);
            let mut deadline_ms = checked_at.as_millisecond() + 60_000;
            for schedule in enabled {
                let cron = Cron::parse(&schedule.cron_expr)?;
                // Only the next minute can be due within the clock recheck interval.
                if cron.matches(next_local) {
                    deadline_ms = next_minute.as_millisecond();
                }
                if !advanced || !cron.matches(local) {
                    continue;
                }
                // An edit during this minute takes effect at the next slot. A timestamp
                // in the future can belong to a definition persisted before a clock rollback.
                if schedule.updated_at >= utc_millis(current)
                    && schedule.updated_at <= utc_millis(checked_at)
                {
                    continue;
                }
                let slot = (schedule.schedule_id, current);
                if in_flight.insert(slot.clone()) {
                    let service = self.clone();
                    tasks.spawn(async move {
                        let origin = TriggerOrigin::Cron {
                            updated_at: schedule.updated_at,
                        };
                        if let Err(error) = service.trigger_slot(&slot.0, slot.1, origin).await {
                            tracing::warn!(schedule_id=%slot.0, %error, "Schedule trigger failed");
                        }
                        slot
                    });
                }
            }
            let delay_ms = (deadline_ms - now().as_millisecond()).clamp(0, 60_000);
            tokio::select! {
                _ = shutdown.wait_for(|stop| *stop) => break,
                _ = self.runtime.wakeup.notified() => {},
                _ = tokio::time::sleep(Duration::from_millis(delay_ms as u64)) => {},
                Some(result) = tasks.join_next(), if !tasks.is_empty() => {
                    let slot = result.map_err(|err| pontia_core::Error::Domain(err.to_string()))?;
                    in_flight.remove(&slot);
                }
            }
        }
        while let Some(result) = tasks.join_next().await {
            result.map_err(|err| pontia_core::Error::Domain(err.to_string()))?;
        }
        Ok(())
    }
}

fn advanced_minute(last: &mut Timestamp, current: Timestamp) -> bool {
    current > std::mem::replace(last, current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jumps_consider_only_the_current_minute_and_reset_after_rollback() {
        let at = |minute: i64| Timestamp::from_second(minute * 60).unwrap();
        let mut last = at(10);
        for (minute, expected) in [(10, false), (20, true), (20, false), (5, false), (6, true)] {
            assert_eq!(advanced_minute(&mut last, at(minute)), expected);
            assert_eq!(last, at(minute));
        }
    }
}
