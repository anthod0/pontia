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
    pub session_id: Option<String>,
    pub workflow_id: Option<String>,
    pub skip_reason: Option<String>,
    pub session_state: Option<String>,
    pub workflow_progress: Option<WorkflowProgress>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum DeliveryTargetKind {
    Bot,
    Session,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WorkflowProgress {
    pub state: String,
    pub completed: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Default, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum ScheduleKind {
    #[default]
    Session,
    Workflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "TEXT", rename_all = "snake_case")]
pub enum OverlapPolicy {
    Allow,
    Skip,
    CancelPrevious,
}

impl ScheduleKind {
    fn default_policy(self) -> OverlapPolicy {
        match self {
            Self::Session => OverlapPolicy::Allow,
            Self::Workflow => OverlapPolicy::Skip,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowSpec {
    pub title: String,
    pub nodes: Vec<pontia_workflow::WorkflowNodeDefinition>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateSchedule {
    #[serde(default)]
    pub kind: ScheduleKind,
    pub overlap_policy: Option<OverlapPolicy>,
    pub workflow_spec: Option<WorkflowSpec>,
    #[serde(default)]
    pub disabled: bool,
    pub cron_expr: String,
    pub profile_id: Option<String>,
    pub workspace_id: String,
    pub prompt: Option<String>,
    pub delivery_target_kind: DeliveryTargetKind,
    pub delivery_target_id: String,
    pub delivery_topic_id: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BotDestination {
    pub bot_id: String,
    pub topic_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum SchedulePromptPatch {
    Session {
        prompt: Option<String>,
        profile_id: Option<String>,
    },
    Workflow {
        nodes: Vec<NodePrompt>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodePrompt {
    pub id: String,
    pub instructions: Option<String>,
    pub execution_profile_id: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateSchedule {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<BotDestination>,
    pub kind: Option<ScheduleKind>,
    pub overlap_policy: Option<OverlapPolicy>,
    pub workflow_spec: Option<WorkflowSpec>,
    pub cron_expr: Option<String>,
    pub profile_id: Option<String>,
    pub workspace_id: Option<String>,
    pub prompt: Option<String>,
}

#[derive(Debug, sqlx::FromRow, Serialize, Deserialize)]
pub struct ScheduleRow {
    pub kind: ScheduleKind,
    pub overlap_policy: OverlapPolicy,
    #[sqlx(json(nullable))]
    pub workflow_spec: Option<WorkflowSpec>,
    pub schedule_id: String,
    pub cron_expr: String,
    pub profile_id: Option<String>,
    pub workspace_id: String,
    pub prompt: Option<String>,
    pub delivery_target_kind: DeliveryTargetKind,
    pub delivery_target_id: String,
    pub delivery_topic_id: Option<String>,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl ScheduleRow {
    fn delivery_target(&self) -> pontia_core::delivery::DeliveryTarget {
        use pontia_core::delivery::DeliveryTarget;
        if let Some(topic) = &self.delivery_topic_id {
            return DeliveryTarget::bot_topic(&self.delivery_target_id, topic);
        }
        match self.delivery_target_kind {
            DeliveryTargetKind::Bot => DeliveryTarget::Application {
                application_id: "bot".into(),
                target_id: self.delivery_target_id.clone(),
            },
            DeliveryTargetKind::Session => DeliveryTarget::Session {
                session_id: self.delivery_target_id.clone(),
            },
        }
    }
}

#[derive(Debug, PartialEq, Eq, sqlx::FromRow, Serialize, Deserialize)]
pub struct ScheduleRunRow {
    pub run_id: String,
    pub schedule_id: String,
    pub session_id: Option<String>,
    pub workflow_id: Option<String>,
    pub skip_reason: Option<String>,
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
