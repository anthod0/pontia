use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use pontia_agent_control::{AgentControl, SessionOwnership};
use pontia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use tokio::sync::{Mutex as AsyncMutex, broadcast};

use crate::{
    delivery::BotInputDelivery,
    handoff::HandoffService,
    identity::{BotAccess, BotIdentity, BotRole, IdentityError},
    messages::{BotMessage, MessageService},
    records::{Bot, BotService},
    user::UserService,
};

pub mod peer;
pub mod profiles;
mod status;
pub use status::WorkStatus;

pub mod chat_history;
mod deletion;
mod delivery;
pub use deletion::DeletionBlockers;
mod generation;
mod no_reply;
pub use generation::GenerationLimits;
mod sessions;
mod timeline;
mod todos;
pub use timeline::{NOTICE_EVENTS, TimelinePage};

const APPLICATION_ID: &str = "bot";

pub fn main_session_bot_id(ownership: &SessionOwnership) -> Option<&str> {
    if ownership.application_id != APPLICATION_ID {
        return None;
    }
    match ownership.reference.split_once(':')? {
        ("helper" | "dreaming", _) => None,
        (bot_id, _) => Some(bot_id),
    }
}

#[derive(Debug, Serialize)]
pub struct SentBotMessage {
    #[serde(flatten)]
    pub message: BotMessage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<BotInputDelivery>,
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ConversationUpdate {
    Typing,
    Changed,
    Reset,
    Message { message: BotMessage },
}

struct Activity {
    recording: AsyncMutex<()>,
    delivery: AsyncMutex<()>,
    reply: AsyncMutex<()>,
    pending_inputs: Mutex<HashSet<String>>,
    handoff_messages: Mutex<Option<(String, HashSet<String>)>>,
    updates: broadcast::Sender<ConversationUpdate>,
    switch_failure: Mutex<(u64, Option<generation::SwitchFailure>)>,
    generation_notice: Mutex<Option<Notice>>,
}

impl Default for Activity {
    fn default() -> Self {
        Self {
            recording: AsyncMutex::default(),
            delivery: AsyncMutex::default(),
            reply: AsyncMutex::default(),
            pending_inputs: Mutex::default(),
            handoff_messages: Mutex::default(),
            updates: broadcast::channel(64).0,
            switch_failure: Mutex::default(),
            generation_notice: Mutex::default(),
        }
    }
}

impl Activity {
    fn notify(&self, update: ConversationUpdate) {
        let _ = self.updates.send(update);
    }

    fn has_pending_input(&self) -> bool {
        !self.pending_inputs.lock().unwrap().is_empty()
    }
}

struct ReplyInProgress<'a>(&'a Activity, Option<BotMessage>);

impl Drop for ReplyInProgress<'_> {
    fn drop(&mut self) {
        self.0.notify(
            self.1
                .take()
                .map_or(ConversationUpdate::Changed, |message| {
                    ConversationUpdate::Message { message }
                }),
        );
    }
}

#[derive(Serialize)]
pub struct Conversation {
    pub bot: Bot,
    pub messages: Vec<BotMessage>,
    pub notices: Vec<Notice>,
    pub status: WorkStatus,
}

#[derive(Clone, Serialize, sqlx::FromRow)]
pub struct Notice {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reloaded: Option<bool>,
    pub id: String,
    pub kind: String,
    pub created_at: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyRequest {
    pub session_id: String,
    pub input: Reply,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub message: String,
    #[serde(default)]
    pub related_to: Vec<String>,
    #[serde(default)]
    pub todo: bool,
    #[serde(default)]
    pub resolve_todos: Vec<String>,
}

pub struct SentReply {
    pub message: BotMessage,
    pub resolved: Vec<String>,
    pub already_resolved: Vec<String>,
}

#[derive(Clone)]
pub struct ConversationService {
    control: AgentControl,
    notices: broadcast::Sender<crate::system_notices::BotNotice>,
    records: BotService,
    messages: MessageService,
    handoff: HandoffService,
    workflows: Option<pontia_workflow::WorkflowQueryService>,
    default_workspace: Option<PathBuf>,
    activity: Arc<Mutex<HashMap<String, Arc<Activity>>>>,
    tool_addr: std::net::SocketAddr,
    generation_limits: GenerationLimits,
}

pub fn session_bot_id(ownership: &SessionOwnership) -> Option<&str> {
    if ownership.application_id != APPLICATION_ID {
        return None;
    }
    tool_bot_id(&ownership.reference)
}

fn tool_bot_id(reference: &str) -> Option<&str> {
    reference
        .strip_prefix("helper:")
        .or_else(|| reference.strip_prefix("dreaming:"))
        .unwrap_or(reference)
        .split_once(':')
        .map(|(bot_id, _)| bot_id)
}

impl ConversationService {
    pub fn new(
        control: AgentControl,
        user_home: Option<PathBuf>,
        roots: Vec<pontia_config::WorkspaceRootConfig>,
    ) -> Self {
        let pool = control.db();
        let records = BotService::new(pool.clone(), control.pontia_home(), control.clients());
        let user = UserService::new(control.pontia_home());
        Self {
            notices: broadcast::channel(1024).0,
            records,
            messages: MessageService::new(pool.clone()),
            handoff: HandoffService::new(pool, user, control.queries(), roots),
            workflows: None,
            default_workspace: user_home.map(|path| path.join("Pontia")),
            control,
            activity: Arc::default(),
            tool_addr: ([127, 0, 0, 1], 8080).into(),
            generation_limits: GenerationLimits::default(),
        }
    }

    pub fn with_workflows(mut self, workflows: pontia_workflow::WorkflowQueryService) -> Self {
        self.handoff = self.handoff.with_workflows(workflows.clone());
        self.workflows = Some(workflows);
        self
    }

    pub fn workflows(&self) -> Option<&pontia_workflow::WorkflowQueryService> {
        self.workflows.as_ref()
    }

    pub async fn authenticate_tool(
        &self,
        session: &str,
        token: Option<&str>,
    ) -> std::result::Result<(), IdentityError> {
        let token = token.ok_or(IdentityError)?;
        let ownership = self
            .control
            .queries()
            .session_ownership(session)
            .await
            .map_err(|_| IdentityError)?
            .filter(|owner| owner.application_id == APPLICATION_ID)
            .ok_or(IdentityError)?;
        let bot_id = tool_bot_id(&ownership.reference).ok_or(IdentityError)?;
        let expected = self
            .records
            .tool_token(bot_id)
            .await
            .map_err(|_| IdentityError)?;
        bool::from(expected.as_bytes().ct_eq(token.as_bytes()))
            .then_some(())
            .ok_or(IdentityError)
    }

    pub fn with_tool_address(mut self, addr: std::net::SocketAddr) -> Self {
        self.tool_addr = addr;
        self
    }

    pub(crate) fn default_workspace(&self) -> Result<&Path> {
        self.default_workspace
            .as_deref()
            .ok_or_else(|| Error::Domain("Cannot locate the user's home directory".into()))
    }

    pub fn records(&self) -> &BotService {
        &self.records
    }

    fn activity(&self, bot_id: &str) -> Arc<Activity> {
        self.activity
            .lock()
            .unwrap()
            .entry(bot_id.into())
            .or_default()
            .clone()
    }

    pub fn subscribe(&self, bot_id: &str) -> broadcast::Receiver<ConversationUpdate> {
        self.activity(bot_id).updates.subscribe()
    }

    pub async fn chat(&self, bot_id: &str) -> Result<Conversation> {
        let activity = self.activity(bot_id);
        // Keep the reply and its status in the same snapshot.
        let _guard = activity.reply.lock().await;
        let bot = self.records.get(bot_id).await?;
        let messages = self.messages.list(bot_id).await?;
        let mut notices: Vec<_> = activity
            .generation_notice
            .lock()
            .unwrap()
            .clone()
            .into_iter()
            .collect();
        if let Some(session_id) = &bot.current_session_id {
            for event in self
                .control
                .queries()
                .list_session_events(session_id)
                .await?
            {
                if matches!(
                    event.event_type.as_str(),
                    "turn.failed" | "session.error" | "session.exited"
                ) {
                    notices.push(Notice {
                        reloaded: None,
                        id: event.event_id,
                        kind: event.event_type,
                        created_at: event.time,
                    });
                }
            }
        }
        notices.extend(
            self.no_reply_notices(
                bot_id,
                pontia_agent_control::queries::TimePage::Latest,
                i64::MAX,
                None,
            )
            .await?
            .into_iter()
            .map(|row| row.notice),
        );
        let status = self.work_status(&bot, &activity).await?;
        Ok(Conversation {
            bot,
            messages,
            notices,
            status,
        })
    }

    async fn active_helper(&self, session_id: &str) -> Result<Option<(String, BotRole)>> {
        let Some(bot_id) = crate::helpers::helper_bot(&self.control.db(), session_id).await? else {
            return Ok(None);
        };
        let session = self
            .control
            .queries()
            .get_session(session_id)
            .await?
            .filter(|session| session.state != "exited")
            .ok_or_else(|| Error::Conflict {
                code: "bot_session_required",
                message: "An active helper Session is required".into(),
            })?;
        Ok(Some((
            bot_id,
            crate::helpers::helper_role(session.role.as_deref()),
        )))
    }

    pub async fn search_messages(
        &self,
        bot_id: &str,
        query: &str,
        kind: crate::messages::SearchType,
        before: Option<&str>,
        limit: u32,
    ) -> Result<crate::messages::SearchPage> {
        self.records.get(bot_id).await?;
        self.messages
            .search(bot_id, query, kind, before, limit)
            .await
    }

    pub async fn message_context(
        &self,
        bot_id: &str,
        id: &str,
    ) -> Result<crate::messages::MessageContext> {
        self.messages.context(bot_id, id).await
    }

    pub(crate) async fn owner_bot_id(&self, session_id: &str) -> Result<Option<String>> {
        let Some(ownership) = self.control.queries().session_ownership(session_id).await? else {
            return Ok(None);
        };
        Ok(main_session_bot_id(&ownership).map(str::to_owned))
    }

    async fn bot_for_session(&self, session_id: &str) -> Result<Option<Bot>> {
        let Some(bot_id) = self.owner_bot_id(session_id).await? else {
            return Ok(None);
        };
        // Sessions of a deleted Bot remain as records but no longer act for it.
        let bot = match self.records.get(&bot_id).await {
            Err(Error::NotFound(_)) => return Ok(None),
            bot => bot?,
        };
        Ok((bot.current_session_id.as_deref() == Some(session_id)).then_some(bot))
    }

    pub async fn require_bot(&self, session_id: &str) -> Result<Bot> {
        self.bot_for_session(session_id)
            .await?
            .ok_or_else(|| Error::Conflict {
                code: "bot_session_required",
                message: IdentityError.to_string(),
            })
    }

    pub async fn set_own_description(&self, session_id: &str, description: &str) -> Result<Bot> {
        let bot = self.require_bot(session_id).await?;
        let updated = self
            .records
            .set_description_if_empty(&bot.bot_id, session_id, description)
            .await?;
        self.activity(&bot.bot_id)
            .notify(ConversationUpdate::Changed);
        Ok(updated)
    }

    pub async fn link_message(
        &self,
        session_id: &str,
        links: &crate::messages::MessageLinks,
    ) -> Result<()> {
        let bot = self.require_bot(session_id).await?;
        self.messages.replace_links(&bot.bot_id, links).await?;
        self.activity(&bot.bot_id)
            .notify(ConversationUpdate::Changed);
        Ok(())
    }

    pub async fn send_to_user(&self, request: ReplyRequest) -> Result<SentReply> {
        let bot = self
            .bot_for_session(&request.session_id)
            .await?
            .ok_or_else(|| Error::Conflict {
                code: "bot_session_required",
                message: IdentityError.to_string(),
            })?;
        if request.input.message.trim().is_empty() {
            return Err(Error::Domain("message cannot be empty".into()));
        }
        let activity = self.activity(&bot.bot_id);
        let _guard = activity.reply.lock().await;
        activity.notify(ConversationUpdate::Typing);
        let mut progress = ReplyInProgress(&activity, None);
        let sent = self
            .messages
            .reply(&bot.bot_id, &request.session_id, &request.input)
            .await?;
        if !request.input.todo && sent.resolved.is_empty() {
            progress.1 = Some(sent.message.clone());
        }
        Ok(sent)
    }
}

impl BotIdentity for ConversationService {
    fn resolve<'a>(
        &'a self,
        session_id: &'a str,
    ) -> std::pin::Pin<
        Box<dyn Future<Output = std::result::Result<BotAccess, IdentityError>> + Send + 'a>,
    > {
        Box::pin(async move {
            if let Some(ownership) = self
                .control
                .queries()
                .session_ownership(session_id)
                .await
                .map_err(|_| IdentityError)?
                && ownership.application_id == APPLICATION_ID
                && ownership.reference.starts_with("dreaming:")
            {
                let session = self
                    .control
                    .queries()
                    .get_session(session_id)
                    .await
                    .map_err(|_| IdentityError)?
                    .ok_or(IdentityError)?;
                if matches!(session.state.as_str(), "exited" | "error") {
                    return Err(IdentityError);
                }
                return Ok(BotAccess {
                    role: BotRole::Dreaming,
                    workspace_id: None,
                });
            }
            if let Some((_, role)) = self
                .active_helper(session_id)
                .await
                .map_err(|_| IdentityError)?
            {
                return Ok(BotAccess {
                    role,
                    workspace_id: None,
                });
            }
            self.bot_for_session(session_id)
                .await
                .map_err(|_| IdentityError)?
                .ok_or(IdentityError)?;
            Ok(BotAccess {
                role: BotRole::Bot,
                workspace_id: None,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::tool_bot_id;

    #[test]
    fn tool_owner_requires_a_bot_id_in_each_creation_reference() {
        assert_eq!(tool_bot_id("bot_a:launch"), Some("bot_a"));
        assert_eq!(tool_bot_id("helper:bot_b:launch"), Some("bot_b"));
        assert_eq!(tool_bot_id("dreaming:bot_c:round"), Some("bot_c"));
        for reference in ["unbound", "helper:launch", "dreaming:round"] {
            assert_eq!(tool_bot_id(reference), None);
        }
    }
}
