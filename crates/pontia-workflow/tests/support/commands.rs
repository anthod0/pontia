use pontia_agent_control::{
    AgentControl, SessionCommandService, client_contract::test_registration,
    clients::ClientRegistry,
};
use std::path::Path;

pub fn commands(pool: &sqlx::SqlitePool, root: &Path) -> SessionCommandService {
    let mut clients = ClientRegistry::default();
    clients.register(test_registration());
    AgentControl::builder(pool.clone(), root.to_path_buf())
        .clients(clients)
        .build()
        .session_commands()
}
