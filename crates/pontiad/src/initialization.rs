use pontia_config::AppConfig;
use pontia_core::error::Result;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};

use pontia_application::AppState;

pub async fn initialize(config: &AppConfig) -> Result<AppState> {
    let clients = pontia_clients::registration();
    config.prepare_home()?;
    let db = connect_sqlite(&config.database_url).await?;

    if config.run_migrations {
        run_migrations(&db).await?;
    }

    let state = AppState::builder(
        pontia_agent_control::AgentControl::builder(db.clone(), config.pontia_home.clone())
            .managed_private_root(config.pontia_home.join("bot"))
            .managed_private_root(config.pontia_home.join("workspace"))
            .clients(clients)
            .build(),
    )
    .external_api_token(config.external_api_token.clone())
    .workspace_browser(config.workspace_browser.clone())
    .file_picker(config.file_picker.clone())
    .build();
    state.control().interactions().recover_pending().await?;
    Ok(state)
}
