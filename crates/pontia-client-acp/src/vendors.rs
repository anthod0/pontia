pub(crate) mod antigravity;
pub(crate) mod grok;
pub(crate) mod kiro;

use crate::AgentProfile;
use crate::{AcpAgentDefinition, vendor::VendorHooks};
use serde::Serialize;
use std::sync::LazyLock;

pub(crate) use grok::Promotions;
pub(crate) use kiro::SteeringReport;

pub(crate) struct AcpVendor {
    pub id: &'static str,
    pub definition: fn() -> AcpAgentDefinition,
    pub hooks: VendorHooks,
}

pub(crate) static BUILTINS: LazyLock<Vec<AcpVendor>> =
    LazyLock::new(|| vec![antigravity::vendor(), grok::vendor(), kiro::vendor()]);

static DEFAULT: LazyLock<VendorHooks> = LazyLock::new(VendorHooks::default);
pub(crate) fn hooks(id: &str) -> &'static VendorHooks {
    BUILTINS
        .iter()
        .find(|v| v.id == id)
        .map_or(&DEFAULT, |v| &v.hooks)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompactionProtocol {
    Grok,
    Kiro,
}

impl CompactionProtocol {
    pub(crate) fn hooks(self) -> &'static crate::vendor::Compaction {
        match self {
            Self::Grok => &grok::compaction::HOOKS,
            Self::Kiro => &kiro::compaction::HOOKS,
        }
    }
}

pub(crate) fn model_probe(
    meta: Option<&agent_client_protocol::v1::schema::Meta>,
) -> &'static crate::vendor::ModelProbe {
    BUILTINS
        .iter()
        .map(|v| &v.hooks.models)
        .find(|probe| meta.is_some_and(|m| m.contains_key(probe.capability)))
        .unwrap_or(&DEFAULT.models)
}

#[derive(Debug)]
pub enum RestrictedExecution {
    Antigravity,
    Kiro,
    AgentProfile(&'static AgentProfile),
}

impl RestrictedExecution {
    pub(crate) fn workspace(&self) -> &'static crate::vendor::Workspace {
        match self {
            Self::Antigravity => &antigravity::WORKSPACE,
            Self::Kiro => &kiro::WORKSPACE,
            Self::AgentProfile(_) => &crate::vendor::Workspace::EMPTY,
        }
    }
}

pub(crate) fn relay_hooks(context: &serde_json::Value) -> &'static VendorHooks {
    hooks(context["vendor"].as_str().unwrap_or_default())
}
