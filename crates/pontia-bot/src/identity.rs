use std::{future::Future, pin::Pin};

pub const BOT_ID_ENV: &str = "PONTIA_BOT_ID";
pub const TOPIC_ID_ENV: &str = "PONTIA_BOT_TOPIC_ID";
pub const TOOL_ADDR_ENV: &str = "PONTIA_BOT_API_ADDR";
/// Roles and scope come from trusted Session bindings, never from command input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotRole {
    Bot,
    Topic,
    Helper,
    Retrieval,
    Dreaming,
}

#[derive(Clone, Debug)]
pub struct BotAccess {
    pub bot_id: Option<String>,
    pub role: BotRole,
    pub workspace_id: Option<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("Session is not authorized for this Bot operation")]
pub struct IdentityError;

pub trait BotIdentity: Send + Sync {
    fn resolve<'a>(
        &'a self,
        session_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = std::result::Result<BotAccess, IdentityError>> + Send + 'a>>;
}
