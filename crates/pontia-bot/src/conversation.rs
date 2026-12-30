use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use pontia_agent_control::{AgentControl, SessionOwnership};
use pontia_core::{Error, Result, delivery::source_message};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex as AsyncMutex, broadcast};

use crate::{
    delivery::BotInputDelivery,
    handoff::HandoffService,
    identity::{BotAccess, BotIdentity, BotRole, IdentityError},
    messages::{BotMessage, MessageService},
    records::{Bot, BotConfiguration, BotService, CreateError},
    session_reference::BotSessionRef,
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
pub use generation::GenerationLimits;
mod bookmarks;
pub(crate) mod failures;
mod sessions;
pub(crate) mod timeline;
mod todos;
mod topic_sessions;
pub(crate) mod topics;
pub use timeline::{NOTICE_EVENTS, TimelinePage, WorkflowEntry};

const APPLICATION_ID: &str = "bot";

pub fn workflow_delivery_target(
    ownership: &SessionOwnership,
) -> Option<pontia_core::delivery::DeliveryTarget> {
    use pontia_core::delivery::DeliveryTarget;
    let reference = BotSessionRef::from_ownership(ownership)?;
    match reference.role {
        BotRole::Bot => Some(DeliveryTarget::bot(reference.bot_id)),
        BotRole::Topic => Some(DeliveryTarget::bot_topic(
            reference.bot_id,
            reference.topic_id?,
        )),
        _ => None,
    }
}

pub fn main_session_bot_id(ownership: &SessionOwnership) -> Option<&str> {
    let reference = BotSessionRef::from_ownership(ownership)?;
    (reference.role == BotRole::Bot).then_some(reference.bot_id)
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub enum Locale {
    #[default]
    #[serde(rename = "en")]
    En,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "ja")]
    Ja,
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
    TopicChanged {
        topic_id: String,
    },
    TopicActivityChanged {
        topic_id: String,
    },
    TopicActivity {
        topic_id: String,
        work_status: crate::messages::topics::TopicWorkStatus,
    },
    Typing,
    Changed,
    Reset,
    Message {
        message: BotMessage,
    },
}

struct Activity {
    topic_id: Option<String>,
    topic_lifecycle: tokio::sync::RwLock<()>,
    topics: Mutex<HashMap<String, Arc<Activity>>>,
    recording: AsyncMutex<()>,
    delivery: AsyncMutex<()>,
    reply: AsyncMutex<()>,
    pending_inputs: Mutex<HashSet<String>>,
    handoff_messages: Mutex<Option<(String, HashSet<String>)>>,
    updates: broadcast::Sender<ConversationUpdate>,
    switch_failure: Mutex<(u64, Option<generation::SwitchFailure>)>,
    generation_failure: Mutex<Option<(Option<String>, pontia_core::domain::FailureInfo)>>,
}

impl Default for Activity {
    fn default() -> Self {
        Self {
            topic_id: None,
            topic_lifecycle: Default::default(),
            topics: Default::default(),
            recording: AsyncMutex::default(),
            delivery: AsyncMutex::default(),
            reply: AsyncMutex::default(),
            pending_inputs: Mutex::default(),
            handoff_messages: Mutex::default(),
            updates: broadcast::channel(64).0,
            switch_failure: Mutex::default(),
            generation_failure: Mutex::default(),
        }
    }
}

impl Activity {
    fn notify(&self, update: ConversationUpdate) {
        let update = match (&self.topic_id, update) {
            (Some(topic_id), ConversationUpdate::Changed) => {
                ConversationUpdate::TopicActivityChanged {
                    topic_id: topic_id.clone(),
                }
            }
            (Some(topic_id), message @ ConversationUpdate::Message { .. }) => {
                let _ = self.updates.send(message);
                ConversationUpdate::TopicActivityChanged {
                    topic_id: topic_id.clone(),
                }
            }
            (_, update) => update,
        };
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
    #[serde(skip)]
    pub(crate) timeline_ms: i64,
    pub session_id: Option<String>,
    pub turn_id: Option<String>,
    #[sqlx(json)]
    pub failure: pontia_core::domain::FailureInfo,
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
    pub topic_summary: Option<String>,
    pub message: String,
    #[serde(deserialize_with = "deserialize_thread")]
    pub thread: ReplyThread,
    #[serde(default)]
    pub attach_user_messages: Vec<String>,
    #[serde(default)]
    pub todo: bool,
    #[serde(default)]
    pub resolve_todos: Vec<String>,
}

pub enum ReplyThread {
    None,
    Target(String),
}

fn deserialize_thread<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<ReplyThread, D::Error> {
    Ok(match Option::<String>::deserialize(deserializer)? {
        Some(id) => ReplyThread::Target(id),
        None => ReplyThread::None,
    })
}

pub struct SentReply {
    pub message: BotMessage,
    pub resolved: Vec<String>,
    pub already_resolved: Vec<String>,
}

pub type TargetInvalidationHook =
    for<'a> fn(
        &'a mut sqlx::SqliteConnection,
        &'a str,
        Option<&'a str>,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>>;

#[derive(Clone)]
pub struct ConversationService {
    control: AgentControl,
    on_target_invalidated: Option<TargetInvalidationHook>,
    target_changes: Option<Arc<tokio::sync::Notify>>,
    helper_transfers: broadcast::Sender<(String, Option<String>)>,
    notices: broadcast::Sender<crate::system_notices::BotNotice>,
    records: BotService,
    messages: MessageService,
    handoff: HandoffService,
    workflows: Option<pontia_workflow::WorkflowQueryService>,
    default_workspace: Option<PathBuf>,
    pub(crate) lifecycle: Arc<AsyncMutex<()>>,
    activity: Arc<Mutex<HashMap<String, Arc<Activity>>>>,
    tool_addr: std::net::SocketAddr,
    generation_limits: GenerationLimits,
}

pub async fn session_bot_id(
    pool: &sqlx::SqlitePool,
    session: &str,
    ownership: &SessionOwnership,
) -> Result<Option<String>> {
    match BotSessionRef::from_ownership(ownership) {
        Some(reference) if matches!(reference.role, BotRole::Helper | BotRole::Retrieval) => {
            crate::helpers::helper_bot(pool, session).await
        }
        reference => Ok(reference.map(|r| r.bot_id.to_owned())),
    }
}

impl ConversationService {
    pub fn new(
        control: AgentControl,
        user_home: Option<PathBuf>,
        roots: Vec<pontia_config::WorkspaceRootConfig>,
    ) -> Self {
        let pool = control.db();
        let records = BotService::new(pool.clone(), control.pontia_home(), control.clients());
        Self {
            on_target_invalidated: None,
            target_changes: None,
            helper_transfers: broadcast::channel(256).0,
            notices: broadcast::channel(1024).0,
            records,
            messages: MessageService::new(pool.clone()),
            handoff: HandoffService::new(pool, control.queries(), roots),
            workflows: None,
            default_workspace: user_home.map(|path| path.join("Pontia")),
            control,
            lifecycle: Arc::default(),
            activity: Arc::default(),
            tool_addr: ([127, 0, 0, 1], 8080).into(),
            generation_limits: GenerationLimits::default(),
        }
    }

    pub fn with_target_invalidation(mut self, hook: TargetInvalidationHook) -> Self {
        self.on_target_invalidated = Some(hook);
        self
    }

    pub fn with_target_change_notify(mut self, notify: Arc<tokio::sync::Notify>) -> Self {
        self.target_changes = Some(notify);
        self
    }

    pub fn with_workflows(mut self, workflows: pontia_workflow::WorkflowQueryService) -> Self {
        self.handoff = self.handoff.with_workflows(workflows.clone());
        self.workflows = Some(workflows);
        self
    }

    pub fn workflows(&self) -> Option<&pontia_workflow::WorkflowQueryService> {
        self.workflows.as_ref()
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

    pub async fn create_bot(
        &self,
        configuration: BotConfiguration,
        locale: Locale,
    ) -> std::result::Result<Bot, CreateError> {
        let bot = self.records.create(configuration).await?;
        let service = self.clone();
        let bot_id = bot.bot_id.clone();
        tokio::spawn(async move {
            let language = match locale {
                Locale::En => "English",
                Locale::ZhCn => "Simplified Chinese",
                Locale::Ja => "Japanese",
            };
            let body = format!(
                "You were just created. Send the user a brief, natural greeting in {language} with `pontia bot send-to-user --no-thread`."
            );
            if let Err(error) = service
                .deliver_input(&bot_id, &source_message("system_notification", &[], &body))
                .await
            {
                tracing::warn!(bot_id, %error, "Could not deliver Bot creation notice");
            }
        });
        Ok(bot)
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

    pub(crate) fn helper_activity_changed(&self, bot: &str, topic: Option<&str>) {
        let _ = self
            .helper_transfers
            .send((bot.to_owned(), topic.map(str::to_owned)));
        self.target_activity(bot, topic)
            .notify(ConversationUpdate::Changed);
    }

    fn target_activity(&self, bot: &str, topic: Option<&str>) -> Arc<Activity> {
        let main = self.activity(bot);
        let Some(id) = topic else { return main };
        let mut topics = main.topics.lock().unwrap();
        topics.retain(|_, activity| {
            Arc::strong_count(activity) > 1 || activity.handoff_messages.lock().unwrap().is_some()
        });
        topics
            .entry(id.to_owned())
            .or_insert_with(|| {
                Arc::new(Activity {
                    topic_id: Some(id.to_owned()),
                    updates: main.updates.clone(),
                    ..Default::default()
                })
            })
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
        let notices = failures::page(
            &self.control.db(),
            bot_id,
            None,
            pontia_agent_control::queries::TimePage::Latest,
            u32::MAX,
            None,
        )
        .await?;
        let status = self.work_status(&bot, &activity).await?;
        Ok(Conversation {
            bot,
            messages,
            notices,
            status,
        })
    }

    async fn active_helper(&self, session_id: &str) -> Result<Option<(String, BotRole)>> {
        let row: Option<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT h.bot_id, h.reference, s.state FROM bot_helpers h
             LEFT JOIN sessions s ON s.session_id = h.session_id WHERE h.session_id = ?",
        )
        .bind(session_id)
        .fetch_optional(&self.control.db())
        .await?;
        let Some((bot_id, reference, state)) = row else {
            return Ok(None);
        };
        if state.as_deref().is_none_or(|state| state == "exited") {
            return Err(Error::Conflict {
                code: "bot_session_required",
                message: "An active helper Session is required".into(),
            });
        }
        Ok(Some((bot_id, crate::helpers::helper_role(&reference)?)))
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
            .search(Some(bot_id), query, kind, before, limit)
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

    pub async fn require_conversation_session(
        &self,
        session: &str,
    ) -> Result<(String, Option<String>)> {
        match self.topic_owner(session).await? {
            Some((bot, topic)) => Ok((bot, Some(topic))),
            None => Ok((self.require_bot(session).await?.bot_id, None)),
        }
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

    pub async fn attach_to_thread(
        &self,
        session_id: &str,
        input: &crate::messages::ThreadAttachment,
    ) -> Result<()> {
        let (bot, topic) = self.require_conversation_session(session_id).await?;
        self.messages
            .attach_to_thread(&bot, topic.as_deref(), session_id, input)
            .await?;
        self.activity(&bot).notify(match topic {
            Some(topic_id) => ConversationUpdate::TopicChanged { topic_id },
            None => ConversationUpdate::Changed,
        });
        Ok(())
    }

    pub async fn acknowledge_reply(&self, session: &str) -> Result<()> {
        let (bot, topic) = self.require_conversation_session(session).await?;
        let changed =
            crate::messages::clear_no_reply(&self.control.db(), &bot, topic.as_deref(), session)
                .await?;
        if changed {
            let update = match topic {
                Some(topic_id) => ConversationUpdate::TopicChanged { topic_id },
                None => ConversationUpdate::Changed,
            };
            self.activity(&bot).notify(update);
        }
        Ok(())
    }

    pub async fn send_to_user(&self, request: ReplyRequest) -> Result<SentReply> {
        let (bot_id, topic) = self
            .require_conversation_session(&request.session_id)
            .await?;
        if request.input.topic_summary.is_some() && topic.is_none() {
            return Err(crate::messages::topics::topic_session_required());
        }
        if request.input.message.trim().is_empty() {
            return Err(Error::Domain("message cannot be empty".into()));
        }
        let activity = self.target_activity(&bot_id, topic.as_deref());
        let _guard = activity.reply.lock().await;
        if topic.is_none() {
            activity.notify(ConversationUpdate::Typing);
        }
        let mut progress = ReplyInProgress(&activity, None);
        let sent = self
            .messages
            .reply(
                &bot_id,
                topic.as_deref(),
                &request.session_id,
                &request.input,
            )
            .await?;
        if topic.is_some() || (!request.input.todo && request.input.resolve_todos.is_empty()) {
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
            if let Some((bot_id, _)) = self
                .topic_owner(session_id)
                .await
                .map_err(|_| IdentityError)?
            {
                return Ok(BotAccess {
                    role: BotRole::Topic,
                    bot_id: Some(bot_id),
                    workspace_id: None,
                });
            }
            if let Some(ownership) = self
                .control
                .queries()
                .session_ownership(session_id)
                .await
                .map_err(|_| IdentityError)?
                && BotSessionRef::from_ownership(&ownership)
                    .is_some_and(|r| r.role == BotRole::Dreaming)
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
                    bot_id: None,
                    workspace_id: None,
                });
            }
            if let Some((bot_id, role)) = self
                .active_helper(session_id)
                .await
                .map_err(|_| IdentityError)?
            {
                return Ok(BotAccess {
                    role,
                    bot_id: Some(bot_id),
                    workspace_id: None,
                });
            }
            let bot = self
                .bot_for_session(session_id)
                .await
                .map_err(|_| IdentityError)?
                .ok_or(IdentityError)?;
            Ok(BotAccess {
                role: BotRole::Bot,
                bot_id: Some(bot.bot_id),
                workspace_id: None,
            })
        })
    }
}
