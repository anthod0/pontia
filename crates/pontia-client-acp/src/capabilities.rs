use agent_client_protocol::{
    schema::ProtocolVersion,
    v1::schema::{
        ClientCapabilities, ClientSessionCapabilities, CompactionCapabilities, InitializeRequest,
        InitializeResponse,
    },
};
use pontia_core::{Error, Result, client_capabilities::AgentClientCapabilities};

use crate::{ACP_MAX_CAPABILITIES, agents::RegisteredAgent};

pub(crate) struct AgentBounds {
    pub id: String,
    pub capabilities: AgentClientCapabilities,
    pub compaction: Option<crate::CompactionProtocol>,
    pub vendor: &'static crate::vendor::VendorHooks,
    pub interjection: Option<&'static crate::InterjectionProtocol>,
}

impl AgentBounds {
    pub fn compaction_hooks(&self) -> Option<&'static crate::vendor::Compaction> {
        self.compaction.map(|p| p.hooks())
    }

    pub fn checkpoint(&self) -> Option<&'static crate::vendor::ReplayCheckpoint> {
        self.compaction_hooks()?.replay.as_ref()
    }

    pub fn separator(&self, update: &serde_json::Value, replay: bool) -> bool {
        self.compaction_hooks()
            .and_then(|c| c.separator)
            .is_some_and(|parse| parse(update, replay))
    }

    pub fn compaction_events(&self) -> bool {
        self.capabilities.compaction_events
    }

    pub fn initialize_request(&self) -> InitializeRequest {
        let capabilities = if self.compaction_events() {
            ClientCapabilities::new()
                .session(ClientSessionCapabilities::new().compaction(CompactionCapabilities::new()))
        } else {
            ClientCapabilities::new()
        };
        InitializeRequest::new(ProtocolVersion::V1).client_capabilities(capabilities)
    }

    pub fn of(agent_id: &str, definition: &RegisteredAgent) -> Self {
        let mut caps = definition.capabilities.intersection(&ACP_MAX_CAPABILITIES);
        let compaction = definition.compaction;
        if compaction.is_none() {
            caps.manual_compaction = false;
            caps.compaction_events = false;
            caps.compaction_history = false;
        }
        Self {
            id: agent_id.to_owned(),
            compaction,
            capabilities: caps,
            vendor: definition.vendor,
            interjection: definition.interjection,
        }
    }
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Negotiated {
    pub mcp_http: bool,
    pub mcp_sse: bool,
    pub steer: bool,
    pub vendor_steer: bool,
    pub interject: bool,
    pub compact_command: bool,
    pub deferred_models: bool,
}

impl Negotiated {
    pub fn from_initialize(response: &InitializeResponse, bounds: &AgentBounds) -> Result<Self> {
        let caps = &response.agent_capabilities;
        let mut missing = Vec::new();
        if !caps.load_session {
            missing.push("loadSession");
        }
        if caps.session_capabilities.close.is_none() {
            missing.push("sessionCapabilities.close");
        }
        if !missing.is_empty() {
            return Err(Error::Unsupported(format!(
                "ACP peer missing required capabilities: {}",
                missing.join(", ")
            )));
        }
        Ok(Self {
            mcp_http: caps.mcp_capabilities.http,
            mcp_sse: caps.mcp_capabilities.sse,
            vendor_steer: false,
            deferred_models: crate::models::deferred_options(caps),
            compact_command: bounds
                .compaction
                .is_some_and(|p| (p.hooks().supported)(response)),
            interject: bounds.interjection.is_some()
                && response
                    .meta
                    .as_ref()
                    .and_then(|meta| meta.get("steering"))
                    .is_none(),
            steer: response
                .meta
                .as_ref()
                .and_then(|meta| meta.get("steering"))
                .is_some_and(|steering| steering["supported"] == true),
        })
    }
}

pub(crate) struct Live {
    pub current: bool,
    pub ready: bool,
    pub has_native: bool,
    pub has_reasoning_effort: bool,
    pub closing: bool,
    pub active: bool,
    pub replaying: bool,
    pub blocked: bool,
}

pub(crate) fn live(
    bounds: &AgentBounds,
    negotiated: Negotiated,
    state: Live,
) -> Option<AgentClientCapabilities> {
    (state.current && state.ready && state.has_native && !state.closing).then(|| {
        let mut caps = bounds.capabilities.clone();
        caps.steer &= negotiated.steer
            || negotiated.vendor_steer
            || negotiated.interject
            || bounds.vendor.prompt_steering.is_some();
        caps.interrupt &= state.active;
        caps.reasoning_effort_control &= state.has_reasoning_effort;
        caps.manual_compaction &=
            negotiated.compact_command && !state.active && !state.blocked && !state.replaying;
        caps.accept_task &= !state.replaying && !state.blocked;
        caps
    })
}

pub(crate) fn effective(
    snapshot: Option<&AgentClientCapabilities>,
    usage_observed: Option<&str>,
    implementation: &AgentClientCapabilities,
) -> AgentClientCapabilities {
    AgentClientCapabilities {
        context_usage: match usage_observed {
            Some("exact") => implementation.context_usage,
            Some("estimated") if implementation.context_usage != Default::default() => {
                pontia_core::client_capabilities::ContextUsageCapability::Estimated
            }
            _ => Default::default(),
        },
        ..snapshot
            .map(|caps| caps.intersection(implementation))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AcpAgents;
    use pontia_core::client_capabilities::ContextUsageCapability;
    use serde_json::json;

    fn idle() -> Live {
        Live {
            current: true,
            ready: true,
            has_native: true,
            has_reasoning_effort: false,
            closing: false,
            active: false,
            replaying: false,
            blocked: false,
        }
    }

    fn fixture_definition() -> RegisteredAgent {
        let mut definition = AcpAgents::builtin().get("antigravity").unwrap().clone();
        definition.capabilities = ACP_MAX_CAPABILITIES;
        RegisteredAgent {
            definition,
            vendor: crate::vendors::hooks("another"),
        }
    }

    #[test]
    fn reasoning_effort_control_requires_a_live_thought_level_selector() {
        let bounds = AgentBounds::of("another", &fixture_definition());
        assert!(
            !live(&bounds, Negotiated::default(), idle())
                .unwrap()
                .reasoning_effort_control
        );
        assert!(
            live(
                &bounds,
                Negotiated::default(),
                Live {
                    has_reasoning_effort: true,
                    ..idle()
                },
            )
            .unwrap()
            .reasoning_effort_control
        );
    }

    #[test]
    fn grok_live_capabilities_follow_the_protocol_and_session_state() {
        let agents = AcpAgents::builtin();
        let bounds = AgentBounds::of("grok", agents.registered("grok").unwrap());
        for state in [
            Live {
                current: false,
                ..idle()
            },
            Live {
                ready: false,
                ..idle()
            },
            Live {
                has_native: false,
                ..idle()
            },
            Live {
                closing: true,
                ..idle()
            },
        ] {
            assert!(live(&bounds, Negotiated::default(), state).is_none());
        }
        let expected = AgentClientCapabilities {
            accept_task: true,
            report_turn_started: true,
            report_turn_finished: true,
            timeline: true,
            compaction_events: true,
            compaction_history: true,
            stream_output: true,
            context_usage: ContextUsageCapability::Exact,
            ..Default::default()
        };
        assert_eq!(
            live(&bounds, Negotiated::default(), idle()).unwrap(),
            expected
        );
        let negotiated = Negotiated {
            steer: true,
            vendor_steer: false,
            compact_command: true,
            interject: false,
            ..Default::default()
        };
        assert!(live(&bounds, negotiated, idle()).unwrap().manual_compaction);
        let other = live(
            &AgentBounds::of("another", &fixture_definition()),
            negotiated,
            idle(),
        )
        .unwrap();
        assert!(!other.manual_compaction && !other.compaction_events && !other.compaction_history);
        for (state, timeline, accept_task) in [
            (
                Live {
                    blocked: true,
                    ..idle()
                },
                true,
                false,
            ),
            (
                Live {
                    replaying: true,
                    ..idle()
                },
                true,
                false,
            ),
        ] {
            let active = live(
                &bounds,
                negotiated,
                Live {
                    active: true,
                    ..state
                },
            )
            .unwrap();
            assert_eq!(
                active,
                AgentClientCapabilities {
                    steer: true,
                    interrupt: true,
                    compaction_history: timeline,
                    timeline,
                    accept_task,
                    ..expected.clone()
                }
            );
        }
        let mut agent = agents.registered("grok").unwrap().clone();
        agent.definition.capabilities.steer = false;
        assert!(
            !live(&AgentBounds::of("grok", &agent), negotiated, idle())
                .unwrap()
                .steer
        );
    }

    #[test]
    fn usage_requires_an_observation_even_when_the_peer_is_live() {
        let snapshot = AgentClientCapabilities {
            accept_task: true,
            ..Default::default()
        };
        for (live, accept_task) in [(None, false), (Some(&snapshot), true)] {
            for (observed, context_usage) in [
                (None, ContextUsageCapability::Unsupported),
                (Some("estimated"), ContextUsageCapability::Estimated),
                (Some("exact"), ContextUsageCapability::Exact),
            ] {
                assert_eq!(
                    effective(live, observed, &ACP_MAX_CAPABILITIES),
                    AgentClientCapabilities {
                        accept_task,
                        context_usage,
                        ..Default::default()
                    }
                );
            }
        }
    }

    #[test]
    fn kiro_uses_the_advertised_extension_to_enable_manual_compaction() {
        let agents = AcpAgents::builtin();
        let bounds = AgentBounds::of("kiro", agents.registered("kiro").unwrap());
        for (methods, available) in [(json!([]), false), (json!(["_kiro/session/compact"]), true)] {
            let response = serde_json::from_value(json!({"protocolVersion":1,
                "_meta":{"availableCommands":[{"name":"compact"}]},
                "agentCapabilities":{"loadSession":true,"sessionCapabilities":{"close":{}},
                    "_meta":{"kiro":{"extensionMethods":methods}}}
            }))
            .unwrap();
            let negotiated = Negotiated::from_initialize(&response, &bounds).unwrap();
            assert_eq!(
                live(&bounds, negotiated, idle()).unwrap().manual_compaction,
                available
            );
        }
    }

    #[test]
    fn initialize_requires_load_and_close_and_reads_steering() {
        let agents = AcpAgents::builtin();
        let plain = AgentBounds::of("other", &fixture_definition());
        let grok = AgentBounds::of("grok", agents.registered("grok").unwrap());
        for (caps, missing) in [
            (json!({"sessionCapabilities":{"close":{}}}), "loadSession"),
            (json!({"loadSession":true}), "sessionCapabilities.close"),
            (json!({}), "loadSession, sessionCapabilities.close"),
        ] {
            let response =
                serde_json::from_value(json!({"protocolVersion":1, "agentCapabilities":caps}))
                    .unwrap();
            assert!(matches!(Negotiated::from_initialize(&response, &plain),
                Err(Error::Unsupported(message)) if message == format!("ACP peer missing required capabilities: {missing}")));
        }
        for supported in [None, Some(false), Some(true)] {
            let mut value = json!({"protocolVersion":1,"agentCapabilities":{"loadSession":true,"sessionCapabilities":{"close":{}}}});
            if let Some(supported) = supported {
                value["_meta"] = json!({"steering":{"supported":supported}});
            }
            let response = serde_json::from_value(value).unwrap();
            assert_eq!(
                Negotiated::from_initialize(&response, &plain)
                    .unwrap()
                    .steer,
                supported == Some(true)
            );
            let builtin = Negotiated::from_initialize(&response, &grok).unwrap();
            assert_eq!(builtin.steer, supported == Some(true));
            assert_eq!(builtin.interject, supported.is_none());
        }
    }

    #[test]
    fn initialize_advertises_standard_compaction_only_for_supported_agents() {
        let agents = AcpAgents::builtin();
        for (agent, advertised) in [("grok", true), ("kiro", true), ("antigravity", false)] {
            let bounds = AgentBounds::of(agent, agents.registered(agent).unwrap());
            let request = serde_json::to_value(bounds.initialize_request()).unwrap();
            assert_eq!(
                request.pointer("/clientCapabilities/session/compaction"),
                advertised.then_some(&json!({}))
            );
            assert_eq!(bounds.capabilities.compaction_events, advertised);
        }
    }
}
