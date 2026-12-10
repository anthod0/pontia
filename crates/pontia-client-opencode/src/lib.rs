mod adoption;
pub mod api;
mod auth;
pub mod configuration;
mod events;
mod failure;
mod history;
mod ids;
pub mod install;
mod instructions;
mod interactions;
mod live_output;
mod models;
mod quota;
pub mod service;
mod session;
pub mod setup;
mod shared;
mod spec;
mod tool_use;

use pontia_agent_control::clients::ClientRegistration;
use std::sync::Arc;

pub use spec::{CAPABILITIES, SPEC};

pub fn registration() -> ClientRegistration {
    let health = service::ServiceHealth::default();
    registration_with_shared(Arc::new(shared::Shared::production(health)))
}

#[doc(hidden)]
pub fn registration_with_manager(manager: service::ServiceManager) -> ClientRegistration {
    let health = service::ServiceHealth::default();
    registration_with_shared(Arc::new(shared::Shared::with_manager(manager, health)))
}

fn registration_with_shared(shared: Arc<shared::Shared>) -> ClientRegistration {
    ClientRegistration {
        quota: Some(Arc::new(quota::OpenCodeQuota)),
        auth: Some(Arc::new(auth::OpenCodeAuth::new(shared.clone()))),
        configuration: Some(Arc::new(configuration::ManagedOpenCodeConfiguration::new(
            shared.clone(),
        ))),
        interactions: Some(Arc::new(interactions::OpenCodeInteractions::new(
            shared.clone(),
        ))),
        events: None,
        service: Some(Arc::new(service::OpenCodeBackgroundService::new(
            shared.clone(),
        ))),
        instructions: Some(Arc::new(instructions::Policy)),
        session: Some(Arc::new(session::OpenCodeSession::new(shared))),
        prepare_on_input: true,
        spec: &SPEC,
        data: Some(Arc::new(history::OpenCodeData)),
    }
}
