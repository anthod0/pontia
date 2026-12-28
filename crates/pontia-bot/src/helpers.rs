mod events;
mod notifications;
mod transfer;
pub use notifications::NotificationDelivery;
pub use transfer::TransferHelper;

use pontia_agent_control::{
    AgentControl, DeliveryError, InputPayload, SendMode, SendOutcome, SessionMessagesQuery,
    SessionOwnership, SessionView, TurnTimelineService, workspaces::require_active_workspace_id,
};
use pontia_core::{Error, Result, delivery::source_message};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use std::path::Path;

use crate::{
    conversation::ConversationService, delivery::BotInputDelivery, handoff::HelperContext,
    identity::BotRole,
};

const HELPER_INSTRUCTIONS: &str = include_str!("helpers/instructions.md");

#[derive(Debug)]
pub enum HelperError {
    Control(Error),
    Timeline(pontia_agent_control::TurnTimelineServiceError),
}
impl From<Error> for HelperError {
    fn from(error: Error) -> Self {
        Self::Control(error)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HelperRequest {
    pub session_id: String,
    pub command: HelperCommand,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "action",
    content = "input",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum HelperCommand {
    Create(CreateHelper),
    Retrieve(RetrieveMemories),
    Transfer(TransferHelper),
    List,
    Send { session_id: String, message: String },
    Reply { message: String },
    Check(SessionMessagesQuery),
    Compact { session_id: String },
    Close { session_id: String },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetrieveMemories {
    pub message: String,
    pub workspace_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateHelper {
    #[serde(flatten)]
    pub location: HelperLocation,
    pub profile_id: String,
    pub title: String,
    pub description: String,
    pub message: String,
}

struct HelperCreation {
    location: HelperLocation,
    launch: HelperLaunch,
    title: String,
    description: String,
    message: String,
}

enum HelperLaunch {
    Profile(String),
    Retrieval,
}

impl From<CreateHelper> for HelperCreation {
    fn from(input: CreateHelper) -> Self {
        Self {
            location: input.location,
            launch: HelperLaunch::Profile(input.profile_id),
            title: input.title,
            description: input.description,
            message: input.message,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperLocation {
    WorkspaceId(String),
    Temporary(String),
    #[serde(skip)]
    ReadOnly,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Delivery {
    Accepted,
    Queued,
    Failed { reason: String },
    Unknown { reason: String },
}

impl Delivery {
    fn from_result(result: std::result::Result<SendOutcome, DeliveryError>) -> Self {
        match result {
            Ok(SendOutcome::Delivered) => Self::Accepted,
            Ok(SendOutcome::Queued { .. }) => Self::Queued,
            Err(DeliveryError::Uncertain(reason)) => Self::Unknown { reason },
            Err(error) => Self::Failed {
                reason: error.to_string(),
            },
        }
    }

    fn from_bot_result(result: Result<BotInputDelivery>) -> Self {
        match result {
            Ok(BotInputDelivery::Accepted) => Self::Accepted,
            Ok(BotInputDelivery::Queued) => Self::Queued,
            Err(Error::ControlUnknown(reason)) => Self::Unknown { reason },
            Err(error) => Self::Failed {
                reason: error.to_string(),
            },
        }
    }
}

#[derive(Clone)]
pub struct HelperService {
    control: AgentControl,
    conversation: ConversationService,
    notifications: notifications::NotificationQueue,
}

pub async fn request_user_exit(control: &AgentControl, session_id: &str) -> Result<SessionView> {
    let pool = control.db();
    let position: Option<i64> = sqlx::query_scalar(
        "UPDATE bot_helpers SET user_exit_requested_after_position =
            COALESCE((SELECT MAX(position) FROM domain_event_positions), 0)
         WHERE session_id = ?1 AND user_exit_requested_after_position IS NULL
           AND EXISTS (SELECT 1 FROM sessions WHERE session_id = ?1 AND state != 'exited')
         RETURNING user_exit_requested_after_position",
    )
    .bind(session_id)
    .fetch_optional(&pool)
    .await?;
    let session = control
        .session_commands()
        .terminate_session(session_id)
        .await;
    if session.is_err()
        && let Some(position) = position
    {
        clear_user_exit(&pool, session_id, position).await?;
    }
    session
}

async fn clear_user_exit(pool: &SqlitePool, session_id: &str, position: i64) -> Result<()> {
    sqlx::query(
        "UPDATE bot_helpers SET user_exit_requested_after_position = NULL
         WHERE session_id = ? AND user_exit_requested_after_position = ?",
    )
    .bind(session_id)
    .bind(position)
    .execute(pool)
    .await?;
    Ok(())
}

impl HelperService {
    pub fn new(control: AgentControl, conversation: ConversationService) -> Self {
        Self {
            notifications: notifications::NotificationQueue::new(control.db()),
            control,
            conversation,
        }
    }

    pub async fn execute(&self, request: HelperRequest) -> std::result::Result<Value, HelperError> {
        let service = self.clone();
        tokio::spawn(async move { service.dispatch(request).await })
            .await
            .map_err(|error| Error::Domain(format!("Helper operation failed: {error}")))?
    }

    async fn dispatch(&self, request: HelperRequest) -> std::result::Result<Value, HelperError> {
        if let HelperCommand::Reply { message } = request.command {
            return self
                .reply(&request.session_id, &message)
                .await
                .map_err(Into::into);
        }
        let (bot_id, topic) = self
            .conversation
            .require_conversation_session(&request.session_id)
            .await?;
        let initiator = topic.as_deref();
        match request.command {
            HelperCommand::Transfer(input) => Ok(self.transfer(&bot_id, initiator, input).await?),
            HelperCommand::Retrieve(input) => {
                nonempty(&input.message)?;
                let scope = match input.workspace_id {
                    Some(workspace) => {
                        nonempty(&workspace)?;
                        format!(
                            "Requested Workspace: {workspace}. Use --workspace-id on memory reads to focus this investigation. This is a task scope, not an access restriction."
                        )
                    }
                    None => "Search all unarchived device memories as needed.".into(),
                };
                self.create(
                    &bot_id,
                    initiator,
                    HelperCreation {
                        location: HelperLocation::ReadOnly,
                        launch: HelperLaunch::Retrieval,
                        title: "Retrieving memories".into(),
                        description: input.message.clone(),
                        message: format!("{scope}\n\n{}", input.message),
                    },
                )
                .await
                .map_err(Into::into)
            }
            HelperCommand::Create(input) => self
                .create(&bot_id, initiator, input.into())
                .await
                .map_err(Into::into),
            HelperCommand::List => Ok(
                json!({"helpers": open_sessions(&self.control, &bot_id, initiator, false).await?}),
            ),
            HelperCommand::Send {
                session_id,
                message,
            } => {
                self.require_helper(&bot_id, initiator, &session_id).await?;
                nonempty(&message)?;
                let result = self
                    .control
                    .inbox_commands()
                    .send(
                        &session_id,
                        InputPayload::new(source_message("bot", &[], &message)),
                        SendMode::Immediate,
                    )
                    .await;
                if result.is_ok() {
                    sqlx::query(
                        "UPDATE bot_helpers
                         SET last_instruction_summary = ?,
                             last_instruction_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                         WHERE session_id = ? RETURNING session_id",
                    )
                    .bind(summary(&message))
                    .bind(&session_id)
                    .fetch_one(&self.control.db())
                    .await
                    .map_err(Error::from)?;
                }
                Ok(json!({"delivery": Delivery::from_result(result)}))
            }
            HelperCommand::Check(input) => {
                let session = self
                    .require_helper(&bot_id, initiator, &input.session_id)
                    .await?;
                let messages = TurnTimelineService::new(self.control.event_ingest_service())
                    .messages(input)
                    .await;
                match messages {
                    Ok(messages) => Ok(json!({"session": session, "messages": messages})),
                    Err(error) => {
                        use pontia_agent_control::TurnTimelineServiceError::*;
                        match error {
                            Inner(error) => Err(HelperError::Control(error)),
                            InvalidQuery(_) | SessionNotFound | TurnNotFound => {
                                Err(HelperError::Timeline(error))
                            }
                            error => Ok(
                                json!({"session": session, "messages": null, "messages_unavailable": format!("{error:?}")}),
                            ),
                        }
                    }
                }
            }
            HelperCommand::Compact { session_id } => {
                self.require_helper(&bot_id, initiator, &session_id).await?;
                let accepted = self
                    .control
                    .session_commands()
                    .compact_session(&session_id)
                    .await?;
                Ok(json!(accepted))
            }
            HelperCommand::Close { session_id } => {
                self.require_helper(&bot_id, initiator, &session_id).await?;
                let close_position: i64 = sqlx::query_scalar(
                    "UPDATE bot_helpers
                     SET bot_close_requested_after_position =
                         COALESCE((SELECT MAX(position) FROM domain_event_positions), 0)
                     WHERE session_id = ? AND bot_id = ? AND initiator_topic_id IS ?
                     RETURNING bot_close_requested_after_position",
                )
                .bind(&session_id)
                .bind(&bot_id)
                .bind(initiator)
                .fetch_optional(&self.control.db())
                .await
                .map_err(Error::from)?
                .ok_or_else(forbidden)?;
                let session = self
                    .control
                    .session_commands()
                    .terminate_session(&session_id)
                    .await;
                if session.is_err() {
                    sqlx::query(
                        "UPDATE bot_helpers SET bot_close_requested_after_position = NULL
                         WHERE session_id = ? AND bot_id = ?
                           AND bot_close_requested_after_position = ?",
                    )
                    .bind(&session_id)
                    .bind(&bot_id)
                    .bind(close_position)
                    .execute(&self.control.db())
                    .await
                    .map_err(Error::from)?;
                }
                let session = session?;
                Ok(json!({"session": session}))
            }
            HelperCommand::Reply { .. } => unreachable!(),
        }
    }

    async fn create(
        &self,
        bot_id: &str,
        initiator: Option<&str>,
        input: HelperCreation,
    ) -> Result<Value> {
        nonempty(&input.message)?;
        nonempty(&input.description)?;
        nonempty(&input.title)?;
        let initial_instruction_summary = summary(&input.message);
        let bot = self.conversation.records().active(bot_id).await?;
        let retrieval = matches!(&input.launch, HelperLaunch::Retrieval);
        let role = if retrieval {
            BotRole::Retrieval
        } else {
            BotRole::Helper
        };
        let reference = role.new_session_reference(bot_id);
        let ownership = SessionOwnership {
            application_id: "bot".into(),
            reference: reference.clone(),
        };
        let profile = match &input.launch {
            HelperLaunch::Profile(id) => {
                Some((id, self.control.agent_profiles().resolve_launch(id).await?))
            }
            HelperLaunch::Retrieval => None,
        };
        let (client_type, client_key, model, reasoning_effort, instructions, mode) =
            if let Some((id, profile)) = &profile {
                let (Some(client_type), Some(client_key)) =
                    (&profile.client_type, &profile.client_key)
                else {
                    return Err(Error::Domain(format!(
                        "agent profile {id} has no launch defaults"
                    )));
                };
                let instructions = [
                    profile.system_prompt.as_deref(),
                    Some(HELPER_INSTRUCTIONS.trim_end()),
                    Some(&pontia_agent_control::device_secrets_instruction(
                        self.control.pontia_home(),
                    )),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("\n\n");
                (
                    client_type,
                    client_key,
                    profile.model.as_deref(),
                    &profile.reasoning_effort,
                    instructions,
                    // Helpers cannot answer approval prompts.
                    pontia_core::SessionMode::Yolo,
                )
            } else {
                (
                    &bot.client_type,
                    &bot.client_key,
                    Some(bot.model.as_str()),
                    &bot.reasoning_effort,
                    include_str!("helpers/retrieval.md").into(),
                    pontia_core::SessionMode::Memory,
                )
            };
        self.conversation.require_helper_client(client_type)?;
        let mut request = self
            .conversation
            .task_session_request(
                client_type,
                client_key,
                model,
                ownership.clone(),
                &instructions,
                mode,
            )
            .await?;
        request.reasoning_effort = reasoning_effort.clone();
        let mut message = input.message;
        match input.location {
            HelperLocation::WorkspaceId(id) => {
                let project = require_active_workspace_id(&self.control.db(), &id).await?;
                let path = Path::new(&project.canonical_path);
                let default = self.conversation.default_workspace()?;
                if path == default
                    || default
                        .canonicalize()
                        .is_ok_and(|canonical| canonical == path)
                {
                    return Err(Error::Domain(
                        "Use --temporary NAME for the temporary Workspace".into(),
                    ));
                }
                request.workspace_id = Some(id);
            }
            HelperLocation::Temporary(name) => {
                if name.is_empty() || name.contains('/') || name == "." || name == ".." {
                    return Err(Error::Domain(
                        "Temporary task name must be a single directory name".into(),
                    ));
                }
                let path = self.conversation.default_workspace()?;
                let workspace =
                    crate::workspaces::initialize_default(&self.control.db(), path).await?;
                let directory = Path::new(&workspace.canonical_path).join(name);
                match tokio::fs::create_dir(&directory).await {
                    Ok(()) => {}
                    Err(error)
                        if error.kind() == std::io::ErrorKind::AlreadyExists
                            && directory.is_dir() => {}
                    Err(error) => return Err(error.into()),
                }
                message = format!(
                    "Work in {} and keep all files for this task in that directory.\n\n{message}",
                    directory.display()
                );
                request.workspace_id = Some(workspace.workspace_id);
            }
            HelperLocation::ReadOnly => {
                let directory = self.conversation.records().read_only_directory().await?;
                request.workspace = Some(directory.to_string_lossy().into_owned());
            }
        }
        request.title = Some(input.title);
        request.description = Some(input.description);
        // Save the unique creation reference first so recovery can find a Session even if launch fails.
        sqlx::query(
            "INSERT INTO bot_helpers(reference, bot_id, initial_instruction_summary, initiator_topic_id)
             VALUES (?, ?, ?, ?)",
        )
        .bind(&reference)
        .bind(bot_id)
        .bind(initial_instruction_summary)
        .bind(initiator)
        .execute(&self.control.db())
        .await?;
        let outcome = self
            .control
            .session_commands()
            .create_session(request)
            .await;
        if let Some(session) = self
            .control
            .queries()
            .find_session_by_ownership(&ownership)
            .await?
        {
            associate(&self.control.db(), &reference, &session).await?;
        } else if outcome.is_err() {
            // Validation can reject a launch before it creates any Session to recover.
            sqlx::query("DELETE FROM bot_helpers WHERE reference = ? AND session_id IS NULL")
                .bind(&reference)
                .execute(&self.control.db())
                .await?;
        }
        let outcome = outcome?;
        let session_id = outcome.session.session_id.as_str();
        let message = source_message("bot", &[], &message);
        let delivery = self
            .control
            .inbox_commands()
            .send(
                session_id,
                if retrieval {
                    InputPayload::new(message).force_queue()
                } else {
                    InputPayload::new(message)
                },
                if retrieval {
                    SendMode::Queue
                } else {
                    SendMode::Immediate
                },
            )
            .await;
        if retrieval && (delivery.is_ok() || matches!(&delivery, Err(DeliveryError::Uncertain(_))))
        {
            self.control
                .session_commands()
                .exit_when_done(session_id)
                .await?;
        }
        Ok(json!({"session_id": session_id, "delivery": Delivery::from_result(delivery)}))
    }

    async fn reply(&self, source: &str, message: &str) -> Result<Value> {
        nonempty(message)?;
        let (bot_id, initiator): (String, Option<String>) = sqlx::query_as(
            "UPDATE bot_helpers SET last_reply_summary = ?, last_reply_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE session_id = ? AND EXISTS (
                SELECT 1 FROM sessions s WHERE s.session_id = bot_helpers.session_id AND s.state != 'exited'
             ) RETURNING bot_id, initiator_topic_id",
        )
        .bind(summary(message))
        .bind(source)
        .fetch_optional(&self.control.db())
        .await?
        .ok_or_else(forbidden)?;
        let result = self
            .conversation
            .deliver_helper_input(
                &bot_id,
                initiator.as_deref(),
                &source_message("helper", &[("session_id", source)], message),
            )
            .await;
        let delivery = Delivery::from_bot_result(result);
        if matches!(delivery, Delivery::Unknown { .. } | Delivery::Failed { .. }) {
            self.notifications.enqueue(&format!("reply:{}", uuid::Uuid::now_v7()), &bot_id, source,
                &format!("Helper reply delivery result: {}. This describes delivery, not helper execution. The original reply will not be resent.", serde_json::to_string(&delivery)?)).await?;
        }
        Ok(json!({"delivery": delivery}))
    }

    async fn require_helper(
        &self,
        bot_id: &str,
        topic: Option<&str>,
        session_id: &str,
    ) -> Result<SessionView> {
        if sqlx::query_scalar::<_, i64>(
            "SELECT 1 FROM bot_helpers WHERE bot_id=? AND initiator_topic_id IS ? AND session_id=?",
        )
        .bind(bot_id)
        .bind(topic)
        .bind(session_id)
        .fetch_optional(&self.control.db())
        .await?
        .is_none()
        {
            return Err(forbidden());
        }
        self.control
            .queries()
            .get_session(session_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Session {session_id} not found")))
    }

    /// Helper Sessions that have not exited, including memory retrieval helpers.
    pub async fn list(&self, bot_id: &str) -> Result<Vec<SessionView>> {
        open_sessions(&self.control, bot_id, None, true).await
    }
}

/// Helper Sessions of a Bot that have not exited.
pub(crate) async fn open_sessions(
    control: &AgentControl,
    bot_id: &str,
    topic: Option<&str>,
    all_topics: bool,
) -> Result<Vec<SessionView>> {
    let ids: Vec<String> = sqlx::query_scalar("SELECT session_id FROM bot_helpers WHERE bot_id = ? AND (? OR initiator_topic_id IS ?) AND session_id IS NOT NULL ORDER BY session_id")
        .bind(bot_id).bind(all_topics).bind(topic).fetch_all(&control.db()).await?;
    let mut sessions = Vec::new();
    for id in ids {
        let session = control
            .queries()
            .get_session(&id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Session {id} not found")))?;
        if session.state != "exited" {
            sessions.push(session);
        }
    }
    Ok(sessions)
}

pub(crate) async fn helper_bot(pool: &SqlitePool, session_id: &str) -> Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT bot_id FROM bot_helpers WHERE session_id = ?")
            .bind(session_id)
            .fetch_optional(pool)
            .await?,
    )
}

async fn associate(pool: &SqlitePool, reference: &str, session: &str) -> Result<()> {
    sqlx::query("UPDATE bot_helpers SET session_id = ? WHERE reference = ?")
        .bind(session)
        .bind(reference)
        .execute(pool)
        .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct HelperContextRow {
    reference: String,
    session_id: String,
    initial_instruction_summary: Option<String>,
    last_instruction_summary: Option<String>,
    last_instruction_at: Option<String>,
    last_reply_at: Option<String>,
    last_reply_summary: Option<String>,
}

pub(crate) async fn contexts(
    control: &AgentControl,
    bot_id: &str,
    topic: Option<&str>,
) -> Result<Vec<HelperContext>> {
    let rows: Vec<HelperContextRow> = sqlx::query_as(
        "SELECT reference, session_id, initial_instruction_summary, last_instruction_summary,
                last_instruction_at, last_reply_at, last_reply_summary FROM bot_helpers
         WHERE bot_id = ? AND initiator_topic_id IS ? AND session_id IS NOT NULL ORDER BY session_id",
    )
    .bind(bot_id).bind(topic)
    .fetch_all(&control.db())
    .await?;
    let mut helpers = Vec::new();
    for row in rows {
        let session = control
            .queries()
            .get_session(&row.session_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("Session {} not found", row.session_id)))?;
        helpers.push(HelperContext {
            bot_id: bot_id.into(),
            session_id: row.session_id,
            role: helper_role(&row.reference)?,
            workspace_id: session.workspace_id,
            description: session.description,
            initial_instruction_summary: row.initial_instruction_summary,
            last_instruction_summary: row.last_instruction_summary,
            last_instruction_at: row.last_instruction_at,
            last_reply_at: row.last_reply_at,
            last_reply_summary: row.last_reply_summary,
            state: session
                .state
                .parse()
                .map_err(|_| Error::Domain("Invalid Session state".into()))?,
        });
    }
    Ok(helpers)
}

pub(crate) fn helper_role(reference: &str) -> Result<BotRole> {
    match crate::session_reference::BotSessionRef::parse(reference).map(|r| r.role) {
        Some(role @ (BotRole::Helper | BotRole::Retrieval)) => Ok(role),
        _ => Err(Error::Domain("Invalid helper Session reference".into())),
    }
}

fn forbidden() -> Error {
    Error::Conflict {
        code: "bot_session_required",
        message: "This conversation does not own the helper. It may have been transferred".into(),
    }
}

fn nonempty(message: &str) -> Result<()> {
    if message.trim().is_empty() {
        return Err(Error::Domain(
            "message, description, and title must not be empty".into(),
        ));
    }
    Ok(())
}

fn summary(message: &str) -> String {
    message.trim().chars().take(500).collect()
}
