pub mod conversation;
mod delivery;
pub use delivery::BotInputDelivery;
pub mod dreaming;
pub mod handoff;
pub mod helpers;
pub mod identity;
pub mod memory;
pub mod messages;
mod quote;
pub mod records;
pub mod session_messages;
mod session_reference;
pub mod system_notices;
pub mod workspaces;

fn session_commands(
    control: &pontia_agent_control::AgentControl,
) -> pontia_agent_control::SessionCommandService {
    control
        .session_commands()
        .with_origin(pontia_agent_control::CommandOrigin::application("bot"))
}
