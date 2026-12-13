use crate::AcpLaunch;
use crate::models::settings::home;
use pontia_agent_control::agent_clients::AgentClientModels;
use pontia_agent_control::{client_contract::model_settings, sessions::SessionModel};
use pontia_core::Result;
use std::path::Path;

pub(crate) fn resolve_label(catalog: &mut AgentClientModels) {
    if let Some(value) = &catalog.default_model
        && let Some(model) = catalog.models.iter().find(|model| model.name == *value)
    {
        catalog.default_model = Some(model.id.clone());
    }
}

pub(crate) async fn write(
    launch: &AcpLaunch,
    model: &SessionModel,
    _effort: Option<&str>,
    _cwd: &Path,
) -> Result<()> {
    model_settings::write_json(
        &home(launch)?.join(".gemini/antigravity-cli/settings.json"),
        &model.name,
    )
}
