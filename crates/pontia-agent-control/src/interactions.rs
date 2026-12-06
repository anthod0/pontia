mod query;
mod row;
mod transactions;

#[cfg(test)]
mod tests;

pub(crate) use transactions::InteractionWrite;

use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::{
    sync::{Mutex, broadcast},
    time::Instant,
};

const RECONNECT_GRACE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InteractionIntent {
    Positive,
    Negative,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InteractionOption {
    pub key: String,
    pub label: String,
    pub intent: InteractionIntent,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InteractionType {
    Choice,
    MultiSelect,
    Text,
}

impl InteractionType {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Choice => "choice",
            Self::MultiSelect => "multi_select",
            Self::Text => "text",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InteractionState {
    Pending,
    Resolving,
    Resolved,
    Expired,
}
impl InteractionState {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Resolving => "resolving",
            Self::Resolved => "resolved",
            Self::Expired => "expired",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
pub enum InteractionResponse {
    Choice {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        option_key: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_text: Option<String>,
    },
    MultiSelect {
        option_keys: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_text: Option<String>,
    },
    Text {
        text: String,
    },
}

impl InteractionResponse {
    pub fn choice(option_key: impl Into<String>) -> Self {
        Self::Choice {
            option_key: Some(option_key.into()),
            custom_text: None,
        }
    }

    pub fn choice_option_key(&self) -> Result<&str> {
        match self {
            Self::Choice {
                option_key: Some(option_key),
                custom_text: None,
            } => Ok(option_key),
            _ => Err(Error::Domain(
                "Expected a choice interaction response".into(),
            )),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Interaction {
    pub interaction_id: String,
    pub session_id: String,
    pub turn_id: Option<String>,
    #[serde(rename = "type")]
    pub interaction_type: InteractionType,
    pub state: InteractionState,
    pub title: String,
    pub description: Option<String>,
    pub options: Vec<InteractionOption>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allows_custom_text: bool,
    pub response: Option<InteractionResponse>,
    pub requested_at: String,
    pub resolved_at: Option<String>,
}

/// Hash authorization JSON with sorted object keys and the original array order.
pub fn authorization_digest(mut content: serde_json::Value) -> String {
    use sha2::{Digest, Sha256};
    content.sort_all_objects();
    format!("{:x}", Sha256::digest(content.to_string().as_bytes()))
}

pub fn transient_storage_error(error: &Error) -> bool {
    match error {
        Error::Database(sqlx::Error::PoolTimedOut | sqlx::Error::Io(_)) => true,
        Error::Database(sqlx::Error::Database(db)) => {
            // SQLite extended result codes retain the primary code in their low byte.
            // BUSY, LOCKED, IOERR, FULL and CANTOPEN can recover without changing the request.
            db.code()
                .and_then(|code| code.parse::<u32>().ok())
                .is_some_and(|code| matches!(code & 0xff, 5 | 6 | 10 | 13 | 14))
        }
        _ => false,
    }
}

#[derive(Clone)]
pub struct ChoiceInteractionRequest {
    pub report_key: String,
    pub authorization_digest: String,
    pub blocked: Option<InteractionBlock>,
    pub session_id: String,
    pub turn_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub options: Vec<InteractionOption>,
}

#[derive(Clone)]
pub struct InteractionRequest {
    pub report_key: String,
    pub authorization_digest: String,
    pub blocked: Option<InteractionBlock>,
    pub session_id: String,
    pub turn_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub input: InteractionInput,
}

#[derive(Clone)]
pub enum InteractionInput {
    Choice {
        options: Vec<InteractionOption>,
        allows_custom_text: bool,
    },
    MultiSelect {
        options: Vec<InteractionOption>,
        allows_custom_text: bool,
    },
    Text,
}

impl InteractionInput {
    fn interaction_type(&self) -> InteractionType {
        match self {
            Self::Choice { .. } => InteractionType::Choice,
            Self::MultiSelect { .. } => InteractionType::MultiSelect,
            Self::Text => InteractionType::Text,
        }
    }

    fn options(&self) -> &[InteractionOption] {
        match self {
            Self::Choice { options, .. } | Self::MultiSelect { options, .. } => options,
            Self::Text => &[],
        }
    }

    fn allows_custom_text(&self) -> bool {
        match self {
            Self::Choice {
                allows_custom_text, ..
            }
            | Self::MultiSelect {
                allows_custom_text, ..
            } => *allows_custom_text,
            Self::Text => false,
        }
    }
}

impl From<ChoiceInteractionRequest> for InteractionRequest {
    fn from(request: ChoiceInteractionRequest) -> Self {
        Self {
            report_key: request.report_key,
            authorization_digest: request.authorization_digest,
            blocked: request.blocked,
            session_id: request.session_id,
            turn_id: request.turn_id,
            title: request.title,
            description: request.description,
            input: InteractionInput::Choice {
                options: request.options,
                allows_custom_text: false,
            },
        }
    }
}

#[derive(Clone)]
pub struct InteractionBlock {
    pub key_prefix: String,
    pub runtime_id: Option<String>,
    pub turn_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct InteractionChanged {
    pub session_id: String,
    pub interaction_id: String,
}

#[derive(Debug, thiserror::Error)]
pub enum InteractionError {
    #[error("Interaction not found")]
    NotFound,
    #[error("Invalid interaction option")]
    InvalidOption,
    #[error("Interaction expired")]
    Expired,
    #[error("Interaction resolution in progress")]
    Resolving,
    #[error(transparent)]
    Other(#[from] Error),
}
impl From<sqlx::Error> for InteractionError {
    fn from(value: sqlx::Error) -> Self {
        Self::Other(value.into())
    }
}

#[derive(Serialize)]
pub struct InteractionPage {
    pub interactions: Vec<Interaction>,
    pub next_cursor: Option<String>,
}

#[derive(Clone)]
pub struct InteractionService {
    pool: SqlitePool,
    events: crate::EventIngestService,
    changed: broadcast::Sender<InteractionChanged>,
    awaiting_reconnect: Arc<Mutex<HashMap<String, Instant>>>,
    shutdown: tokio::sync::watch::Receiver<bool>,
}
impl InteractionService {
    pub(crate) fn new(
        events: crate::EventIngestService,
        shutdown: tokio::sync::watch::Receiver<bool>,
    ) -> Self {
        Self {
            pool: events.db(),
            events,
            changed: broadcast::channel(1024).0,
            awaiting_reconnect: Default::default(),
            shutdown,
        }
    }
    pub fn subscribe(&self) -> broadcast::Receiver<InteractionChanged> {
        self.changed.subscribe()
    }
    fn notify(&self, session: &str, id: &str) {
        let _ = self.changed.send(InteractionChanged {
            session_id: session.into(),
            interaction_id: id.into(),
        });
    }
    pub async fn recover_pending(&self) -> Result<()> {
        sqlx::query("UPDATE interactions SET state='expired' WHERE state='resolving'")
            .execute(&self.pool)
            .await?;
        let pending: Vec<(String, String)> = sqlx::query_as(
            "SELECT session_id, interaction_id FROM interactions WHERE state='pending'",
        )
        .fetch_all(&self.pool)
        .await?;
        self.await_reconnect(pending).await;
        Ok(())
    }

    pub async fn await_reconnect(&self, pending: Vec<(String, String)>) {
        if pending.is_empty() {
            return;
        }
        let deadline = Instant::now() + RECONNECT_GRACE;
        let mut awaiting = self.awaiting_reconnect.lock().await;
        awaiting.extend(pending.iter().map(|(_, id)| (id.clone(), deadline)));
        let service = self.clone();
        tokio::spawn(async move {
            let mut shutdown = service.shutdown.clone();
            if *shutdown.borrow() {
                return;
            }
            tokio::select! {
                _ = shutdown.changed() => return,
                _ = tokio::time::sleep_until(deadline) => {}
            }
            for (session, id) in pending {
                loop {
                    let mut awaiting = service.awaiting_reconnect.lock().await;
                    if *shutdown.borrow() || awaiting.get(&id) != Some(&deadline) {
                        break;
                    }
                    match service.expire(&session, &id).await {
                        Ok(()) => {
                            awaiting.remove(&id);
                            break;
                        }
                        Err(error) if transient_storage_error(&error) => {
                            tracing::warn!(%session, %id, %error, "Retrying interaction expiry");
                        }
                        Err(error) => {
                            tracing::error!(%session, %id, %error, "Interaction expiry failed");
                            break;
                        }
                    }
                    drop(awaiting);
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        });
    }
    pub async fn expire(&self, session: &str, id: &str) -> Result<()> {
        if sqlx::query("UPDATE interactions SET state='expired' WHERE session_id=? AND interaction_id=? AND state IN ('pending','resolving')").bind(session).bind(id).execute(&self.pool).await?.rows_affected() > 0 { self.notify(session,id); }
        Ok(())
    }
    pub async fn respond(
        &self,
        app: &crate::AgentControl,
        session: &str,
        id: &str,
        option: &str,
    ) -> std::result::Result<Interaction, InteractionError> {
        self.respond_with(app, session, id, &InteractionResponse::choice(option))
            .await
    }

    pub async fn respond_with(
        &self,
        app: &crate::AgentControl,
        session: &str,
        id: &str,
        response: &InteractionResponse,
    ) -> std::result::Result<Interaction, InteractionError> {
        let interaction = self.get(session, id).await?;
        match interaction.state {
            InteractionState::Resolved => return Ok(interaction),
            InteractionState::Expired => return Err(InteractionError::Expired),
            InteractionState::Resolving => return Err(InteractionError::Resolving),
            InteractionState::Pending => {}
        }
        if self.awaiting_reconnect.lock().await.contains_key(id) {
            return Err(Error::Unavailable(
                "Waiting for the client to confirm this interaction".into(),
            )
            .into());
        }
        if !valid_response(&interaction, response) {
            return Err(InteractionError::InvalidOption);
        }
        let claimed = sqlx::query("UPDATE interactions SET state='resolving' WHERE session_id=? AND interaction_id=? AND state='pending'").bind(session).bind(id).execute(&self.pool).await?.rows_affected() > 0;
        if !claimed {
            return match self.get(session, id).await?.state {
                InteractionState::Resolved => self.get(session, id).await,
                InteractionState::Expired => Err(InteractionError::Expired),
                _ => Err(InteractionError::Resolving),
            };
        }
        self.notify(session, id);
        let result = async {
            let client: String =
                sqlx::query_scalar("SELECT client_type FROM sessions WHERE session_id=?")
                    .bind(session)
                    .fetch_one(&self.pool)
                    .await?;
            let clients = app.clients();
            let resolver = clients
                .get(&client)
                .and_then(|r| r.interactions.as_ref())
                .ok_or_else(|| Error::Unsupported("Interaction resolution unsupported".into()))?;
            resolver
                .resolve(app.event_ingest_service(), session, id, response)
                .await
        }
        .await;
        if let Err(error) = result {
            self.expire(session, id).await?;
            tracing::warn!(%session, interaction_id = id, %error, "Interaction response unavailable; native response will not be replayed");
            return match error {
                Error::Database(_) | Error::Serialization(_) => Err(InteractionError::Other(error)),
                _ => Err(InteractionError::Expired),
            };
        }
        let now = timestamp();
        let updated = match sqlx::query("UPDATE interactions SET state='resolved',response=?,resolved_at=? WHERE session_id=? AND interaction_id=? AND state='resolving'").bind(serde_json::to_string(response).map_err(Error::from)?).bind(now).bind(session).bind(id).execute(&self.pool).await {
            Ok(result) => result.rows_affected(),
            Err(error) => {
                // No replay or background coordinator: release the claim if storage
                // is still writable, otherwise restart recovery expires the leftover.
                if let Err(expiration) = self.expire(session, id).await {
                    tracing::error!(interaction_id = id, %expiration, "Could not expire Interaction after completion persistence failed");
                }
                return Err(error.into());
            }
        };
        if updated == 0 {
            return Err(InteractionError::Expired);
        }
        self.notify(session, id);
        self.get(session, id).await
    }
}

fn valid_response(interaction: &Interaction, response: &InteractionResponse) -> bool {
    let valid_custom_text = |text: &Option<String>| {
        text.as_ref()
            .is_some_and(|text| interaction.allows_custom_text && !text.trim().is_empty())
    };
    match (&interaction.interaction_type, response) {
        (
            InteractionType::Choice,
            InteractionResponse::Choice {
                option_key,
                custom_text,
            },
        ) => {
            let option_valid = option_key
                .as_ref()
                .is_some_and(|key| interaction.options.iter().any(|option| option.key == *key));
            match custom_text {
                Some(text) => {
                    option_key.is_none()
                        && valid_custom_text(custom_text)
                        && text.chars().count() <= 4000
                }
                None => option_valid,
            }
        }
        (
            InteractionType::MultiSelect,
            InteractionResponse::MultiSelect {
                option_keys,
                custom_text,
            },
        ) => {
            let keys: std::collections::HashSet<_> = option_keys.iter().collect();
            keys.len() == option_keys.len()
                && option_keys
                    .iter()
                    .all(|key| interaction.options.iter().any(|option| option.key == *key))
                && (custom_text.is_none() || valid_custom_text(custom_text))
                && (!option_keys.is_empty() || valid_custom_text(custom_text))
        }
        (InteractionType::Text, InteractionResponse::Text { text }) => !text.trim().is_empty(),
        _ => false,
    }
}
fn timestamp() -> String {
    let format = time::format_description::parse(
        "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:9]Z",
    )
    .expect("valid UTC timestamp format");
    time::OffsetDateTime::now_utc()
        .format(&format)
        .expect("UTC contains all timestamp components")
}
