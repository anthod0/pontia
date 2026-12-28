use pontia_core::{Error, Result};
use pontia_memory::fts;
use serde::{Deserialize, Serialize};

use super::{
    BotMessage, MESSAGE_COLUMNS, MessageService, TimedMessage,
    attachments::{Attachment, MediaKind, attachments},
};

const MAX_QUERY_CHARACTERS: usize = 200;
/// Candidate messages read per query while looking for file and image matches.
const ATTACHMENT_BATCH: u32 = 200;

/// What a search matches: message text, or the files or images messages refer to.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SearchType {
    #[default]
    All,
    File,
    Image,
}

#[derive(Serialize)]
pub struct SearchHit {
    #[serde(flatten)]
    pub message: BotMessage,
    /// The matching files of the message, for file and image searches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachments: Option<Vec<Attachment>>,
}

#[derive(Serialize)]
pub struct SearchPage {
    pub messages: Vec<SearchHit>,
    /// The last returned message ID, when older matches remain.
    pub next_before: Option<String>,
}

impl MessageService {
    /// Messages matching `query`, newest first. ASCII letters match case-insensitively.
    /// Text searches match message content and need a query; file and image searches
    /// match file names and paths, and list every file or image without a query.
    pub(crate) async fn search(
        &self,
        bot_id: &str,
        query: &str,
        kind: SearchType,
        before: Option<&str>,
        limit: u32,
    ) -> Result<SearchPage> {
        let query = query.trim();
        if query.is_empty() && kind == SearchType::All {
            return Err(Error::Domain("search text cannot be empty".into()));
        }
        if query.chars().count() > MAX_QUERY_CHARACTERS {
            return Err(Error::Domain(format!(
                "search text must be at most {MAX_QUERY_CHARACTERS} characters"
            )));
        }
        if !(1..=100).contains(&limit) {
            return Err(Error::Domain("limit must be between 1 and 100".into()));
        }
        let cursor = match before {
            Some(before) => {
                let anchor: Option<(i64,)> = sqlx::query_as(
                    "SELECT timeline_ms FROM bot_messages WHERE bot_id = ? AND id = ?",
                )
                .bind(bot_id)
                .bind(before)
                .fetch_optional(&self.pool)
                .await?;
                let (ms,) = anchor.ok_or_else(|| Error::Domain("Invalid search cursor".into()))?;
                Some((ms, before.to_owned()))
            }
            None => None,
        };
        let media = match kind {
            SearchType::All => None,
            SearchType::File => Some(MediaKind::File),
            SearchType::Image => Some(MediaKind::Image),
        };
        let terms = fts::tokens(query);
        let expression = (!terms.is_empty()).then(|| format!("\"{}\"", terms.join("\" AND \"")));
        if expression.is_some()
            && sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM bot_message_fts_pending)")
                .fetch_one(&self.pool)
                .await?
        {
            // Direct SQL writes bypass append_message. Drain them before reading the index.
            let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
            fts::index_pending_messages(&mut tx).await?;
            tx.commit().await?;
        }
        let mut filter = SearchFilter {
            bot_id,
            query,
            media,
            expression: expression.as_deref(),
        };
        let mut hits = self
            .collect_hits(&filter, cursor.clone(), limit + 1)
            .await?;
        // The public cursor is just a message ID. Recheck the first page on an empty
        // continuation so LIKE pages continue, but exhausted MATCH pages stay empty.
        if filter.expression.is_some()
            && hits.is_empty()
            && (before.is_none() || self.collect_hits(&filter, None, 1).await?.is_empty())
        {
            filter.expression = None;
            hits = self.collect_hits(&filter, cursor, limit + 1).await?;
        }
        let more = hits.len() > limit as usize;
        hits.truncate(limit as usize);
        let next_before = more.then(|| hits.last().unwrap().message.id.clone());
        super::hydrate_messages_topics(
            &mut *self.pool.acquire().await?,
            hits.iter_mut().map(|hit| &mut hit.message).collect(),
        )
        .await?;
        Ok(SearchPage {
            messages: hits,
            next_before,
        })
    }

    async fn collect_hits(
        &self,
        filter: &SearchFilter<'_>,
        mut cursor: Option<(i64, String)>,
        count: u32,
    ) -> Result<Vec<SearchHit>> {
        let media = filter.media;
        let needle = filter.query.to_ascii_lowercase();
        let mut hits = Vec::new();
        loop {
            let batch = if media.is_some() {
                ATTACHMENT_BATCH
            } else {
                count
            };
            let rows = self.candidates(filter, cursor.as_ref(), batch).await?;
            let exhausted = rows.len() < batch as usize;
            if let Some(last) = rows.last() {
                cursor = Some((last.timeline_ms, last.message.id.clone()));
            }
            for TimedMessage { message, .. } in rows {
                let attachments = match media {
                    None => None,
                    Some(media) => {
                        let found: Vec<_> = attachments(message.kind, &message.content)
                            .into_iter()
                            .filter(|file| {
                                file.media_kind == media
                                    && (file.name.to_ascii_lowercase().contains(&needle)
                                        || file.path.to_ascii_lowercase().contains(&needle))
                            })
                            .collect();
                        if found.is_empty() {
                            continue;
                        }
                        Some(found)
                    }
                };
                hits.push(SearchHit {
                    message,
                    attachments,
                });
                if hits.len() == count as usize {
                    break;
                }
            }
            if exhausted || hits.len() == count as usize {
                break;
            }
        }
        Ok(hits)
    }

    async fn candidates(
        &self,
        filter: &SearchFilter<'_>,
        cursor: Option<&(i64, String)>,
        limit: u32,
    ) -> Result<Vec<TimedMessage>> {
        let query = filter.query;
        let files = filter.media.is_some();
        let mut sql = sqlx::QueryBuilder::new(format!("SELECT {MESSAGE_COLUMNS} FROM "));
        if let Some(expression) = filter.expression {
            // Drive the join from MATCH instead of scanning the Bot's timeline index.
            sql.push(
                "bot_message_fts CROSS JOIN bot_messages m ON m.rowid = bot_message_fts.rowid
                      WHERE bot_message_fts MATCH ",
            )
            .push_bind(expression)
            .push(" AND ");
        } else {
            sql.push("bot_messages m WHERE ");
        }
        sql.push("m.bot_id = ").push_bind(filter.bot_id);
        if files {
            sql.push(
                " AND ((m.kind = 'user_input' AND m.content LIKE '%<user_upload path=%')
                  OR (m.kind = 'bot_reply' AND (m.content LIKE '%```%attachments%'
                      OR m.content LIKE '%](/%' OR m.content LIKE '%](</%')))",
            );
        }
        if filter.expression.is_none() {
            // Encoded attachment paths need a decoded substring check in collect_hits.
            if !files
                || !query.is_empty()
                    && query.chars().all(|c| {
                        c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '/' | '~')
                    })
            {
                push_like(&mut sql, query);
            }
        } else if !files {
            // Keep literal LIKE metacharacters and ASCII-only case folding without
            // requiring separate search terms to be adjacent.
            for word in query.split_whitespace() {
                if word.chars().any(|c| {
                    matches!(c, '%' | '_' | '\\')
                        || !c.is_ascii() && (c.is_lowercase() || c.is_uppercase())
                }) {
                    push_like(&mut sql, word);
                }
            }
        }
        if let Some((ms, id)) = cursor {
            sql.push(" AND (m.timeline_ms, m.id) < (")
                .push_bind(*ms)
                .push(", ")
                .push_bind(id.clone())
                .push(")");
        }
        sql.push(" ORDER BY m.timeline_ms DESC, m.id DESC LIMIT ")
            .push_bind(limit);
        Ok(sql.build_query_as().fetch_all(&self.pool).await?)
    }
}

struct SearchFilter<'a> {
    bot_id: &'a str,
    query: &'a str,
    media: Option<MediaKind>,
    expression: Option<&'a str>,
}

fn push_like(sql: &mut sqlx::QueryBuilder<'_, sqlx::Sqlite>, query: &str) {
    let escaped = query
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    sql.push(" AND m.content LIKE ")
        .push_bind(format!("%{escaped}%"))
        .push(" ESCAPE '\\'");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::MessageKind;

    #[tokio::test]
    async fn append_indexes_immediately_and_content_edits_replace_terms() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        pontia_storage_sqlite::run_migrations(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO bots(bot_id,name,client_type,client_key,model)
            VALUES ('a','A','missing','test','model')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let service = MessageService::new(pool.clone());
        let message = service
            .append("a", MessageKind::UserInput, "Rust 自动部署")
            .await
            .unwrap();
        let indexed: String = sqlx::query_scalar("SELECT content FROM bot_message_fts")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(indexed, "rust 自动 动部 部署");
        sqlx::query("UPDATE bot_messages SET content='Python 出现错误' WHERE id=?")
            .bind(&message.id)
            .execute(&pool)
            .await
            .unwrap();
        let page = service
            .search("a", "错误 python", SearchType::All, None, 10)
            .await
            .unwrap();
        assert_eq!(page.messages[0].message.id, message.id);
        assert!(
            service
                .search("a", "rust", SearchType::All, None, 10)
                .await
                .unwrap()
                .messages
                .is_empty()
        );
    }
}
