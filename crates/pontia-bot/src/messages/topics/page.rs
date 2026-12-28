use super::*;
use crate::conversation::peer::{PeerScope, peer_page};
use crate::messages::MESSAGE_COLUMNS;
use pontia_agent_control::queries::TimePage;
use sqlx::{Row, sqlite::SqliteRow};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ListCursor {
    bot: Option<String>,
    filter: TopicListFilter,
    #[serde(default)]
    pinned: bool,
    archived_at: Option<String>,
    ms: i64,
    id: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct MessageCursor {
    bot: String,
    topic: String,
    ms: i64,
    id: String,
}

const HAS_TODO: &str =
    "EXISTS (SELECT 1 FROM bot_topic_messages tm JOIN bot_todos d ON d.message_id=tm.message_id
    WHERE tm.topic_id=t.id AND d.state='open')";

fn check_limit(limit: u32) -> Result<()> {
    if !(1..=100).contains(&limit) {
        return Err(Error::Domain("limit must be between 1 and 100".into()));
    }
    Ok(())
}

impl TopicService {
    pub async fn list_topics(
        &self,
        bot: &str,
        filter: TopicListFilter,
        before: Option<&str>,
        limit: u32,
    ) -> Result<TopicListPage> {
        self.list_topic_rows(
            sqlx::QueryBuilder::new(SUMMARY),
            Some(bot),
            filter,
            before,
            limit,
            |row| SummaryRow::from_row(row).map(Into::into),
        )
        .await
    }

    pub(crate) async fn list_topic_rows<'a, T>(
        &self,
        mut query: sqlx::QueryBuilder<'a, sqlx::Sqlite>,
        bot: Option<&'a str>,
        filter: TopicListFilter,
        before: Option<&str>,
        limit: u32,
        decode: impl Fn(&SqliteRow) -> sqlx::Result<T>,
    ) -> Result<TopicListPage<T>> {
        check_limit(limit)?;
        query.push(" WHERE ");
        if let Some(bot) = bot {
            query.push("t.bot_id=").push_bind(bot).push(" AND ");
        }
        let archived = filter == TopicListFilter::Archived;
        query.push(if archived {
            "t.status='archived'"
        } else {
            "t.status='open'"
        });
        if filter == TopicListFilter::Todo {
            query.push(" AND ").push(HAS_TODO);
        }
        if let Some(raw) = before {
            let invalid = || Error::Domain("Invalid topic list cursor".into());
            let c: ListCursor = serde_json::from_str(raw).map_err(|_| invalid())?;
            if c.filter != filter || c.bot.as_deref() != bot || c.id.is_empty() {
                return Err(invalid());
            }
            if archived {
                query
                    .push(" AND (t.archived_at,t.id)<(")
                    .push_bind(c.archived_at.ok_or_else(invalid)?);
            } else {
                query
                    .push(" AND (t.pinned,t.last_activity_ms,t.id)<(")
                    .push_bind(c.pinned)
                    .push(",")
                    .push_bind(c.ms);
            }
            query.push(",").push_bind(c.id).push(")");
        }
        query
            .push(if archived {
                " ORDER BY t.archived_at DESC,t.id DESC LIMIT "
            } else {
                " ORDER BY t.pinned DESC,t.last_activity_ms DESC,t.id DESC LIMIT "
            })
            .push_bind(limit + 1);
        let mut rows = query.build().fetch_all(&self.pool).await?;
        let next_before = if rows.len() > limit as usize {
            rows.pop();
            let last = rows.last().unwrap();
            Some(serde_json::to_string(&ListCursor {
                bot: bot.map(str::to_owned),
                filter,
                pinned: last.try_get("pinned")?,
                archived_at: last.try_get("archived_at")?,
                ms: last.try_get("last_activity_ms")?,
                id: last.try_get("id")?,
            })?)
        } else {
            None
        };
        Ok(TopicListPage {
            topics: rows.iter().map(decode).collect::<sqlx::Result<_>>()?,
            next_before,
        })
    }

    pub async fn topic_messages_page(
        &self,
        bot: &str,
        id: &str,
        before: Option<&str>,
        around: Option<&str>,
        limit: u32,
    ) -> Result<TopicMessagesPage> {
        self.messages_page(Some(bot), id, before, around, limit, true)
            .await
    }

    pub(crate) async fn topic_chat_history(
        &self,
        bot: Option<&str>,
        id: &str,
        before: Option<&str>,
        limit: u32,
    ) -> Result<TopicMessagesPage> {
        self.messages_page(bot, id, before, None, limit, false)
            .await
    }

    async fn messages_page(
        &self,
        bot: Option<&str>,
        id: &str,
        before: Option<&str>,
        around: Option<&str>,
        limit: u32,
        include_timeline_items: bool,
    ) -> Result<TopicMessagesPage> {
        check_limit(limit)?;
        if before.is_some() && around.is_some() {
            return Err(Error::Domain("Choose either before or around".into()));
        }
        let mut tx = self.pool.begin().await?;
        let topic = topic_summary(&mut tx, bot, id).await?;
        let bot = topic.bot_id.as_str();
        let mut root_message: Option<BotMessage> = sqlx::query_as(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM bot_messages m WHERE m.id=?"
        ))
        .bind(&topic.root_message_id)
        .fetch_optional(&mut *tx)
        .await?;
        let (mut entries, more) = if let Some(anchor) = around {
            let row = entries(
                &mut tx,
                &topic,
                TimePage::Latest,
                1,
                Some(anchor),
                include_timeline_items,
            )
            .await?
            .pop()
            .ok_or_else(|| Error::NotFound("Topic message not found".into()))?;
            let ms = row.key().0;
            let mut older = entries(
                &mut tx,
                &topic,
                TimePage::Before(ms, anchor),
                limit,
                None,
                include_timeline_items,
            )
            .await?;
            let mut newer = entries(
                &mut tx,
                &topic,
                TimePage::After(ms, anchor),
                limit - 1,
                None,
                include_timeline_items,
            )
            .await?;
            let neighbors = limit as usize - 1;
            let older_count = (neighbors / 2)
                .max(neighbors - newer.len())
                .min(older.len());
            let more = older.len() > older_count;
            older.truncate(older_count);
            older.reverse();
            older.push(row);
            newer.truncate(neighbors - older_count);
            older.extend(newer);
            (older, more)
        } else {
            let cursor = before
                .map(|raw| {
                    let invalid = || Error::Domain("Invalid topic message cursor".into());
                    let c: MessageCursor = serde_json::from_str(raw).map_err(|_| invalid())?;
                    if c.bot != bot || c.topic != id || c.id.is_empty() {
                        return Err(invalid());
                    }
                    Ok(c)
                })
                .transpose()?;
            let bound = cursor
                .as_ref()
                .map_or(TimePage::Latest, |c| TimePage::Before(c.ms, &c.id));
            let mut rows = entries(
                &mut tx,
                &topic,
                bound,
                limit + 1,
                None,
                include_timeline_items,
            )
            .await?;
            let more = rows.len() > limit as usize;
            rows.truncate(limit as usize);
            rows.reverse();
            (rows, more)
        };
        let next_before = if more {
            let first = &entries[0];
            Some(serde_json::to_string(&MessageCursor {
                bot: bot.into(),
                topic: id.into(),
                ms: first.key().0,
                id: first.key().1.into(),
            })?)
        } else {
            None
        };
        hydrate_messages_topics(
            &mut tx,
            root_message
                .iter_mut()
                .chain(entries.iter_mut().filter_map(|e| match e {
                    TopicEntry::Message(entry) => Some(&mut entry.message),
                    TopicEntry::Notice(_)
                    | TopicEntry::PeerMessage(_)
                    | TopicEntry::TriggerEvent(_)
                    | TopicEntry::Workflow(_) => None,
                }))
                .collect(),
        )
        .await?;
        tx.commit().await?;
        Ok(TopicMessagesPage {
            topic,
            root_message,
            entries,
            next_before,
        })
    }
}

const ENTRIES_PREFIX: &str = "SELECT tm.membership,tm.message_timeline_ms,";
const ENTRIES_FROM: &str =
    "FROM bot_topic_messages tm JOIN bot_messages m ON m.id=tm.message_id WHERE tm.topic_id=";

async fn entries(
    conn: &mut SqliteConnection,
    topic: &BotTopicSummary,
    page: TimePage<'_>,
    limit: u32,
    anchor: Option<&str>,
    include_timeline_items: bool,
) -> Result<Vec<TopicEntry>> {
    let mut query =
        sqlx::QueryBuilder::new(format!("{ENTRIES_PREFIX} {MESSAGE_COLUMNS} {ENTRIES_FROM}"));
    query.push_bind(&topic.id);
    if let Some(id) = anchor {
        query.push(" AND tm.message_id=").push_bind(id);
    }
    let after = matches!(page, TimePage::After(..));
    if let TimePage::Before(ms, id) | TimePage::After(ms, id) = page {
        query
            .push(" AND (tm.message_timeline_ms,tm.message_id)")
            .push(if after { ">(" } else { "<(" })
            .push_bind(ms)
            .push(",")
            .push_bind(id)
            .push(")");
    }
    query
        .push(if after {
            " ORDER BY tm.message_timeline_ms,tm.message_id LIMIT "
        } else {
            " ORDER BY tm.message_timeline_ms DESC,tm.message_id DESC LIMIT "
        })
        .push_bind(limit);
    let mut rows: Vec<_> = query
        .build_query_as()
        .fetch_all(&mut *conn)
        .await?
        .into_iter()
        .map(TopicEntry::Message)
        .collect();
    if !include_timeline_items {
        return Ok(rows);
    }
    rows.extend(
        crate::conversation::failures::page(
            &mut *conn,
            &topic.bot_id,
            Some(&topic.id),
            page,
            limit,
            anchor,
        )
        .await?
        .into_iter()
        .map(TopicEntry::Notice),
    );
    rows.extend(
        peer_page(
            &mut *conn,
            PeerScope::Topic {
                bot: &topic.bot_id,
                topic: &topic.id,
            },
            page,
            limit,
            anchor,
        )
        .await?
        .into_iter()
        .map(TopicEntry::PeerMessage),
    );
    rows.extend(
        crate::conversation::timeline::trigger_page(
            &mut *conn,
            &pontia_core::delivery::DeliveryTarget::bot_topic(&topic.bot_id, &topic.id),
            page,
            limit,
            anchor,
        )
        .await?
        .into_iter()
        .map(TopicEntry::TriggerEvent),
    );
    rows.extend(
        pontia_workflow::repository::target_workflow_timeline_rows(
            &mut *conn,
            &pontia_core::delivery::DeliveryTarget::bot_topic(&topic.bot_id, &topic.id),
            page,
            limit,
            anchor,
        )
        .await?
        .into_iter()
        .map(|row| TopicEntry::Workflow(row.into())),
    );
    rows.sort_unstable_by(|a, b| {
        if after {
            a.key().cmp(&b.key())
        } else {
            b.key().cmp(&a.key())
        }
    });
    rows.truncate(limit as usize);
    Ok(rows)
}
