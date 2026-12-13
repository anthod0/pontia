use agent_client_protocol::v1::schema::Meta;
use pontia_agent_control::client_contract::{ClientInstructions, InstructionsBindingInput};
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) struct InstructionsPolicy;

impl ClientInstructions for InstructionsPolicy {
    fn inject_standalone_session_instructions(&self) -> bool {
        true
    }

    fn bind(&self, input: &InstructionsBindingInput<'_>) -> Result<Value> {
        Ok(serde_json::to_value(Instructions {
            system_prompt: input.system_prompt.map(str::to_owned),
            required: input.instructions_required,
        })?)
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Instructions {
    pub system_prompt: Option<String>,
    pub required: bool,
}

pub(crate) fn prompt_prefix(text: &str) -> String {
    format!("Session instructions:\n{text}\n\nUser request:\n")
}

pub(crate) fn creation_meta_key<'a>(
    capabilities: Option<&Meta>,
    configured: Option<&'a str>,
) -> Option<&'a str> {
    crate::vendors::BUILTINS
        .iter()
        .filter_map(|v| v.hooks.prompt_meta)
        .find(|recipe| capabilities.is_some_and(recipe.supported))
        .map(|r| r.key)
        .or(configured)
}
pub(crate) fn load_prompt(key: &str) -> Option<&'static crate::vendor::PromptMeta> {
    crate::vendors::BUILTINS
        .iter()
        .filter_map(|v| v.hooks.prompt_meta)
        .find(|recipe| recipe.key == key)
}
pub(crate) fn prompt_meta(key: &str, text: String) -> Meta {
    match load_prompt(key) {
        Some(recipe) => (recipe.encode)(text),
        None => Meta::from_iter([(key.into(), Value::String(text))]),
    }
}

pub(crate) async fn bound_prompt(
    store: &pontia_agent_control::ClientControlStore,
    session: &str,
) -> Result<String> {
    store
        .instructions()
        .session_instructions(session)
        .await?
        .map(serde_json::from_value::<Instructions>)
        .transpose()?
        .and_then(|instructions| instructions.system_prompt)
        .ok_or_else(|| Error::StateConflict("ACP Session is missing its bound instructions".into()))
}

pub(crate) async fn restore_load_meta(
    meta: &mut Meta,
    binding: &Value,
    store: &pontia_agent_control::ClientControlStore,
    session: &str,
) -> Result<()> {
    if let Some(recipe) = binding["new_session_instructions_meta_key"]
        .as_str()
        .and_then(load_prompt)
    {
        meta.extend((recipe.encode)(bound_prompt(store, session).await?));
    }
    Ok(())
}

/// Replay can split a prompt across arbitrary chunks. Strip the wire prefix only
/// after the user chunks have been joined so Pontia's user-text cursors stay stable.
pub(crate) fn strip_replayed_prefixes(messages: &mut [crate::history::Message], prefix: &str) {
    let mut first = true;
    for message in messages {
        match message.role {
            "context_compaction" => first = true,
            "user" if first => {
                if message.text.starts_with(prefix) {
                    message.text.drain(..prefix.len());
                }
                first = false;
            }
            _ => {}
        }
    }
}
