use super::*;
use crate::messages::MESSAGE_COLUMNS;
use pontia_agent_control::queries::TimePage;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ListCursor {
    bot: String,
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

pub(crate) async fn counts(conn: &mut SqliteConnection, bot: &str) -> Result<(i64, i64, i64)> {
    Ok(sqlx::query_as(&format!(
        "SELECT count(*) FILTER (WHERE status='open'),
                count(*) FILTER (WHERE status='open' AND {HAS_TODO}),
                count(*) FILTER (WHERE status='archived')
         FROM bot_topics t WHERE bot_id=?"
    ))
    .bind(bot)
    .fetch_one(conn)
    .await?)
}

impl TopicService {
    pub async fn list_topics(
        &self,
        bot: &str,
        filter: TopicListFilter,
        before: Option<&str>,
        limit: u32,
    ) -> Result<TopicListPage> {
        check_limit(limit)?;
        let mut query = sqlx::QueryBuilder::new(format!("{SUMMARY} WHERE t.bot_id="));
        query.push_bind(bot);
        let archived = filter == TopicListFilter::Archived;
        query.push(if archived {
            " AND t.status='archived'"
        } else {
            " AND t.status='open'"
        });
        if filter == TopicListFilter::Todo {
            query.push(" AND ").push(HAS_TODO);
        }
        if let Some(raw) = before {
            let invalid = || Error::Domain("Invalid topic list cursor".into());
            let c: ListCursor = serde_json::from_str(raw).map_err(|_| invalid())?;
            if c.filter != filter || c.bot != bot || c.id.is_empty() {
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
        let mut tx = self.pool.begin().await?;
        let mut rows: Vec<SummaryRow> = query.build_query_as().fetch_all(&mut *tx).await?;
        let next_before = if rows.len() > limit as usize {
            rows.pop();
            let last = rows.last().unwrap();
            Some(serde_json::to_string(&ListCursor {
                bot: bot.into(),
                filter,
                pinned: last.pinned,
                archived_at: last.archived_at.clone(),
                ms: last.last_activity_ms,
                id: last.topic.id.clone(),
            })?)
        } else {
            None
        };
        let (open_count, todo_topic_count, archived_count) = counts(&mut tx, bot).await?;
        tx.commit().await?;
        Ok(TopicListPage {
            topics: rows.into_iter().map(Into::into).collect(),
            open_count,
            archived_count,
            total_count: open_count + archived_count,
            todo_topic_count,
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
        check_limit(limit)?;
        if before.is_some() && around.is_some() {
            return Err(Error::Domain("Choose either before or around".into()));
        }
        let mut tx = self.pool.begin().await?;
        let topic = topic_summary(&mut tx, bot, id).await?;
        let mut root_message: BotMessage = sqlx::query_as(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM bot_messages m WHERE m.id=?"
        ))
        .bind(&topic.root_message_id)
        .fetch_one(&mut *tx)
        .await?;
        let (mut entries, more) = if let Some(anchor) = around {
            let row: TopicMessageEntry = sqlx::query_as(&format!(
                "{ENTRIES_PREFIX} {MESSAGE_COLUMNS} {ENTRIES_FROM}? AND tm.message_id=?"
            ))
            .bind(id)
            .bind(anchor)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| Error::NotFound("Topic message not found".into()))?;
            let ms = row.message_timeline_ms;
            let mut older = entries(&mut tx, id, TimePage::Before(ms, anchor), limit).await?;
            let mut newer = entries(&mut tx, id, TimePage::After(ms, anchor), limit - 1).await?;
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
            let mut rows = entries(&mut tx, id, bound, limit + 1).await?;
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
                ms: first.message_timeline_ms,
                id: first.message.id.clone(),
            })?)
        } else {
            None
        };
        hydrate_messages_topics(
            &mut tx,
            std::iter::once(&mut root_message)
                .chain(entries.iter_mut().map(|e| &mut e.message))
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
    topic: &str,
    page: TimePage<'_>,
    limit: u32,
) -> Result<Vec<TopicMessageEntry>> {
    let mut query =
        sqlx::QueryBuilder::new(format!("{ENTRIES_PREFIX} {MESSAGE_COLUMNS} {ENTRIES_FROM}"));
    query.push_bind(topic);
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
    Ok(query.build_query_as().fetch_all(conn).await?)
}
