use pontia_agent_control::client_contract::{ClientInstructions, InstructionsBindingInput};
use pontia_core::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Binding {
    pub system_prompt: Option<String>,
}

pub struct Policy;

impl ClientInstructions for Policy {
    fn inject_standalone_session_instructions(&self) -> bool {
        true
    }

    fn bind(&self, input: &InstructionsBindingInput<'_>) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(Binding {
            system_prompt: input.system_prompt.map(str::to_owned),
        })?)
    }
}
