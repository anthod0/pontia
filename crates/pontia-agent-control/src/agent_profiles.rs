use sqlx::SqlitePool;

mod commands;
mod launch;
mod models;
mod queries;
mod rows;
mod validation;

pub use models::{
    AgentProfileView, LaunchableAgentProfile, ProfileLaunchConfig, ResolvedAgentProfile,
    UpsertAgentProfileRequest,
};

#[derive(Clone)]
pub struct AgentProfileService {
    changes: crate::ControlChanges,
    clients: crate::clients::ClientRegistry,
    pool: SqlitePool,
    home: std::path::PathBuf,
}

impl AgentProfileService {
    pub fn new(
        pool: SqlitePool,
        clients: crate::clients::ClientRegistry,
        changes: crate::ControlChanges,
        home: &std::path::Path,
    ) -> Self {
        Self {
            pool,
            clients,
            changes,
            home: home.to_owned(),
        }
    }
}
