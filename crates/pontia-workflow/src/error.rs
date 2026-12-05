pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Pontia(#[from] pontia_core::Error),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    Json(#[from] serde_json::Error),

    #[error("invalid Workflow definition: {0}")]
    InvalidDefinition(String),

    #[error("message must not be blank")]
    InvalidMessage,

    #[error("invalid Workflow ID: {0}")]
    InvalidWorkflowId(String),

    #[error("workflow {0} not found")]
    WorkflowNotFound(String),

    #[error("workflow Agent Node {0} not found")]
    WorkflowNodeNotFound(String),

    #[error(
        "workflow {workflow_id} definition revision conflict: expected {expected}, current {current}"
    )]
    RevisionConflict {
        workflow_id: String,
        expected: i64,
        current: i64,
    },

    #[error("workflow {0} has no root node")]
    RootNodeNotFound(String),

    #[error("workflow {0} cannot be observed because its definition is invalid")]
    InvalidObservation(String),

    #[error("session {0} is not bound to a workflow Agent Node")]
    NodeForSessionNotFound(String),

    #[error("runtime control is unavailable for session {session_id}: {message}")]
    RuntimeControlUnavailable { session_id: String, message: String },
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        Self::Pontia(error.into())
    }
}
