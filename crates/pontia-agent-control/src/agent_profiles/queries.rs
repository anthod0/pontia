use super::{
    AgentProfileService, AgentProfileView, ResolvedAgentProfile,
    validation::validate_new_profile_id,
};
use pontia_core::Result;
use pontia_storage_sqlite::repositories::{
    agent_clients::SqliteAgentClientRepository, agent_profiles::SqliteAgentProfileRepository,
};
use std::collections::{BTreeMap, BTreeSet};

impl AgentProfileService {
    pub async fn list(&self) -> Result<Vec<AgentProfileView>> {
        Ok(SqliteAgentProfileRepository::new(self.pool.clone())
            .list()
            .await?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub async fn get(&self, id: &str) -> Result<Option<AgentProfileView>> {
        Ok(SqliteAgentProfileRepository::new(self.pool.clone())
            .get(id)
            .await?
            .map(Into::into))
    }

    async fn builtins(&self) -> Result<BTreeMap<String, ResolvedAgentProfile>> {
        let mut profiles = BTreeMap::new();
        let mut duplicate_ids = BTreeSet::new();
        for row in SqliteAgentClientRepository::new(self.pool.clone())
            .list()
            .await?
            .into_iter()
            .filter(|row| row.enabled)
        {
            let Some(configuration) = self
                .clients
                .get(&row.client_type)
                .and_then(|entry| entry.configuration.as_ref())
            else {
                continue;
            };
            if !configuration
                .keys()
                .iter()
                .any(|key| key == &row.client_key)
            {
                continue;
            }
            let effective = configuration.resolve(&row.client_key)?;
            let (name, profile_id) = configuration.presentation(&row.client_key, &effective);
            if let Err(error) = validate_new_profile_id(&profile_id) {
                tracing::warn!(
                    %error,
                    client_type = %row.client_type,
                    client_key = %row.client_key,
                    %profile_id,
                    "Skipping built-in agent profile with invalid ID"
                );
                continue;
            }
            if duplicate_ids.contains(&profile_id) {
                continue;
            }
            let profile = ResolvedAgentProfile {
                profile_id: profile_id.clone(),
                description: Some(format!("Default {name} configuration")),
                name,
                client_type: Some(row.client_type.clone()),
                client_key: Some(row.client_key.clone()),
                model: None,
                reasoning_effort: None,
                use_yolo: false,
                system_prompt: None,
                builtin: true,
                updated_at: None,
            };
            if profiles.insert(profile_id.clone(), profile).is_some() {
                profiles.remove(&profile_id);
                duplicate_ids.insert(profile_id.clone());
                tracing::warn!(
                    %profile_id,
                    "Skipping duplicate built-in agent profile ID"
                );
            }
        }
        Ok(profiles)
    }

    pub async fn resolve(&self, id: &str) -> Result<Option<ResolvedAgentProfile>> {
        if let Some(profile) = self.get(id).await? {
            return Ok(Some(profile.into()));
        }
        Ok(self.builtins().await?.remove(id))
    }

    pub async fn list_resolved(&self) -> Result<Vec<ResolvedAgentProfile>> {
        let mut profiles = self.builtins().await?;
        for profile in self.list().await? {
            profiles.insert(profile.profile_id.clone(), profile.into());
        }
        Ok(profiles.into_values().collect())
    }

    pub async fn is_builtin(&self, id: &str) -> Result<bool> {
        if self.get(id).await?.is_some() {
            return Ok(false);
        }
        Ok(self.builtins().await?.contains_key(id))
    }
}
