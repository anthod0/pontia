use std::path::Path;

use super::{RuntimeStartRequest, RuntimeStartResult, in_process};
use pontia_core::error::Result;

#[derive(Debug, Clone, Default)]
pub struct GenericRuntimeManager;

impl GenericRuntimeManager {
    pub fn start_in_process(
        &self,
        root: &Path,
        request: RuntimeStartRequest,
        capabilities: pontia_core::client_capabilities::AgentClientCapabilities,
        count: i64,
    ) -> Result<RuntimeStartResult> {
        in_process::start_session(root, request, capabilities, count)
    }

    pub fn terminate_session(&self, runtime_handle: &str) -> Result<()> {
        in_process::terminate_session(runtime_handle);
        Ok(())
    }

    pub fn is_alive(&self, runtime_handle: &str) -> bool {
        in_process::is_alive(runtime_handle)
    }

    pub fn reset_in_process_registry() {
        in_process::reset_registry();
    }
}
