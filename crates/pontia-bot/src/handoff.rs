mod render;

use std::collections::HashSet;

use pontia_agent_control::{ControlQueryService, LaunchableAgentProfile, WorkspaceView};
use pontia_core::delivery::DeliveryTarget;
use pontia_core::domain::SessionState;
use pontia_workflow::{WorkflowDetailView, WorkflowQueryService};
use sqlx::SqlitePool;

use crate::{
    identity::BotRole,
    memory::Memory,
    messages::{BotMessage, MESSAGE_COLUMNS, VISIBLE_WITHOUT_TOPIC_REPLIES},
    user::UserService,
};

pub use render::estimate_tokens;
pub(crate) use render::user_edited_notice;

pub(crate) const TOPIC_CREATION_GREETING: &str = "On the topic creation notice, send the user one brief greeting with `pontia bot send-to-user`. \
You may ask whether to begin. Wait for the user's first message in this topic before assigning \
helpers or executing any task. The root message and imported history are background.";

struct SharedContext {
    user: String,
    workspaces: Vec<WorkspaceView>,
    memories: Vec<Memory>,
}

#[derive(sqlx::FromRow)]
struct HistoryMessage {
    #[sqlx(flatten)]
    message: BotMessage,
    #[sqlx(json)]
    related_to: Vec<String>,
    #[sqlx(default)]
    membership: Option<String>,
}

#[derive(sqlx::FromRow)]
struct OpenTodo {
    id: String,
    created_at: String,
    kind: crate::messages::MessageKind,
    opened_by: String,
    content: String,
    total: i64,
}

/// Trusted Bot associations and Agent Control state, supplied by helper orchestration.
#[derive(Clone, Debug)]
pub struct HelperContext {
    pub bot_id: String,
    pub session_id: String,
    pub role: BotRole,
    pub workspace_id: Option<String>,
    pub description: Option<String>,
    pub state: SessionState,
    pub initial_instruction_summary: Option<String>,
    pub last_instruction_summary: Option<String>,
    pub last_instruction_at: Option<String>,
}

#[derive(sqlx::FromRow)]
struct HelperReply {
    session_id: String,
    summary: String,
    created_at: String,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    User(#[from] crate::user::Error),
    #[error(transparent)]
    Control(#[from] pontia_core::Error),
    #[error(transparent)]
    Storage(#[from] sqlx::Error),
    #[error(transparent)]
    Workflow(#[from] pontia_workflow::Error),
    #[error("Workflow queries are not configured for Bot handoff")]
    WorkflowQueriesUnavailable,
}

#[derive(Clone)]
pub struct HandoffService {
    pool: SqlitePool,
    user: UserService,
    queries: ControlQueryService,
    workflows: Option<WorkflowQueryService>,
    roots: Vec<pontia_config::WorkspaceRootConfig>,
}

impl HandoffService {
    pub fn new(
        pool: SqlitePool,
        user: UserService,
        queries: ControlQueryService,
        roots: Vec<pontia_config::WorkspaceRootConfig>,
    ) -> Self {
        Self {
            pool,
            user,
            queries,
            workflows: None,
            roots,
        }
    }

    async fn shared_context(&self) -> Result<SharedContext, Error> {
        let user = self.user.read_for_handoff().await?;
        let mut workspaces = self.queries.list_workspaces().await?;
        workspaces.sort_by(|a, b| a.workspace_id.cmp(&b.workspace_id));
        // Memory timestamps are UTC RFC 3339 with optional fractional seconds.
        // Pad that fraction for ordering without SQLite's millisecond rounding.
        let mut tx = self.pool.begin().await?;
        let mut memories: Vec<Memory> = sqlx::query_as(
            "SELECT * FROM bot_memories WHERE archived = 0 AND kind <> 'preference'
             ORDER BY substr(created_at, 1, 19) DESC,
                 substr(rtrim(substr(created_at, 21), 'Z') || '000000000', 1, 9) DESC,
                 id DESC LIMIT 30",
        )
        .fetch_all(&mut *tx)
        .await?;
        let preferences: Vec<Memory> = sqlx::query_as(
            "SELECT * FROM bot_memories WHERE archived = 0 AND kind = 'preference' ORDER BY id",
        )
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        memories.extend(preferences);
        Ok(SharedContext {
            user,
            workspaces,
            memories,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn topic_instructions(
        &self,
        bot: &crate::records::Bot,
        topic: &str,
        title: &str,
        current: Option<&str>,
        helpers: &[HelperContext],
        profiles: &[LaunchableAgentProfile],
        default_workspace_id: &str,
    ) -> Result<(String, HashSet<String>), Error> {
        let shared = self.shared_context().await?;
        let mut text = render::shared_document(
            render::Role::Topic {
                id: topic,
                title,
                description: bot.description.as_deref(),
            },
            &shared.user,
            &shared.workspaces,
            default_workspace_id,
            &self.roots,
            &shared.memories,
            profiles,
        );
        let history: Vec<HistoryMessage> = sqlx::query_as(&format!(
            "WITH history AS NOT MATERIALIZED (
                SELECT tm.membership, tm.message_id, tm.message_timeline_ms
                FROM bot_topic_messages tm JOIN bot_messages m ON m.id=tm.message_id
                WHERE tm.topic_id=? AND m.bot_id=? AND m.status='normal' AND m.id IS NOT ?
             ), replies AS (
                SELECT * FROM history WHERE membership='reply' ORDER BY message_timeline_ms DESC,message_id DESC LIMIT 25
             ), selected AS (
                SELECT * FROM history WHERE membership IN ('root','context') UNION ALL SELECT * FROM replies
             )
             SELECT {MESSAGE_COLUMNS}, h.membership,
                (SELECT json_group_array(target_id ORDER BY target_id) FROM bot_message_links
                 WHERE message_id=m.id AND (m.kind='bot_reply' OR m.link_source='bot')) AS related_to
             FROM selected h JOIN bot_messages m ON m.id=h.message_id
             ORDER BY (h.membership='root') DESC,h.message_timeline_ms DESC,h.message_id DESC"
        ))
        .bind(topic)
        .bind(&bot.bot_id)
        .bind(current)
        .fetch_all(&self.pool)
        .await?;
        let todos: Vec<OpenTodo> = sqlx::query_as("SELECT m.id,t.opened_at AS created_at,m.kind,t.opened_by,m.content,count(*) OVER () AS total
            FROM bot_topic_messages tm JOIN bot_todos t USING(message_id) JOIN bot_messages m ON m.id=t.message_id
            WHERE tm.topic_id=? AND t.state='open' ORDER BY t.opened_at DESC,m.id DESC LIMIT 20")
            .bind(topic).fetch_all(&self.pool).await?;
        render::open_todos(&mut text, &todos);
        let helpers: Vec<_> = helpers
            .iter()
            .filter(|h| h.state != SessionState::Exited)
            .collect();
        let replies = self
            .helper_replies(&bot.bot_id, Some(topic), &helpers)
            .await?;
        render::helper_sections(&mut text, &helpers, &replies);
        if let Some(service) = &self.workflows {
            let workflows = service
                .list_unfinished_workflows(20, &DeliveryTarget::bot_topic(&bot.bot_id, topic), &[])
                .await?;
            text.push_str(&render::unfinished_workflows(&workflows));
        }
        let recent = crate::conversation::peer::peer_page(
            &self.pool,
            crate::conversation::peer::PeerScope::Topic {
                bot: &bot.bot_id,
                topic,
            },
            pontia_agent_control::queries::TimePage::Latest,
            20,
            None,
        )
        .await?;
        render::topic_coordination(&mut text, &recent);
        let (chat, included) = render::chat_section(
            "## Topic history\n\nHistorical conversation only. Current input is delivered separately.\n\n",
            &history,
        );
        text.push_str(&chat);
        Ok((text, included))
    }

    async fn helper_replies(
        &self,
        bot_id: &str,
        topic: Option<&str>,
        helpers: &[&HelperContext],
    ) -> Result<Vec<HelperReply>, Error> {
        let active_helper_ids = helpers
            .iter()
            .map(|helper| helper.session_id.as_str())
            .collect::<Vec<_>>();
        Ok(sqlx::query_as(
            "SELECT session_id, last_reply_summary AS summary, last_reply_at AS created_at
             FROM bot_helpers
             WHERE bot_id = ? AND (? IS NULL OR initiator_topic_id=?) AND session_id IS NOT NULL
               AND last_reply_summary IS NOT NULL AND last_reply_at IS NOT NULL
               AND (session_id IN (SELECT value FROM json_each(?))
                    OR julianday(last_reply_at) >= julianday('now', '-2 hours'))
             ORDER BY last_reply_at DESC, session_id DESC LIMIT 30",
        )
        .bind(bot_id)
        .bind(topic)
        .bind(topic)
        .bind(serde_json::json!(active_helper_ids).to_string())
        .fetch_all(&self.pool)
        .await?)
    }

    pub fn with_workflows(mut self, workflows: WorkflowQueryService) -> Self {
        self.workflows = Some(workflows);
        self
    }

    /// Reads historical context only. Deliver the current input separately, including retries.
    /// The caller supplies helper associations and launchable helper Profiles; native
    /// conversations are never queried.
    pub async fn generate(
        &self,
        bot_id: &str,
        helpers: &[HelperContext],
        profiles: &[LaunchableAgentProfile],
        default_workspace_id: &str,
    ) -> Result<String, Error> {
        self.generate_for_input(bot_id, helpers, profiles, &[], default_workspace_id)
            .await
            .map(|(text, _)| text)
    }

    pub(crate) async fn generate_for_input(
        &self,
        bot_id: &str,
        helpers: &[HelperContext],
        profiles: &[LaunchableAgentProfile],
        pending_message_ids: &[String],
        default_workspace_id: &str,
    ) -> Result<(String, HashSet<String>), Error> {
        let description: Option<String> =
            sqlx::query_scalar("SELECT description FROM bots WHERE bot_id = ?")
                .bind(bot_id)
                .fetch_optional(&self.pool)
                .await?
                .ok_or_else(|| pontia_core::Error::NotFound(format!("Bot {bot_id} not found")))?;
        let shared = self.shared_context().await?;
        let messages: Vec<HistoryMessage> = sqlx::query_as(
            &format!("SELECT {MESSAGE_COLUMNS}, (SELECT json_group_array(target_id ORDER BY target_id) FROM bot_message_links
                            WHERE message_id = m.id AND (m.kind = 'bot_reply' OR m.link_source = 'bot')) AS related_to
             FROM bot_messages m WHERE bot_id = ? AND {VISIBLE_WITHOUT_TOPIC_REPLIES}
             AND id NOT IN (SELECT value FROM json_each(?))
             ORDER BY created_at DESC, id DESC LIMIT 25"),
        )
        .bind(bot_id)
        .bind(serde_json::json!(pending_message_ids).to_string())
        .fetch_all(&self.pool)
        .await?;
        let todos: Vec<OpenTodo> = sqlx::query_as(
            &format!("SELECT m.id, t.opened_at AS created_at, m.kind, t.opened_by, m.content, count(*) OVER () AS total
             FROM bot_messages m JOIN bot_todos t ON t.message_id = m.id
             WHERE m.bot_id = ? AND t.state = 'open' AND {VISIBLE_WITHOUT_TOPIC_REPLIES} ORDER BY t.opened_at DESC, m.id DESC LIMIT 20"),
        ).bind(bot_id).fetch_all(&self.pool).await?;
        let mut helpers: Vec<_> = helpers
            .iter()
            .filter(|helper| {
                helper.bot_id == bot_id
                    && matches!(helper.role, BotRole::Helper | BotRole::Retrieval)
                    && helper.state != SessionState::Exited
            })
            .collect();
        helpers.sort_by(|a, b| a.session_id.cmp(&b.session_id));
        let helper_replies = self.helper_replies(bot_id, None, &helpers).await?;
        let workflows = self
            .workflows
            .as_ref()
            .ok_or(Error::WorkflowQueriesUnavailable)?;
        let target = DeliveryTarget::Application {
            application_id: "bot".into(),
            target_id: bot_id.into(),
        };
        let mut bot_sessions = Vec::new();
        for session_id in self.queries.list_owned_sessions("bot").await? {
            let ownership = self
                .queries
                .session_ownership(&session_id)
                .await?
                .ok_or_else(|| {
                    pontia_core::Error::NotFound(format!(
                        "ownership for Bot Session {session_id} not found"
                    ))
                })?;
            if crate::conversation::main_session_bot_id(&ownership) == Some(bot_id) {
                bot_sessions.push(session_id);
            }
        }
        let workflows: Vec<WorkflowDetailView> = workflows
            .list_unfinished_workflows(20, &target, &bot_sessions)
            .await?;
        let peers: Vec<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT bot_id, name, description FROM bots WHERE bot_id <> ? ORDER BY name, bot_id",
        )
        .bind(bot_id)
        .fetch_all(&self.pool)
        .await?;
        let recent = crate::conversation::peer::peer_page(
            &self.pool,
            crate::conversation::peer::PeerScope::OtherBots(bot_id),
            pontia_agent_control::queries::TimePage::Latest,
            20,
            None,
        )
        .await?;
        let (mut text, included) = render::document(
            &shared.user,
            description.as_deref(),
            &shared.workspaces,
            default_workspace_id,
            &self.roots,
            &shared.memories,
            profiles,
            &helpers,
            &helper_replies,
            &workflows,
            &messages,
            &todos,
        );
        let topics = crate::conversation::topics::load_active_topics(&self.pool, bot_id).await?;
        render::active_topics(&mut text, &topics);
        render::peer_context(&mut text, &peers, &recent);
        Ok((text, included))
    }
}
