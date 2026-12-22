use super::CodexService;
use crate::instructions::CodexInstructions;
use pontia_core::{Result, SessionMode};
use serde_json::{Value, json};

pub(crate) fn approval_policy(mode: SessionMode) -> Option<&'static str> {
    Some(match mode {
        SessionMode::Bot => "untrusted",
        SessionMode::Memory | SessionMode::Yolo => "never",
        SessionMode::Default => return None,
    })
}

pub(crate) fn apply_thread_mode(mode: SessionMode, params: &mut Value) {
    let Some(policy) = approval_policy(mode) else {
        return;
    };
    params["approvalPolicy"] = json!(policy);
    params["sandbox"] = json!("danger-full-access");
}

pub(crate) fn apply_bot_turn_mode(params: &mut Value) {
    params["approvalPolicy"] = json!("untrusted");
    params["sandboxPolicy"] = json!({"type":"dangerFullAccess"});
}

impl CodexService {
    pub(super) fn instructions(&self) -> CodexInstructions {
        CodexInstructions::new(self.store.clone())
    }

    pub(super) async fn resume_params(
        &self,
        session: &str,
        thread: &str,
        connection: &crate::runtime::protocol::Connection,
    ) -> Result<Value> {
        self.instructions()
            .configured_codex_binding(session)
            .await?;
        let binding = self.binding(session).await?;
        let mode = self.queries().session_mode(session).await?;
        let config = self
            .session_config(session, connection, &binding.launch_cwd, mode)
            .await?;
        let mut params = json!({"threadId":thread,"excludeTurns":true,"config":config});
        if mode == SessionMode::Bot {
            params["cwd"] = json!(binding.launch_cwd);
            apply_thread_mode(mode, &mut params);
        }
        Ok(params)
    }
}

pub(super) fn append_instructions(existing: Option<&str>, prompt: &str) -> String {
    match existing {
        Some(existing) if existing == prompt || existing.ends_with(&format!("\n\n{prompt}")) => {
            existing.into()
        }
        Some(existing) if !existing.is_empty() => format!("{existing}\n\n{prompt}"),
        _ => prompt.into(),
    }
}
