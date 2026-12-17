mod action;
mod engine;
mod format;
mod push;
mod secrets;
pub use secrets::FileSecrets;
mod repository;
pub mod sampler;
mod service;
pub mod source;

use jiff::Timestamp;
use pontia_core::{Error, Result, delivery::DeliveryTarget};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use service::TriggerService;
pub use source::{TriggerSecretStore, WebhookRoutes};
use sqlx::types::Json;

pub const APPLICATION_ID: &str = "trigger";

fn stamp(now: Timestamp) -> String {
    format!("{now:.3}")
}

fn parse(s: &str) -> Result<Timestamp> {
    s.parse()
        .map_err(|_| Error::Domain(format!("invalid timestamp {s}")))
}

#[derive(Default, Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ActionConfig {
    pub note: Option<String>,
}

pub struct CreateTrigger {
    pub name: String,
    pub source_config: Value,
    pub action_config: ActionConfig,
    pub target: DeliveryTarget,
    pub disabled: bool,
    pub poll_interval_sec: Option<u32>,
    pub cooldown_sec: Option<u32>,
}

#[derive(Default)]
pub struct UpdateTrigger {
    pub name: Option<String>,
    pub source_config: Option<Value>,
    pub action_config: Option<ActionConfig>,
    pub transfer: Option<TransferTrigger>,
    pub poll_interval_sec: Option<u32>,
    pub cooldown_sec: Option<u32>,
}

pub struct TransferTrigger {
    pub target: DeliveryTarget,
    pub enable: bool,
}

#[derive(Debug, Clone, PartialEq, sqlx::FromRow, Serialize)]
pub struct TriggerRow {
    pub trigger_id: String,
    pub name: String,
    pub source_kind: String,
    pub source_config: Json<Value>,
    pub action_kind: String,
    pub action_config: Json<ActionConfig>,
    pub target_kind: String,
    pub target_application_id: Option<String>,
    pub target_id: String,
    pub target_version: i64,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
    pub poll_interval_sec: Option<u32>,
    pub cooldown_sec: u32,
    pub source_state: Json<Value>,
    pub last_checked_at: Option<String>,
    pub next_check_at: Option<String>,
    pub last_triggered_at: Option<String>,
    pub cooldown_until: Option<String>,
    pub last_error: Option<String>,
    pub consecutive_errors: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl TriggerRow {
    pub fn delivery_target(&self) -> DeliveryTarget {
        match &self.target_application_id {
            Some(app) => DeliveryTarget::Application {
                application_id: app.clone(),
                target_id: self.target_id.clone(),
            },
            None => DeliveryTarget::Session {
                session_id: self.target_id.clone(),
            },
        }
    }
}

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct TriggerEvent {
    pub event_id: String,
    pub trigger_id: String,
    pub event_kind: String,
    pub summary: String,
    pub payload: Json<Value>,
    pub action_kind: String,
    pub target_kind: String,
    pub target_application_id: Option<String>,
    pub target_id: String,
    pub delivery_status: String,
    pub delivery_error: Option<String>,
    pub occurrence_count: i64,
    pub occurred_at: String,
    pub delivered_at: Option<String>,
}

#[derive(Serialize)]
pub struct TriggerView {
    #[serde(flatten)]
    pub row: TriggerRow,
    #[serde(skip)]
    pub load: Option<source::LoadState>,
    pub latest_event: Option<TriggerEvent>,
}

#[derive(Serialize)]
pub struct Preview {
    pub evaluation: Value,
    pub message: String,
    pub invalid_reason: Option<&'static str>,
}
