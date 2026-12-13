use std::{collections::BTreeMap, sync::Arc};

use crate::{CompactionProtocol, RestrictedExecution};
use pontia_core::client_capabilities::AgentClientCapabilities;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AcpLaunch {
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct InterjectionProtocol {
    pub method: &'static str,
    pub echo: &'static str,
    pub queue: &'static str,
    pub terminal: &'static str,
    pub promoted_prefix: &'static str,
    pub interjection_marker: &'static str,
    pub display_text: &'static str,
    pub prompt_index: &'static str,
}

#[derive(Debug, Clone)]
pub struct AcpAgentDefinition {
    pub name: String,
    pub launch: AcpLaunch,
    pub new_session_instructions_meta_key: Option<String>,
    pub capabilities: AgentClientCapabilities,
    pub compaction: Option<CompactionProtocol>,
    pub interjection: Option<&'static InterjectionProtocol>,
    pub restricted_execution: Option<&'static RestrictedExecution>,
}

#[derive(Clone)]
pub struct AcpAgents(Arc<BTreeMap<String, RegisteredAgent>>);

impl AcpAgents {
    pub fn builtin() -> Self {
        Self::new(
            crate::vendors::BUILTINS
                .iter()
                .map(|v| (v.id.into(), (v.definition)())),
        )
    }

    pub fn new(agents: impl IntoIterator<Item = (String, AcpAgentDefinition)>) -> Self {
        Self(Arc::new(
            agents
                .into_iter()
                .map(|(key, definition)| {
                    let vendor = crate::vendors::hooks(&key);
                    (key, RegisteredAgent { definition, vendor })
                })
                .collect(),
        ))
    }

    pub fn get(&self, key: &str) -> Option<&AcpAgentDefinition> {
        self.0.get(key).map(|agent| &agent.definition)
    }

    pub(crate) fn registered(&self, key: &str) -> Option<&RegisteredAgent> {
        self.0.get(key)
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }
}

// Keep public definition literals usable by callers that supply their own launch.
#[derive(Clone)]
pub(crate) struct RegisteredAgent {
    pub definition: AcpAgentDefinition,
    pub vendor: &'static crate::vendor::VendorHooks,
}

impl std::ops::Deref for RegisteredAgent {
    type Target = AcpAgentDefinition;
    fn deref(&self) -> &Self::Target {
        &self.definition
    }
}
