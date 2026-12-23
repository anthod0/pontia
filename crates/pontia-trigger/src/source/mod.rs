pub mod github;
pub(crate) mod linear;
pub(crate) mod paddle;
mod path_watch;
pub use path_watch::PathWatchProvider;
mod rss;
pub use rss::RssProvider;
mod rules;
pub(crate) mod sentry;
pub(crate) mod shopify;
pub(crate) mod stripe;
mod system_load;
mod verification;
pub mod webhook;
pub(crate) mod x_stream;

use crate::{sampler::Task, *};
use std::sync::Arc;
pub use system_load::*;
use uuid::Uuid;

pub trait TriggerSecretStore: Send + Sync {
    fn github_store(&self) -> Option<FileSecrets> {
        None
    }
    fn read_secret(&self, name: &str) -> Result<Vec<u8>>;
    fn exists(&self, name: &str) -> Result<bool>;
}

pub trait WebhookRoutes: Send + Sync {
    fn remote_ready(&self) -> bool {
        true
    }

    fn create_route(&self, hook_id: Uuid) -> Task<'_, String>;
    fn delete_route(&self, hook_id: Uuid) -> Task<'_, ()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceSchedule {
    Poll {
        default_interval_sec: u32,
        min_interval_sec: u32,
        max_interval_sec: u32,
    },
    Push,
}

impl SourceSchedule {
    pub fn interval(self, requested: Option<u32>) -> Result<Option<u32>> {
        match self {
            Self::Push if requested.is_none() => return Ok(None),
            Self::Poll {
                default_interval_sec,
                min_interval_sec,
                max_interval_sec,
            } => {
                let interval = requested.unwrap_or(default_interval_sec);
                if (min_interval_sec..=max_interval_sec).contains(&interval) {
                    return Ok(Some(interval));
                }
            }
            Self::Push => {}
        }
        Err(Error::Domain(
            "invalid trigger name, note, interval or cooldown".into(),
        ))
    }
}

pub struct ConfigContext<'a> {
    pub secrets: Option<&'a dyn TriggerSecretStore>,
}

pub(crate) fn age(now: Timestamp, since: Option<&str>) -> Result<i64> {
    Ok(match since {
        Some(t) => now.as_millisecond() - parse(t)?.as_millisecond(),
        None => i64::MAX,
    })
}

pub struct PollContext<'a> {
    pub now: Timestamp,
    pub row: &'a TriggerRow,
    pub interval_sec: u32,
}

pub struct PollDecision {
    pub state: Value,
    pub event: Option<EmittedEvent>,
    pub can_defer_write: bool,
}

pub struct EmittedEvent {
    pub kind: &'static str,
    pub dedup_key: Option<String>,
    pub summary: String,
    pub payload: Value,
    pub raw_body: String,
    pub starts_cooldown: bool,
}

pub struct DryRunContext<'a> {
    pub row: &'a TriggerRow,
    pub now: Timestamp,
    pub evaluation: Option<Value>,
}

pub struct DryRunResult {
    pub evaluation: Value,
    pub raw_body: String,
}

pub trait SourceProvider: Send + Sync {
    fn kind(&self) -> &'static str;
    fn schedule(&self) -> SourceSchedule;
    fn default_cooldown_sec(&self) -> u32;
    fn normalize_config<'a>(
        &'a self,
        raw: &'a Value,
        ctx: &'a ConfigContext<'a>,
    ) -> Task<'a, Value>;
    fn evaluate_poll<'a>(&'a self, ctx: PollContext<'a>) -> Task<'a, PollDecision>;
    fn dry_run<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, DryRunResult>;
    fn build_test_event<'a>(&'a self, ctx: DryRunContext<'a>) -> Task<'a, EmittedEvent>;
}

pub struct SourceRegistry(Vec<Arc<dyn SourceProvider>>);

impl SourceRegistry {
    pub fn new(providers: Vec<Arc<dyn SourceProvider>>) -> Self {
        Self(providers)
    }

    pub fn get(&self, kind: &str) -> Result<&dyn SourceProvider> {
        self.0
            .iter()
            .find(|p| p.kind() == kind)
            .map(Arc::as_ref)
            .ok_or_else(|| Error::Domain(format!("unknown trigger source: {kind}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedules_validate_intervals() {
        assert_eq!(SourceSchedule::Push.interval(None).unwrap(), None);
        assert!(SourceSchedule::Push.interval(Some(15)).is_err());
        let poll = SystemLoadProvider(Arc::new(sampler::HostLoadSampler)).schedule();
        assert_eq!(poll.interval(None).unwrap(), Some(15));
        for interval in [5, 3600] {
            assert_eq!(poll.interval(Some(interval)).unwrap(), Some(interval));
        }
        for interval in [4, 3601] {
            assert!(poll.interval(Some(interval)).is_err());
        }
    }
}
