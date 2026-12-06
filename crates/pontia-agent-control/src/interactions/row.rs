use pontia_core::Result;
use sqlx::FromRow;

use super::Interaction;

#[derive(FromRow)]
pub(super) struct InteractionRow {
    pub(super) authorization_digest: Option<String>,
    interaction_id: String,
    session_id: String,
    turn_id: Option<String>,
    r#type: String,
    title: String,
    description: Option<String>,
    options: String,
    state: String,
    allows_custom_text: bool,
    response: Option<String>,
    requested_at: String,
    resolved_at: Option<String>,
}
impl InteractionRow {
    pub(super) fn view(self) -> Result<Interaction> {
        Ok(Interaction {
            interaction_id: self.interaction_id,
            session_id: self.session_id,
            turn_id: self.turn_id,
            interaction_type: serde_json::from_value(serde_json::Value::String(self.r#type))?,
            state: serde_json::from_value(serde_json::Value::String(self.state))?,
            title: self.title,
            description: self.description,
            options: serde_json::from_str(&self.options)?,
            allows_custom_text: self.allows_custom_text,
            response: self
                .response
                .map(|response| serde_json::from_str(&response))
                .transpose()?,
            requested_at: self.requested_at,
            resolved_at: self.resolved_at,
        })
    }
}
