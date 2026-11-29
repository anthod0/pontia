pub mod cron;
mod events;
pub mod repository;
mod scheduler;
pub mod service;

use jiff::Timestamp;
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};

pub use service::ScheduleService;

pub const APPLICATION_ID: &str = "schedule";
pub const RESULTS_SUBSCRIBER_ID: &str = "schedule.results";

#[derive(Debug, Serialize, Deserialize)]
pub struct ScheduleRunView {
    pub run_id: String,
    pub scheduled_for: String,
    pub session_id: String,
    pub session_state: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum DeliveryTargetKind {
    Bot,
    Session,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateSchedule {
    #[serde(default)]
    pub disabled: bool,
    pub cron_expr: String,
    pub profile_id: String,
    pub workspace_id: String,
    pub prompt: String,
    pub delivery_target_kind: DeliveryTargetKind,
    pub delivery_target_id: String,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateSchedule {
    pub cron_expr: Option<String>,
    pub profile_id: Option<String>,
    pub workspace_id: Option<String>,
    pub prompt: Option<String>,
}

#[derive(Debug, sqlx::FromRow, Serialize, Deserialize)]
pub struct ScheduleRow {
    pub schedule_id: String,
    pub cron_expr: String,
    pub profile_id: String,
    pub workspace_id: String,
    pub prompt: String,
    pub delivery_target_kind: DeliveryTargetKind,
    pub delivery_target_id: String,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, PartialEq, Eq, sqlx::FromRow, Serialize, Deserialize)]
pub struct ScheduleRunRow {
    pub run_id: String,
    pub schedule_id: String,
    pub session_id: String,
    pub scheduled_for: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ScheduleView {
    pub schedule: ScheduleRow,
    pub next_run_at: Option<String>,
    pub last_run: Option<ScheduleRunRow>,
}

fn utc_millis(time: Timestamp) -> String {
    format!("{time:.3}")
}

#[derive(Debug, PartialEq, Eq)]
pub struct RunReference {
    schedule_id: String,
    scheduled_for: Timestamp,
}

impl RunReference {
    pub fn new(schedule_id: &str, scheduled_for: Timestamp) -> Result<Self> {
        let valid_id = schedule_id.strip_prefix("sch_").is_some_and(|suffix| {
            uuid::Uuid::parse_str(suffix)
                .is_ok_and(|id| id.get_version_num() == 7 && id.hyphenated().to_string() == suffix)
        });
        if !valid_id || scheduled_for.as_nanosecond() % 60_000_000_000 != 0 {
            return Err(Error::Domain(
                "invalid schedule ID or UTC minute slot".into(),
            ));
        }
        Ok(Self {
            schedule_id: schedule_id.to_owned(),
            scheduled_for,
        })
    }

    pub fn schedule_id(&self) -> &str {
        &self.schedule_id
    }
    pub fn scheduled_for(&self) -> Timestamp {
        self.scheduled_for
    }

    pub fn encode(&self) -> String {
        format!("{}:{}", self.schedule_id, utc_millis(self.scheduled_for))
    }

    pub fn decode(reference: &str) -> Result<Self> {
        let invalid = || Error::Domain("invalid schedule run reference".into());
        let (id, slot) = reference.split_once(':').ok_or_else(invalid)?;
        let time = slot.parse().map_err(|_| invalid())?;
        if utc_millis(time) != slot {
            return Err(invalid());
        }
        Self::new(id, time)
    }
}
