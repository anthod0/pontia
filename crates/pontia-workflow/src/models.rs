#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct WorkflowRow {
    pub workflow_id: String,
    pub title: String,
    pub cwd: String,
    pub state: String,
    pub initiator_session_id: Option<String>,
    pub origin_application_id: Option<String>,
    pub origin_ref: Option<String>,
    pub session_mode: Option<pontia_core::SessionMode>,
    pub failure_message: Option<String>,
    #[sqlx(json(nullable))]
    pub failure: Option<pontia_core::domain::FailureInfo>,
    pub created_at: String,
    pub updated_at: String,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub cancelled_at: Option<String>,
    pub definition_revision: i64,
}

impl WorkflowRow {
    pub(crate) fn origin(&self) -> Option<crate::WorkflowOrigin> {
        Some(crate::WorkflowOrigin {
            application_id: self.origin_application_id.clone()?,
            reference: self.origin_ref.clone()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct WorkflowNodeRow {
    pub node_id: String,
    pub workflow_id: String,
    pub node_key: String,
    #[sqlx(json)]
    pub depends_on: Vec<String>,
    pub step_index: i64,
    pub phase: String,
    pub title: String,
    pub instructions: String,
    pub execution_profile_id: Option<String>,
    pub session_id: Option<String>,
    pub pause_turn_id: Option<String>,
    pub completed_at: Option<String>,
    pub final_reply: Option<String>,
    pub blocked_reason: Option<String>,
    pub activating: bool,
    pub failure_message: Option<String>,
    #[sqlx(json(nullable))]
    pub failure: Option<pontia_core::domain::FailureInfo>,
    pub created_at: String,
}

pub(crate) fn interrupted_turn(
    session: &pontia_agent_control::queries::SessionSnapshot,
) -> Option<&str> {
    if session.state != "interrupted" {
        return None;
    }
    session
        .turns
        .iter()
        .max_by_key(|turn| &turn.turn_id)
        .filter(|turn| turn.state == "interrupted")
        .map(|turn| turn.turn_id.as_str())
}
