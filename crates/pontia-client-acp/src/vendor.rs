use crate::{
    AcpLaunch,
    install::Installer,
    peer::{Peer, SessionState},
    relay::Observation,
};
use agent_client_protocol::v1::schema::{InitializeResponse, Meta};
use pontia_agent_control::{
    ClientControlStore,
    client_contract::{ClientOperation, LaunchFile, model_settings, quota::QuotaFetchOutcome},
    control::InputReceipt,
    runtime::ControlTarget,
    sessions::SessionModel,
};
use pontia_core::{Result, SessionMode};
use serde_json::Value;
use std::{future::Future, path::Path, pin::Pin, sync::Arc, time::Duration};
use tokio::process::Command;

type QuotaQuery =
    fn(Command, &[String], Duration) -> Pin<Box<dyn Future<Output = QuotaFetchOutcome> + Send>>;
type ReadSettings = for<'a> fn(
    &'a AcpLaunch,
    &'a [SessionModel],
    &'a Path,
) -> ClientOperation<'a, model_settings::NativeEfforts>;
type WriteSettings = for<'a> fn(
    &'a AcpLaunch,
    &'a SessionModel,
    Option<&'a str>,
    &'a Path,
) -> ClientOperation<'a, ()>;

#[derive(Default)]
pub(crate) struct VendorHooks {
    pub version_prefix: Option<&'static str>,
    pub trust_directory: Option<for<'a> fn(&'a AcpLaunch, &'a Path) -> ClientOperation<'a, ()>>,
    pub steering: Option<&'static Steering>,
    pub prompt_meta: Option<&'static PromptMeta>,
    pub prompt_steering: Option<Steer>,
    pub unpositioned_tools: bool,
    pub first_prompt: bool,
    pub one_time_permissions: bool,
    pub permission_label: Option<fn(&str, String) -> String>,
    pub usage: Option<fn(&Value, &Value) -> Option<Observation>>,
    pub tools: crate::tool_use::ToolSchema,
    pub models: ModelProbe,
    pub bot_profile: Option<&'static crate::AgentProfile>,
    pub configure_bot: Option<ConfigureBot>,
    pub model_windows: Option<ModelWindows>,
    pub auth: Option<&'static crate::auth::Auth>,
    pub installer: Option<fn() -> Installer>,
    pub quota: Option<QuotaQuery>,
    pub read_settings: Option<ReadSettings>,
    pub write_settings: Option<WriteSettings>,
}

pub(crate) struct ModelProbe {
    pub capability: &'static str,
    pub deferred: bool,
    pub requires_delete: Option<&'static str>,
    pub rotate: bool,
    pub enrich: fn(&mut pontia_agent_control::agent_clients::AgentClientModels, &serde_json::Value),
}

impl Default for ModelProbe {
    fn default() -> Self {
        Self {
            capability: "",
            deferred: false,
            requires_delete: None,
            rotate: false,
            enrich: |_, _| {},
        }
    }
}

type ConfigureBot =
    for<'a> fn(&'a ClientControlStore, &'a Path, &'a mut AcpLaunch) -> ClientOperation<'a, ()>;
type ModelWindows = for<'a> fn(
    &'a AcpLaunch,
    &'a Path,
) -> ClientOperation<'a, std::collections::BTreeMap<String, u64>>;
type ConfigureLaunch =
    fn(&ClientControlStore, &Path, &Path, SessionMode, &mut AcpLaunch) -> Result<()>;
pub(crate) struct Workspace {
    pub files: &'static [LaunchFile],
    pub install_bot: Option<fn(&ClientControlStore, &Path) -> Result<()>>,
    pub configure: Option<ConfigureLaunch>,
    pub meta: fn(SessionMode) -> Meta,
}

impl Workspace {
    pub const EMPTY: Self = Self {
        files: &[],
        install_bot: None,
        configure: None,
        meta: |_| Meta::new(),
    };
}

impl crate::agents::RegisteredAgent {
    pub fn workspace(&self) -> &'static Workspace {
        self.internal_execution
            .map_or(&Workspace::EMPTY, |r| r.workspace())
    }
}

pub(crate) struct Compaction {
    pub method: &'static str,
    pub supported: fn(&InitializeResponse) -> bool,
    pub observe: fn(&mut Value, &Value, &mut Option<String>) -> Option<Observation>,
    pub command: Option<&'static str>,
    pub replay: Option<ReplayCheckpoint>,
    pub separator: Option<fn(&Value, bool) -> bool>,
}

pub(crate) struct ReplayCheckpoint {
    pub method: &'static str,
    pub parse: fn(&Value) -> Option<(String, String)>,
}

type Steer = for<'a> fn(
    &'a Arc<Peer>,
    pontia_agent_control::ControlGuard<'a, SessionState>,
    &'a ControlTarget,
    &'a str,
    &'a str,
) -> ClientOperation<'a, InputReceipt>;

pub(crate) struct Steering {
    pub enabled_key: &'static str,
    pub method: &'static str,
    pub supported: for<'a> fn(&'a Peer, &'a InitializeResponse) -> ClientOperation<'a, bool>,
    pub send: Steer,
    pub receipts: fn() -> Box<dyn SteeringReceipts>,
    pub notes: fn() -> Box<dyn SteeringNotes>,
}

pub(crate) trait SteeringReceipts: Send + Sync {
    fn register(&mut self, frame: &Value) -> Result<()>;
    fn observe(&mut self, context: &mut Value, frame: &Value) -> Option<Observation>;
}

pub(crate) trait SteeringNotes: Send + Sync {
    fn replay_input(&mut self, messages: &mut Vec<crate::history::Message>, update: &Value)
    -> bool;
    fn strip_complete(&mut self, text: &mut String);
    fn live(&mut self, context: &Value, frame: &mut Value) -> Option<Value>;
}

pub(crate) struct PromptMeta {
    pub key: &'static str,
    pub supported: fn(&Meta) -> bool,
    pub encode: fn(String) -> Meta,
}
