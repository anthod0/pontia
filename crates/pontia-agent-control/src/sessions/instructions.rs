use crate::{client_contract::InstructionsBindingInput, clients::ClientRegistry};
use pontia_core::{Error, Result};
use serde_json::Value;
use sqlx::SqlitePool;
use std::path::Path;

pub fn device_secrets_instruction(pontia_home: &Path) -> String {
    format!(
        "Device secrets are stored in `{}`, with each file containing the secret text; pass their paths to tools instead of directly reading their contents.",
        pontia_home.join("secrets").display()
    )
}

pub fn standalone_session_instructions(pontia_home: &Path) -> String {
    format!(
        "{}\n\n{}",
        include_str!("standalone_session_instructions.md").trim(),
        device_secrets_instruction(pontia_home)
    )
}

pub fn validate_static_instructions(system: Option<&str>) -> Result<()> {
    if system.is_some_and(|text| text.trim().is_empty()) {
        return Err(Error::Domain("system_instructions cannot be empty".into()));
    }
    Ok(())
}

#[derive(Clone)]
pub struct SessionInstructionsService {
    pool: SqlitePool,
    clients: ClientRegistry,
}

impl SessionInstructionsService {
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            clients: Default::default(),
        }
    }

    pub fn with_clients(mut self, clients: ClientRegistry) -> Self {
        self.clients = clients;
        self
    }

    pub fn resolve(
        &self,
        client_type: &str,
        system_instructions: Option<&str>,
        standalone_home: Option<&Path>,
    ) -> Result<Option<Value>> {
        validate_static_instructions(system_instructions)?;
        let Some(policy) = self
            .clients
            .get(client_type)
            .and_then(|client| client.instructions.as_ref())
        else {
            if system_instructions.is_some() {
                return Err(Error::Unsupported(
                    "Client cannot inject system instructions".into(),
                ));
            }
            return Ok(None);
        };
        let standalone = standalone_home
            .filter(|_| policy.inject_standalone_session_instructions())
            .map(standalone_session_instructions);
        let parts = [standalone.as_deref(), system_instructions]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        if parts.is_empty() {
            return Ok(None);
        }
        let system_prompt = parts.join("\n\n");
        policy.validate_instructions(Some(&system_prompt))?;
        policy
            .bind(&InstructionsBindingInput {
                system_prompt: Some(&system_prompt),
                instructions_required: system_instructions.is_some(),
            })
            .map(Some)
    }

    pub async fn session_instructions(&self, session: &str) -> Result<Option<Value>> {
        let snapshot: Option<String> = sqlx::query_scalar(
            "SELECT json_extract(payload,'$.session_instructions') FROM events WHERE session_id=? AND event_type='session.created'",
        ).bind(session).fetch_optional(&self.pool).await?.flatten();
        snapshot
            .map(|value| serde_json::from_str(&value).map_err(Into::into))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_prompt_uses_runtime_home() {
        let prompt = standalone_session_instructions(Path::new("/custom home"));
        assert!(prompt.ends_with(
            "Device secrets are stored in `/custom home/secrets`, with each file containing the secret text; pass their paths to tools instead of directly reading their contents."
        ));
    }

    #[test]
    fn instructions_allow_literal_braces_and_reject_blank_text() {
        for system in [None, Some("{{"), Some("}}"), Some("{{name}}")] {
            validate_static_instructions(system).unwrap();
        }
        for system in ["", " \n"] {
            assert!(matches!(
                validate_static_instructions(Some(system)),
                Err(Error::Domain(_))
            ));
        }
    }
}
