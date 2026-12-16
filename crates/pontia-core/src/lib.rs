pub mod delivery;
pub mod domain;
pub mod error;
pub mod ids;
pub mod private_fs;
pub mod secret_scan;
pub mod time;
pub mod untrusted_message;
pub mod write_guard;

pub use error::{Error, Result};

pub mod client_capabilities;

#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum SessionMode {
    #[default]
    Default,
    Yolo,
    Memory,
    Bot,
}

impl SessionMode {
    pub fn bypasses_approvals(self) -> bool {
        matches!(self, Self::Yolo | Self::Memory)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchMode {
    #[default]
    Foreground,
    Background,
}
