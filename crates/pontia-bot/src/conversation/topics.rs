use super::{Activity, ConversationService, ConversationUpdate, delivery::DeliveryMode};
use crate::messages::topics::{
    BotTopicSummary, CreateTopicInput, CreatedTopic, TopicListFilter, TopicListPage,
    TopicMessagesPage, TopicService, TopicStatus, UpdateTopicInput,
};
use pontia_agent_control::SendMode;
use pontia_core::{Result, delivery::source_message};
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

fn active_topic_query(caller: &str) -> sqlx::QueryBuilder<'_, sqlx::Sqlite> {
    let mut query = sqlx::QueryBuilder::new("SELECT t.bot_id, b.name AS bot_name, t.id, t.title, t.last_activity_at, t.summary, t.summary_updated_at,
                t.last_activity_ms, t.archived_at, t.pinned, latest.kind AS latest_kind, latest.content AS latest_content
         FROM bot_topics t JOIN bots b ON b.bot_id=t.bot_id
         LEFT JOIN bot_messages latest ON latest.id = CASE WHEN t.summary IS NULL AND t.bot_id=");
    query.push_bind(caller).push(" THEN coalesce(
             (SELECT tm.message_id FROM bot_topic_messages tm JOIN bot_messages m ON m.id=tm.message_id
              WHERE tm.topic_id=t.id AND m.kind='bot_reply'
              ORDER BY tm.message_timeline_ms DESC, tm.message_id DESC LIMIT 1),
             (SELECT tm.message_id FROM bot_topic_messages tm WHERE tm.topic_id=t.id
              ORDER BY tm.message_timeline_ms DESC, tm.message_id DESC LIMIT 1)) END");
    query
}

pub(crate) async fn load_active_topics(
    pool: &sqlx::SqlitePool,
    bot_id: &str,
) -> sqlx::Result<Vec<ActiveTopic>> {
    let rows = active_topic_query(bot_id)
        .push(" WHERE t.bot_id=")
        .push_bind(bot_id)
        .push(" AND t.status='open' ORDER BY t.last_activity_ms DESC,t.id DESC")
        .build_query_as::<ActiveTopicRow>()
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

#[derive(serde::Serialize)]
pub struct DiscoveredTopic {
    pub bot_id: String,
    pub bot_name: String,
    #[serde(flatten)]
    pub topic: ActiveTopic,
}

impl ConversationService {
    pub async fn bot_topic_page(
        &self,
        session: &str,
        all: bool,
        bot_id: Option<&str>,
        filter: TopicListFilter,
        before: Option<&str>,
        limit: u32,
    ) -> Result<TopicListPage<DiscoveredTopic>> {
        use sqlx::{FromRow, Row};
        let (caller, _) = self.require_conversation_session(session).await?;
        let bot_id = match (all, bot_id) {
            (true, Some(_)) => {
                return Err(pontia_core::Error::Domain(
                    "Choose either all or bot_id".into(),
                ));
            }
            (true, None) => None,
            (false, id) => Some(id.unwrap_or(&caller)),
        };
        self.topics()
            .list_topic_rows(
                active_topic_query(&caller),
                bot_id,
                filter,
                before,
                limit,
                |row| {
                    Ok(DiscoveredTopic {
                        bot_id: row.try_get("bot_id")?,
                        bot_name: row.try_get("bot_name")?,
                        topic: ActiveTopicRow::from_row(row)?.into(),
                    })
                },
            )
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
                 If any active helpers are working on this topic, use `pontia bot helper transfer` to move them to it.",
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
            "Topic created: {}\nTitle: {:?}\n{source}\nMain Bot status: {main_state}\nRunning helpers (for reference):",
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
            &source_message("system_notification", &[], &notice),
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
        self.update_topic_for_session(bot, id, input, None).await
    }

    pub async fn update_topic_for_session(
        &self,
        bot: &str,
        id: &str,
        input: UpdateTopicInput,
        topic_session: Option<&str>,
    ) -> Result<BotTopicSummary> {
        if input.status != Some(TopicStatus::Archived) {
            return self
                .apply_topic_update(bot, id, input, topic_session)
                .await
                .map(|(topic, _)| topic);
        }
        // Own the commit and its follow-up even if the HTTP request goes away.
        let service = self.clone();
        let (bot, id, caller) = (
            bot.to_owned(),
            id.to_owned(),
            topic_session.map(str::to_owned),
        );
        let (send, response) = oneshot::channel();
        tokio::spawn(async move {
            let (topic, retired) = match service
                .apply_topic_update(&bot, &id, input, caller.as_deref())
                .await
            {
                Ok(update) => update,
                Err(error) => {
                    let _ = send.send(Err(error));
                    return;
                }
            };
            let replied = send.send(Ok(topic)).is_ok();
            let Some(session) = retired else { return };
            // Give the local CLI time to read its response before stopping its parent.
            if replied && caller.as_ref() == Some(&session) {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            if let Err(error) = service
                .control
                .session_commands()
                .terminate_session(&session)
                .await
            {
                tracing::warn!(%bot, topic=%id, %session, %error, "Archived Topic session termination failed");
            }
        });
        response
            .await
            .map_err(|_| pontia_core::Error::Domain("Topic archive task failed".into()))?
    }

    async fn apply_topic_update(
        &self,
        bot: &str,
        id: &str,
        input: UpdateTopicInput,
        topic_session: Option<&str>,
    ) -> Result<(BotTopicSummary, Option<String>)> {
        let main = self.activity(bot);
        let _lifecycle = main.topic_lifecycle.read().await;
        let activity = self.target_activity(bot, Some(id));
        let _delivery = activity.delivery.lock().await;
        let _recording = activity.recording.lock().await;
        if let Some(session) = topic_session
            && !crate::messages::topics::is_active_session(&self.control.db(), bot, id, session)
                .await?
        {
            return Err(crate::messages::topics::topic_session_required());
        }
        let archiving = input.status == Some(TopicStatus::Archived);
        let (topic, status_changed, retired) = self
            .topics()
            .update_topic_with_status_change(bot, id, input, self.on_target_invalidated)
            .await?;
        activity.notify(ConversationUpdate::TopicChanged {
            topic_id: topic.id.clone(),
        });
        if archiving {
            if status_changed && let Some(changes) = &self.target_changes {
                changes.notify_waiters();
            }
            activity.handoff_messages.lock().unwrap().take();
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
        Ok((topic, retired))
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
