mod render;

use std::collections::HashSet;

use pontia_agent_control::{ControlQueryService, LaunchableAgentProfile};
use pontia_core::delivery::DeliveryTarget;
use pontia_core::domain::SessionState;
use pontia_workflow::{WorkflowDetailView, WorkflowQueryService};
use sqlx::SqlitePool;

use crate::{
    identity::BotRole,
    memory::Memory,
    messages::{BotMessage, MESSAGE_COLUMNS},
    user::UserService,
};

pub use render::estimate_tokens;
pub(crate) use render::user_edited_notice;

#[derive(sqlx::FromRow)]
struct HistoryMessage {
    #[sqlx(flatten)]
    message: BotMessage,
    #[sqlx(json)]
    related_to: Vec<String>,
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

    pub(crate) async fn topic_instructions(
        &self,
        topic: &str,
        title: &str,
        current: Option<&str>,
    ) -> Result<String, Error> {
        let history: Vec<(String, String)> = sqlx::query_as(
            "SELECT kind,content FROM (SELECT m.kind,m.content,m.timeline_ms,m.id
             FROM bot_topic_messages tm JOIN bot_messages m ON m.id=tm.message_id
             WHERE tm.topic_id=? AND m.id IS NOT ? AND m.status='normal'
             ORDER BY tm.membership='root' DESC,m.timeline_ms DESC,m.id DESC LIMIT 25)
             ORDER BY timeline_ms,id",
        )
        .bind(topic)
        .bind(current)
        .fetch_all(&self.pool)
        .await?;
        let mut instructions = format!(
            "You are the Topic Bot for {topic}. Reply to the user with `pontia bot send-to-user`.\n\nTopic title\n{}User preferences\n{}Historical conversation\n",
            render::data(title),
            render::data(&self.user.read_for_handoff().await?)
        );
        for (kind, content) in history {
            instructions.push_str(&kind);
            instructions.push('\n');
            instructions.push_str(&render::data(&content));
        }
        Ok(instructions)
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
        let user = self.user.read_for_handoff().await?;
        let mut workspaces = self.queries.list_workspaces().await?;
        workspaces.sort_by(|a, b| a.workspace_id.cmp(&b.workspace_id));
        // Memory timestamps are UTC RFC 3339 with optional fractional seconds.
        // Pad that fraction for ordering without SQLite's millisecond rounding.
        let memories: Vec<Memory> = sqlx::query_as(
            "SELECT * FROM bot_memories WHERE archived = 0
             ORDER BY substr(created_at, 1, 19) DESC,
                 substr(rtrim(substr(created_at, 21), 'Z') || '000000000', 1, 9) DESC,
                 id DESC LIMIT 30",
        )
        .fetch_all(&self.pool)
        .await?;
        let messages: Vec<HistoryMessage> = sqlx::query_as(
            &format!("SELECT {MESSAGE_COLUMNS}, (SELECT json_group_array(target_id ORDER BY target_id) FROM bot_message_links
                            WHERE message_id = m.id AND (m.kind = 'bot_reply' OR m.link_source = 'bot')) AS related_to
             FROM bot_messages m WHERE bot_id = ? AND {visible}
             AND id NOT IN (SELECT value FROM json_each(?))
             ORDER BY created_at DESC, id DESC LIMIT 25", visible=pontia_storage_sqlite::repositories::bot_messages::VISIBLE_WITHOUT_TOPIC_REPLIES),
        )
        .bind(bot_id)
        .bind(serde_json::json!(pending_message_ids).to_string())
        .fetch_all(&self.pool)
        .await?;
        let todos: Vec<OpenTodo> = sqlx::query_as(
            &format!("SELECT m.id, t.opened_at AS created_at, m.kind, t.opened_by, m.content, count(*) OVER () AS total
             FROM bot_messages m JOIN bot_todos t ON t.message_id = m.id
             WHERE m.bot_id = ? AND t.state = 'open' AND {visible} ORDER BY t.opened_at DESC, m.id DESC LIMIT 20",visible=pontia_storage_sqlite::repositories::bot_messages::VISIBLE_WITHOUT_TOPIC_REPLIES),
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
        let active_helper_ids = helpers
            .iter()
            .map(|helper| helper.session_id.as_str())
            .collect::<Vec<_>>();
        let helper_replies: Vec<HelperReply> = sqlx::query_as(
            "SELECT session_id, last_reply_summary AS summary, last_reply_at AS created_at
             FROM bot_helpers
             WHERE bot_id = ? AND session_id IS NOT NULL
               AND last_reply_summary IS NOT NULL AND last_reply_at IS NOT NULL
               AND (session_id IN (SELECT value FROM json_each(?))
                    OR julianday(last_reply_at) >= julianday('now', '-2 hours'))
             ORDER BY last_reply_at DESC, session_id DESC LIMIT 30",
        )
        .bind(bot_id)
        .bind(serde_json::json!(active_helper_ids).to_string())
        .fetch_all(&self.pool)
        .await?;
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
            bot_id,
            pontia_agent_control::queries::TimePage::Latest,
            20,
            None,
        )
        .await?;
        let (mut text, included) = render::document(
            &user,
            description.as_deref(),
            &workspaces,
            default_workspace_id,
            &self.roots,
            &memories,
            profiles,
            &helpers,
            &helper_replies,
            &workflows,
            &messages,
            &todos,
        );
        render::peer_context(&mut text, &peers, &recent);
        Ok((text, included))
    }
}
