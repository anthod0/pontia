use super::{Activity, ConversationService, ConversationUpdate, delivery::DeliveryMode};
use crate::messages::topics::{
    BotTopicSummary, CreateTopicInput, CreatedTopic, TopicListFilter, TopicListPage,
    TopicMessagesPage, TopicService, TopicStatus, UpdateTopicInput,
};
use pontia_agent_control::SendMode;
use pontia_core::Result;
use tokio::sync::oneshot;

#[derive(serde::Serialize, sqlx::FromRow)]
pub struct ActiveTopic {
    pub id: String,
    pub title: String,
    pub last_activity_at: String,
    pub summary: Option<String>,
    pub summary_updated_at: Option<String>,
    #[sqlx(skip)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_snippet: Option<String>,
}

#[derive(sqlx::FromRow)]
struct ActiveTopicRow {
    #[sqlx(flatten)]
    topic: ActiveTopic,
    latest_kind: Option<crate::messages::MessageKind>,
    latest_content: Option<String>,
}

const TOOL_TOPIC_SELECT: &str = "SELECT t.id, t.title, t.last_activity_at, t.summary, t.summary_updated_at,
                t.last_activity_ms, t.archived_at, t.pinned, latest.kind AS latest_kind, latest.content AS latest_content
         FROM bot_topics t
         LEFT JOIN bot_messages latest ON latest.id = CASE WHEN t.summary IS NULL THEN coalesce(
             (SELECT tm.message_id FROM bot_topic_messages tm JOIN bot_messages m ON m.id=tm.message_id
              WHERE tm.topic_id=t.id AND m.kind='bot_reply'
              ORDER BY tm.message_timeline_ms DESC, tm.message_id DESC LIMIT 1),
             (SELECT tm.message_id FROM bot_topic_messages tm WHERE tm.topic_id=t.id
              ORDER BY tm.message_timeline_ms DESC, tm.message_id DESC LIMIT 1)) END";

pub(crate) async fn load_active_topics(
    pool: &sqlx::SqlitePool,
    bot_id: &str,
) -> sqlx::Result<Vec<ActiveTopic>> {
    let sql = format!(
        "{TOOL_TOPIC_SELECT} WHERE t.bot_id=? AND t.status='open'
                      ORDER BY t.last_activity_ms DESC,t.id DESC"
    );
    let rows = sqlx::query_as::<_, ActiveTopicRow>(&sql)
        .bind(bot_id)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

impl From<ActiveTopicRow> for ActiveTopic {
    fn from(row: ActiveTopicRow) -> Self {
        let mut topic = row.topic;
        if let (Some(kind), Some(body)) = (row.latest_kind, row.latest_content) {
            const LIMIT: usize = 110;
            let mut snippet = crate::messages::summary(kind, &body, LIMIT + 1);
            if let Some((end, _)) = snippet.char_indices().nth(LIMIT) {
                snippet.replace_range(end.., "…");
            }
            topic.latest_snippet = Some(snippet);
        }
        topic
    }
}

impl ConversationService {
    pub async fn bot_topic_page(
        &self,
        bot_id: &str,
        filter: TopicListFilter,
        before: Option<&str>,
        limit: u32,
    ) -> Result<TopicListPage<ActiveTopic>> {
        use sqlx::FromRow;
        self.topics()
            .list_topic_rows(TOOL_TOPIC_SELECT, bot_id, filter, before, limit, |row| {
                ActiveTopicRow::from_row(row).map(Into::into)
            })
            .await
    }

    pub async fn set_topic_summary(&self, session: &str, summary: &str) -> Result<()> {
        let (bot, topic) = self
            .topic_owner(session)
            .await?
            .ok_or_else(crate::messages::topics::topic_session_required)?;
        let mut conn = self.control.db().acquire().await?;
        crate::messages::topics::set_session_summary(&mut conn, &bot, &topic, session, summary)
            .await
    }

    pub(super) fn topics(&self) -> TopicService {
        TopicService::new(self.control.db())
    }

    pub async fn create_topic(
        &self,
        bot_id: &str,
        input: CreateTopicInput,
    ) -> Result<CreatedTopic> {
        let service = self.clone();
        let bot = bot_id.to_owned();
        let (ready, response) = oneshot::channel();
        let worker =
            tokio::spawn(async move { service.create_and_deliver_topic(&bot, input, ready).await });
        if let Ok(created) = response.await {
            return Ok(created);
        }
        worker.await.map_err(|error| {
            pontia_core::Error::Domain(format!("Topic creation task failed: {error}"))
        })?
    }

    async fn create_and_deliver_topic(
        &self,
        bot_id: &str,
        input: CreateTopicInput,
        ready: oneshot::Sender<CreatedTopic>,
    ) -> Result<CreatedTopic> {
        self.records.get(bot_id).await?;
        let activity = self.activity(bot_id);
        let _lifecycle = activity.topic_lifecycle.read().await;
        let recording = activity.recording.lock().await;
        let mut created = self.topics().create_topic(bot_id, input).await?;
        let topic = &created.topic;
        // Reserve the first input before publishing the topic to chat subscribers.
        let target = self.target_activity(bot_id, Some(&topic.id));
        let delivery = target.delivery.lock().await;
        activity.notify(ConversationUpdate::TopicChanged {
            topic_id: topic.id.clone(),
        });
        let source = match (&topic.root_message_id, &topic.root_summary) {
            (Some(root), Some(summary)) => {
                format!("Root message ID: {root}\nRoot summary: {summary:?}")
            }
            _ if created.first_message.is_some() => {
                "Created directly with a user message for the Topic Bot.".into()
            }
            _ => "Created directly without a first message.".into(),
        };
        self.notify_system(
            bot_id,
            &format!("topic-created:{}", topic.id),
            format!(
                "Topic created: {id}\nTitle: {:?}\n{source}\n\
                 For later requests, progress, or results related to this topic, send the details with \
                 `pontia bot topic send --topic-id {id}` and tell the user which topic is following up. \
                 The Topic Bot takes over on receipt. Do not assign the work again.",
                topic.title,
                id = topic.id,
            ),
        );
        drop(recording);
        if let Some(message) = created.first_message.take() {
            let recording = target.recording.lock().await;
            self.deliver_recorded_input(bot_id, &target, message, recording, Some(delivery))
                .await?;
            created.topic = self.topics().summary(bot_id, &topic.id).await?;
        } else {
            if topic.root_message_id.is_none() {
                let _ = ready.send(created.clone());
            }
            if let Err(error) = self.wake_created_topic(topic, &source, &target).await {
                tracing::warn!(bot_id, topic_id = %topic.id, %error, "Could not deliver Topic creation notice");
            }
        }
        Ok(created)
    }

    async fn wake_created_topic(
        &self,
        topic: &BotTopicSummary,
        source: &str,
        activity: &Activity,
    ) -> Result<()> {
        let main_state: String = sqlx::query_scalar(
            "SELECT coalesce(s.state, 'offline') FROM bots b
             LEFT JOIN sessions s ON s.session_id=b.current_session_id WHERE b.bot_id=?",
        )
        .bind(&topic.bot_id)
        .fetch_one(&self.control.db())
        .await?;
        let helpers: Vec<String> = sqlx::query_scalar(
            "SELECT coalesce(s.title, s.session_id) FROM bot_helpers h JOIN sessions s USING(session_id)
             WHERE h.bot_id=? AND h.reference GLOB 'helper:*' AND s.state='busy'
             ORDER BY s.session_id",
        )
        .bind(&topic.bot_id)
        .fetch_all(&self.control.db())
        .await?;
        let mut notice = format!(
            "Source: System Notification\nTopic created: {}\nTitle: {:?}\n{source}\nMain Bot status: {main_state}\nRunning helpers (for reference):",
            topic.id, topic.title
        );
        if helpers.is_empty() {
            notice.push_str(" none");
        }
        for title in helpers {
            notice.push_str(&format!("\n- {title:?} (busy)"));
        }
        notice.push_str("\n\n");
        notice.push_str(crate::handoff::TOPIC_CREATION_GREETING);
        if main_state == "busy" && topic.root_message_id.is_some() {
            notice.push_str(
                " In your greeting, you may mention that the main Bot is busy and may be handling \
                 the root message or preparing to assign a helper.",
            );
        }
        self.deliver_notification_locked(
            &topic.bot_id,
            activity,
            &notice,
            DeliveryMode::StartIfNeeded(SendMode::Immediate),
            None,
        )
        .await?;
        Ok(())
    }

    pub async fn update_topic(
        &self,
        bot: &str,
        id: &str,
        input: UpdateTopicInput,
    ) -> Result<BotTopicSummary> {
        let main = self.activity(bot);
        let _lifecycle = main.topic_lifecycle.read().await;
        let activity = self.target_activity(bot, Some(id));
        let _delivery = activity.delivery.lock().await;
        let _recording = activity.recording.lock().await;
        let archiving = input.status == Some(TopicStatus::Archived);
        if archiving {
            input
                .title
                .as_deref()
                .map(crate::messages::topics::validated_title)
                .transpose()?;
            self.close_topic_session(bot, id).await?;
        }
        let (topic, status_changed) = self
            .topics()
            .update_topic_with_status_change(bot, id, input, self.schedules)
            .await?;
        activity.notify(ConversationUpdate::TopicChanged {
            topic_id: topic.id.clone(),
        });
        if archiving {
            activity.notify(ConversationUpdate::TopicActivity {
                topic_id: topic.id.clone(),
                work_status: topic.work_status.clone(),
            });
        }
        if status_changed {
            let action = match topic.status {
                TopicStatus::Archived => "archived",
                TopicStatus::Open => "reopened",
            };
            let mut notice = format!("Topic {action}: {id}\nTitle: {:?}", topic.title);
            if archiving && let Some(summary) = &topic.summary {
                notice.push_str(&format!("\nFinal summary: {summary:?}"));
            }
            self.notify_system(
                bot,
                &format!("topic-{action}:{id}:{}", uuid::Uuid::now_v7()),
                notice,
            );
        }
        Ok(topic)
    }

    pub async fn topic_work_status(
        &self,
        bot: &str,
        topic: &str,
    ) -> Result<crate::messages::topics::TopicWorkStatus> {
        self.topics().work_status(bot, topic).await
    }

    pub async fn list_topics(
        &self,
        bot_id: &str,
        filter: TopicListFilter,
        before: Option<&str>,
        limit: u32,
    ) -> Result<TopicListPage> {
        self.records.get(bot_id).await?;
        self.topics()
            .list_topics(bot_id, filter, before, limit)
            .await
    }

    pub async fn topic_messages_page(
        &self,
        bot_id: &str,
        topic_id: &str,
        before: Option<&str>,
        around: Option<&str>,
        limit: u32,
    ) -> Result<TopicMessagesPage> {
        self.topics()
            .topic_messages_page(bot_id, topic_id, before, around, limit)
            .await
    }
}
