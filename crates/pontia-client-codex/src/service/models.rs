use std::collections::HashSet;

use crate::runtime::{CodexRuntime, protocol::Connection};
use pontia_core::{Error, Result, domain::EventType};
use serde_json::{Value, json};

use super::{CodexService, string};
use pontia_agent_control::agent_clients::AgentClientModels;
use pontia_agent_control::sessions::{ReasoningEffortOption, SessionModel};

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct NativeEffortOption {
    reasoning_effort: String,
    description: String,
}

impl CodexService {
    pub(crate) async fn available_models(
        context: pontia_agent_control::client_contract::ModelContext<'_>,
    ) -> Result<AgentClientModels> {
        let runtime = CodexRuntime::ensure_in(&context.detection_context()).await?;
        let connection = runtime.connection().await?;
        let mut models = list_models(&connection).await?;
        let configuration = connection
            .call(
                "config/read",
                json!({"cwd":context.cwd(),"includeLayers":false}),
            )
            .await?;
        let configured: Option<String> =
            serde_json::from_value(configuration["config"]["model"].clone())?;
        if configured.is_some() {
            models.default_model = configured;
        }
        runtime.current_guard().await?;
        Ok(models)
    }

    pub(super) async fn model_fact(&self, session: &str, settings: &Value) -> Result<()> {
        let model = string(settings, "model")?;
        self.event_ingest
            .report_client_fact(
                session,
                None,
                EventType::SessionModelUpdated,
                json!({"model":model}),
            )
            .await?;
        if let Some(effort) = settings
            .get("effort")
            .or_else(|| settings.get("reasoningEffort"))
        {
            self.event_ingest
                .report_client_fact(
                    session,
                    None,
                    EventType::SessionReasoningEffortUpdated,
                    json!({"reasoning_effort":effort}),
                )
                .await?;
        }
        Ok(())
    }

    pub(super) async fn model_snapshot(
        &self,
        session: &str,
        runtime: &CodexRuntime,
        settings: &Value,
    ) -> Result<()> {
        runtime.current_guard().await?;
        self.model_fact(session, settings).await
    }
}

async fn list_models(connection: &Connection) -> Result<AgentClientModels> {
    let mut models = Vec::new();
    let mut default_model = None;
    let mut cursor = Value::Null;
    let mut seen = HashSet::new();
    loop {
        let response = connection
            .call(
                "model/list",
                json!({"limit":100,"cursor":cursor,"includeHidden":false}),
            )
            .await?;
        let page = response["data"]
            .as_array()
            .ok_or_else(|| Error::Domain("Codex model/list has no data".into()))?;
        for model in page {
            if model["hidden"] == true {
                continue;
            }
            if model["isDefault"] == true {
                default_model = Some(string(model, "model")?.into());
            }
            let efforts: Vec<NativeEffortOption> =
                serde_json::from_value(model["supportedReasoningEfforts"].clone())?;
            models.push(SessionModel {
                reasoning_efforts: efforts
                    .into_iter()
                    .map(|option| ReasoningEffortOption {
                        name: option.reasoning_effort.clone(),
                        id: option.reasoning_effort,
                        description: option.description,
                    })
                    .collect(),
                default_reasoning_effort: serde_json::from_value(
                    model["defaultReasoningEffort"].clone(),
                )?,
                id: string(model, "model")?.into(),
                name: string(model, "displayName")?.into(),
                description: model["description"].as_str().unwrap_or_default().into(),
            });
        }
        cursor = response["nextCursor"].clone();
        if cursor.is_null() {
            break;
        }
        if !cursor.is_string() || !seen.insert(cursor.to_string()) {
            return Err(Error::Domain("Invalid Codex model list cursor".into()));
        }
    }
    Ok(AgentClientModels {
        models,
        default_model,
    })
}

#[cfg(test)]
mod tests;
