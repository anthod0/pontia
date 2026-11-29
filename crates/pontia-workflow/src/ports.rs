use std::future::Future;

use pontia_agent_control::{AgentControl, CreateSessionRequest};

use crate::{Error, Result};

pub struct ProfileSessionConfig {
    pub mode: pontia_core::SessionMode,
    pub client_type: String,
    pub model: Option<String>,
    pub reasoning_effort: Option<String>,
    pub metadata: serde_json::Value,
    pub system_instructions: Option<String>,
}

pub trait SessionCreator {
    fn resolve_profile(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<ProfileSessionConfig>> + Send;

    fn create_session(
        &self,
        request: CreateSessionRequest,
    ) -> impl Future<Output = Result<String>> + Send;
}

impl SessionCreator for AgentControl {
    async fn resolve_profile(&self, id: &str) -> Result<ProfileSessionConfig> {
        let profiles = self.agent_profiles();
        let profile = profiles.resolve_launch(id).await?;
        let (Some(client_type), Some(key)) = (profile.client_type, profile.client_key) else {
            return Err(Error::InvalidDefinition(format!(
                "Agent Profile {id} must specify a Client"
            )));
        };
        let metadata = self
            .clients()
            .creation_metadata(&self.db(), &client_type, &key)
            .await?;
        Ok(ProfileSessionConfig {
            mode: profile.mode,
            client_type,
            model: profile.model,
            reasoning_effort: profile.reasoning_effort,
            metadata,
            system_instructions: profile.system_prompt,
        })
    }

    async fn create_session(&self, request: CreateSessionRequest) -> Result<String> {
        let outcome = self.session_commands().create_session(request).await?;
        Ok(outcome.session.session_id)
    }
}
