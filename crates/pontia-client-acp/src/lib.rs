mod adapter;
mod agents;
mod auth;
mod capabilities;
mod compaction;
pub mod configuration;
mod connection;
mod failure;
mod history;
pub mod identity;
pub mod install;
mod instructions;
mod interactions;
mod live_output;
mod models;
mod observations;
mod peer;
mod quota;
pub mod relay;
mod restrictions;
mod spec;
mod stdio;
mod steering;
mod tool_use;
mod transport;
mod vendor;
mod vendors;

pub use adapter::{registration, registration_with_relay};
pub use agents::{AcpAgentDefinition, AcpAgents, AcpLaunch, InterjectionProtocol};
pub use restrictions::AgentProfile;
pub use spec::{ACP_MAX_CAPABILITIES, SPEC};
pub use vendors::CompactionProtocol;
pub use vendors::RestrictedExecution;

#[cfg(test)]
#[path = "../test-support/executable.rs"]
mod test_executable;
