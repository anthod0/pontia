use crate::shared::Shared;
use pontia_agent_control::client_contract::ModelContext;
use pontia_agent_control::{
    agent_clients::AgentClientModels,
    sessions::{ReasoningEffortOption, SessionModel},
};
use pontia_core::{Error, Result};
use serde_json::Value;
use std::{collections::HashSet, path::Path, sync::Arc};

pub(crate) fn settings_path(context: ModelContext<'_>) -> Result<std::path::PathBuf> {
    let dir = context
        .vars
        .get("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            context
                .vars
                .get("HOME")
                .map(|home| Path::new(home).join(".config"))
        })
        .ok_or_else(|| Error::Domain("Cannot locate OpenCode settings".into()))?
        .join("opencode");
    let jsonc = dir.join("opencode.jsonc");
    Ok(if jsonc.try_exists()? {
        jsonc
    } else {
        dir.join("opencode.json")
    })
}

pub async fn list(shared: &Arc<Shared>, context: ModelContext<'_>) -> Result<AgentClientModels> {
    let directory = context
        .cwd()
        .to_str()
        .ok_or_else(|| Error::Domain("OpenCode model directory is not UTF-8".into()))?;
    let service = shared
        .settings_manager(&context.detection_context())?
        .running()
        .await?;
    let models = service.client.models(directory).await?;
    let default = service.client.default_model(directory).await?;
    let integrations = service
        .client
        .integrations(directory)
        .await?
        .into_iter()
        .filter(|integration| {
            integration["connections"]
                .as_array()
                .is_some_and(|connections| !connections.is_empty())
        })
        .filter_map(|integration| integration["id"].as_str().map(str::to_owned))
        .collect::<HashSet<_>>();
    let connected = service
        .client
        .providers(directory)
        .await?
        .into_iter()
        .filter_map(|provider| provider["id"].as_str().map(str::to_owned))
        .filter(|provider| integrations.contains(provider))
        .collect::<HashSet<_>>();

    let mut catalog = Vec::new();
    let mut limits = shared.model_limits.lock().await;
    limits.retain(|(location, _), _| location != directory);
    for model in models {
        let provider = string(&model, "providerID")?;
        if model["enabled"] != true || !connected.contains(provider) {
            continue;
        }
        let id = string(&model, "id")?;
        let model_id = format!("{provider}/{id}");
        if let Some(context) = model["limit"]["context"]
            .as_u64()
            .filter(|limit| *limit > 0)
        {
            limits.insert((directory.into(), model_id.clone()), context);
        }
        let variants = model["variants"]
            .as_array()
            .ok_or_else(|| Error::Domain(format!("OpenCode model {model_id} has no variants")))?;
        catalog.push(SessionModel {
            reasoning_efforts: variants
                .iter()
                .map(|variant| {
                    let id = string(variant, "id")?.to_owned();
                    Ok(ReasoningEffortOption {
                        name: id.clone(),
                        id,
                        description: String::new(),
                    })
                })
                .collect::<Result<Vec<_>>>()?,
            default_reasoning_effort: None,
            id: model_id,
            name: string(&model, "name")?.into(),
            description: String::new(),
        });
    }
    drop(limits);

    let default_model =
        pontia_agent_control::client_contract::model_settings::read_json(&settings_path(context)?)?
            .or_else(|| model_ref(&default))
            .filter(|model| catalog.iter().any(|item| item.id == *model));
    Ok(AgentClientModels {
        models: catalog,
        default_model,
    })
}

pub async fn context_limit(
    shared: &Arc<Shared>,
    client: &crate::api::Client,
    native: &str,
    model: &str,
) -> Result<Option<u64>> {
    let Some(session) = client.session(native).await? else {
        return Ok(None);
    };
    let Some(directory) = session["location"]["directory"].as_str() else {
        return Ok(None);
    };
    if let Some(limit) = shared
        .model_limits
        .lock()
        .await
        .get(&(directory.into(), model.into()))
        .copied()
    {
        return Ok(Some(limit));
    }
    for item in client.models(directory).await? {
        let Some(reference) = model_ref(&item) else {
            continue;
        };
        let Some(limit) = item["limit"]["context"].as_u64().filter(|limit| *limit > 0) else {
            continue;
        };
        shared
            .model_limits
            .lock()
            .await
            .insert((directory.into(), reference.clone()), limit);
        if reference == model {
            return Ok(Some(limit));
        }
    }
    Ok(None)
}

pub fn model_ref(value: &Value) -> Option<String> {
    Some(format!(
        "{}/{}",
        value["providerID"].as_str()?,
        value["id"].as_str()?
    ))
}

fn string<'a>(value: &'a Value, field: &str) -> Result<&'a str> {
    value[field]
        .as_str()
        .ok_or_else(|| Error::Domain(format!("OpenCode model has no {field}")))
}
