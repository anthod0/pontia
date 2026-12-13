use crate::{AcpAgentDefinition, AcpAgents, AcpLaunch};
use pontia_agent_control::client_contract::{
    ClientConfiguration, ClientOperation, DetectionContext, model_settings,
};
use pontia_core::{Error, Result};
use serde_json::{Value, json};
use std::path::Path;

pub struct AcpConfiguration {
    pub(crate) agents: AcpAgents,
}

impl AcpConfiguration {
    pub fn new(agents: AcpAgents) -> Self {
        Self { agents }
    }

    pub(crate) fn definition(&self, key: &str) -> Result<&crate::agents::RegisteredAgent> {
        self.agents
            .registered(key)
            .ok_or_else(|| Error::Domain(format!("Unknown ACP Agent: {key}")))
    }
}

fn effective_config(agent: &AcpAgentDefinition) -> Value {
    json!({
        "name": agent.name,
        "command": agent.launch.command,
        "args": agent.launch.args,
        "env": agent.launch.env,
    })
}

impl ClientConfiguration for AcpConfiguration {
    fn trust_directory<'a>(&'a self, key: &'a str, directory: &'a Path) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            if let Some(agent) = self.agents.registered(key)
                && let Some(trust) = agent.vendor.trust_directory
            {
                let launch = crate::peer::resolve_command(&agent.launch, directory)?;
                trust(&launch, directory).await?;
            }
            Ok(())
        })
    }

    fn supports_mode(&self, key: &str, mode: pontia_core::SessionMode) -> bool {
        self.agents
            .registered(key)
            .is_some_and(|agent| crate::restrictions::SessionPolicy::resolve(agent, mode).is_ok())
    }

    fn supports_startup_model(&self) -> bool {
        true
    }

    fn supports_startup_reasoning_effort(&self) -> bool {
        true
    }

    fn native_efforts<'a>(
        &'a self,
        key: &'a str,
        models: &'a [pontia_agent_control::sessions::SessionModel],
        directory: &'a std::path::Path,
    ) -> ClientOperation<'a, model_settings::NativeEfforts> {
        Box::pin(async move {
            let agent = self.definition(key)?;
            crate::models::settings::read(agent.vendor, &agent.launch, models, directory).await
        })
    }

    fn set_default_model<'a>(
        &'a self,
        key: &'a str,
        model: &'a pontia_agent_control::sessions::SessionModel,
        effort: Option<&'a str>,
        home: &'a std::path::Path,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let agent = self.definition(key)?;
            crate::models::settings::write(agent.vendor, &agent.launch, model, effort, home).await
        })
    }

    fn list_models<'a>(
        &'a self,
        effective: &'a Value,
        directory: &'a std::path::Path,
    ) -> pontia_agent_control::client_contract::ClientOperation<
        'a,
        pontia_agent_control::agent_clients::AgentClientModels,
    > {
        Box::pin(async move {
            let launch: AcpLaunch = serde_json::from_value(effective.clone())?;
            let cwd = std::path::absolute(directory)?;
            let config = crate::peer::resolve_command(&launch, &cwd)?;
            crate::models::probe::list(&config, &cwd).await
        })
    }

    fn probe_version<'a>(
        &'a self,
        key: &'a str,
        context: &'a DetectionContext<'_>,
    ) -> ClientOperation<'a, Option<String>> {
        Box::pin(async move {
            let Some(agent) = self.agents.registered(key) else {
                return Ok(None);
            };
            let Some(prefix) = agent.vendor.version_prefix else {
                return Ok(None);
            };
            let launch = &agent.launch;
            let mut vars = context.vars.clone();
            vars.extend(launch.env.clone());
            let context = DetectionContext {
                vars: &vars,
                pontia_home: context.pontia_home,
            };
            let Ok(Some(path)) = context
                .executable_with_path(&launch.command, launch.env.get("PATH").map(String::as_str))
            else {
                return Ok(None);
            };
            Ok(context.cli_version(&path, prefix).await)
        })
    }

    fn detect(
        &self,
        effective: &Value,
        context: &pontia_agent_control::client_contract::DetectionContext<'_>,
    ) -> pontia_agent_control::client_contract::ClientDetection {
        use pontia_agent_control::client_contract::ClientDetection;
        let config: AcpLaunch = match serde_json::from_value(effective.clone()) {
            Ok(config) => config,
            Err(error) => return ClientDetection::unknown(error.to_string()),
        };
        context.command_with_path(&config.command, config.env.get("PATH").map(String::as_str))
    }

    fn keys(&self) -> Vec<String> {
        self.agents.ids().map(str::to_owned).collect()
    }

    fn presentation(&self, key: &str, _effective: &Value) -> (String, String) {
        (
            self.agents
                .get(key)
                .map_or_else(|| key.to_owned(), |agent| agent.name.clone()),
            key.into(),
        )
    }

    fn key(&self, metadata: &Value) -> Result<String> {
        let key = metadata["acp_agent_id"]
            .as_str()
            .ok_or_else(|| Error::Domain("metadata.acp_agent_id must be a string".into()))?;
        self.definition(key)?;
        Ok(key.into())
    }

    fn resolve(&self, key: &str) -> Result<Value> {
        self.definition(key).map(|agent| effective_config(agent))
    }
}
