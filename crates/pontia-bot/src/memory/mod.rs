mod commands;
mod search;
#[cfg(test)]
mod semantic_tests;
mod service;
mod storage;
mod types;

pub use commands::MemoryCommands;
pub use pontia_memory::semantic::{
    BackfillAction, IndexStatus, SemanticIndexCoordinator, SemanticSearch,
};
pub use service::MemoryService;
pub use types::*;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    InvalidInput(String),
    #[error("Session is not authorized for this memory operation")]
    Forbidden,
    #[error("Memory not found in the permitted scope")]
    NotFound,
    #[error(
        "Limit of 30 active user memories reached. Merge or archive an existing user memory first."
    )]
    UserMemoryLimit,
    #[error(transparent)]
    Storage(sqlx::Error),
    #[error(transparent)]
    Chat(pontia_core::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    TimeFormat(#[from] time::error::Format),
    #[error(transparent)]
    TimeParse(#[from] time::error::Parse),
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        if let Some(db) = error.as_database_error()
            && db.message() == "bot_user_memory_limit"
        {
            return Self::UserMemoryLimit;
        }
        Self::Storage(error)
    }
}
