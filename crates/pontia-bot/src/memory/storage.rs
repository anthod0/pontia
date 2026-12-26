use pontia_storage_sqlite::memory_fts;
use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use super::{
    ArchiveMemory, CreateMemory, Error, Memory, MemoryAuthor, MemoryKind, Result, UpdateMemory,
};

#[derive(Clone)]
pub(super) struct Store {
    pub pool: SqlitePool,
    pub semantic: super::SemanticIndexCoordinator,
}

impl Store {
    pub async fn user_memories(&self, workspace: Option<&str>) -> Result<Vec<Memory>> {
        Ok(sqlx::query_as("SELECT * FROM bot_memories WHERE archived = 0 AND kind = 'user' AND (?1 IS NULL OR workspace_id = ?1) ORDER BY id")
            .bind(workspace).fetch_all(&self.pool).await?)
    }

    pub async fn pending(
        &self,
        workspace: Option<&str>,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Memory>> {
        Ok(sqlx::query_as("SELECT * FROM bot_memories WHERE kind <> 'user' AND archived = 0 AND organized = 0 AND (? IS NULL OR workspace_id = ?) AND (? IS NULL OR id > ?) ORDER BY id LIMIT ?")
            .bind(workspace).bind(workspace).bind(after).bind(after).bind((limit + 1) as i64).fetch_all(&self.pool).await?)
    }

    pub async fn organize(
        &self,
        id: &str,
        organized: bool,
        workspace: Option<&str>,
        now: &str,
    ) -> Result<()> {
        let result = sqlx::query("UPDATE bot_memories SET organized = ?, updated_at = ? WHERE kind <> 'user' AND id = ? AND (? IS NULL OR workspace_id = ?)")
            .bind(organized).bind(now).bind(id).bind(workspace).bind(workspace).execute(&self.pool).await?;
        if result.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    pub async fn create(
        &self,
        input: CreateMemory,
        author: MemoryAuthor,
        now: &str,
    ) -> Result<Memory> {
        let mut tx = self.pool.begin().await?;
        let rowid: i64 = sqlx::query_scalar(
            "INSERT INTO bot_memories (id, kind, content, workspace_id, session_id, importance, occurred_at, sources, created_by, created_at, updated_at, organized)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING rowid"
        )
        .bind(format!("mem_{}", uuid::Uuid::now_v7()))
        .bind(input.kind).bind(&input.content)
        .bind(input.workspace_id).bind(input.session_id).bind(input.importance)
        .bind(input.occurred_at).bind(input.sources).bind(author).bind(now).bind(now).bind(input.kind == MemoryKind::User)
        .fetch_one(&mut *tx).await?;
        if input.kind != MemoryKind::User {
            memory_fts::index(&mut tx, rowid, &input.content).await?;
        }
        let memory: Memory = sqlx::query_as("SELECT * FROM bot_memories WHERE rowid = ?")
            .bind(rowid)
            .fetch_one(&mut *tx)
            .await?;
        self.semantic
            .maintain(tx, &memory.id, memory.kind != MemoryKind::User, "create")
            .await?;
        Ok(memory)
    }

    pub async fn update(
        &self,
        input: UpdateMemory,
        workspace: Option<&str>,
        editor: MemoryAuthor,
        now: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let changed: Option<(bool, bool)> = sqlx::query_as(
            "SELECT kind <> ? OR content <> ?, archived FROM bot_memories WHERE id = ?",
        )
        .bind(input.kind)
        .bind(&input.content)
        .bind(&input.id)
        .fetch_optional(&mut *tx)
        .await?;
        // Feedback owns last_read_at; never write a previously read copy of that field.
        let rowid: i64 = sqlx::query_scalar(
            "UPDATE bot_memories SET organized = ?, kind = ?, content = ?, importance = ?, occurred_at = ?, sources = ?, updated_at = ?
             WHERE id = ? AND (? = 'user' OR (kind = 'user') = (? = 'bot')) AND (? IS NULL OR workspace_id = ?) RETURNING rowid"
        )
        .bind(input.kind == MemoryKind::User).bind(input.kind).bind(&input.content)
        .bind(input.importance).bind(input.occurred_at).bind(input.sources).bind(now)
        .bind(&input.id).bind(editor).bind(editor).bind(workspace).bind(workspace)
        .fetch_optional(&mut *tx).await?.ok_or(if editor == MemoryAuthor::Bot { Error::Forbidden } else { Error::NotFound })?;
        if input.kind != MemoryKind::User {
            memory_fts::index(&mut tx, rowid, &input.content).await?;
        } else {
            sqlx::query("DELETE FROM bot_memory_fts WHERE rowid = ?")
                .bind(rowid)
                .execute(&mut *tx)
                .await?;
        }
        if let Some((true, archived)) = changed {
            self.semantic
                .maintain(
                    tx,
                    &input.id,
                    !archived && input.kind != MemoryKind::User,
                    "update",
                )
                .await?;
        } else {
            tx.commit().await?;
        }
        Ok(())
    }

    pub async fn archive(
        &self,
        input: ArchiveMemory,
        workspace: Option<&str>,
        editor: MemoryAuthor,
        now: &str,
    ) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let previous: Option<(MemoryKind,bool)> = sqlx::query_as(
            "SELECT kind, archived FROM bot_memories WHERE id = ? AND (? = 'user' OR (kind = 'user') = (? = 'bot')) AND (? IS NULL OR workspace_id = ?)"
        ).bind(&input.id).bind(editor).bind(editor).bind(workspace).bind(workspace)
            .fetch_optional(&mut *tx).await?;
        let (kind, archived) = previous.ok_or(if editor == MemoryAuthor::Bot {
            Error::Forbidden
        } else {
            Error::NotFound
        })?;
        sqlx::query("UPDATE bot_memories SET organized = (kind = 'user'), archived = ?, updated_at = ? WHERE id = ?")
            .bind(input.archived).bind(now).bind(&input.id).execute(&mut *tx).await?;
        if archived != input.archived {
            self.semantic
                .maintain(
                    tx,
                    &input.id,
                    !input.archived && kind != MemoryKind::User,
                    "restore",
                )
                .await?;
        } else {
            tx.commit().await?;
        }
        Ok(())
    }

    pub async fn edge(
        &self,
        a: &str,
        b: &str,
        link: bool,
        include_user_memories: bool,
        workspace: Option<&str>,
        now: &str,
    ) -> Result<u64> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM bot_memories WHERE id IN (?, ?) AND (? OR kind <> 'user') AND archived = 0 AND (? IS NULL OR workspace_id = ?)"
        ).bind(a).bind(b).bind(include_user_memories).bind(workspace).bind(workspace).fetch_one(&mut *tx).await?;
        if count != 2 {
            return Err(Error::NotFound);
        }
        let result = if link {
            sqlx::query("INSERT INTO bot_memory_edges (memory_a_id, memory_b_id, created_at) VALUES (?, ?, ?) ON CONFLICT DO NOTHING")
                .bind(a).bind(b).bind(now).execute(&mut *tx).await?
        } else {
            sqlx::query("DELETE FROM bot_memory_edges WHERE memory_a_id = ? AND memory_b_id = ?")
                .bind(a)
                .bind(b)
                .execute(&mut *tx)
                .await?
        };
        tx.commit().await?;
        Ok(result.rows_affected())
    }

    pub async fn read(
        &self,
        ids: &[String],
        workspace: Option<&str>,
        include_user_memories: bool,
    ) -> Result<Vec<Memory>> {
        let mut query = QueryBuilder::<Sqlite>::new("SELECT * FROM bot_memories WHERE ");
        append_ids(&mut query, ids, workspace);
        if !include_user_memories {
            query.push(" AND kind <> 'user'");
        }
        query.push(" ORDER BY id");
        Ok(query.build_query_as().fetch_all(&self.pool).await?)
    }

    pub async fn feedback(
        &self,
        ids: &[String],
        workspace: Option<&str>,
        now: &str,
    ) -> Result<u64> {
        let mut query = QueryBuilder::<Sqlite>::new("UPDATE bot_memories SET last_read_at = ");
        query.push_bind(now).push(" WHERE ");
        append_ids(&mut query, ids, workspace);
        Ok(query.build().execute(&self.pool).await?.rows_affected())
    }

    pub async fn graph(&self) -> Result<super::MemoryGraph> {
        let mut tx = self.pool.begin().await?;
        let memories = sqlx::query_as("SELECT * FROM bot_memories WHERE archived = 0 ORDER BY id")
            .fetch_all(&mut *tx)
            .await?;
        let edges = sqlx::query_as::<_, (String, String)>(
            "SELECT e.memory_a_id, e.memory_b_id FROM bot_memory_edges e
             JOIN bot_memories a ON a.id = e.memory_a_id AND a.archived = 0
             JOIN bot_memories b ON b.id = e.memory_b_id AND b.archived = 0
             ORDER BY e.memory_a_id, e.memory_b_id",
        )
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|(memory_a_id, memory_b_id)| super::MemoryEdge {
            memory_a_id,
            memory_b_id,
        })
        .collect();
        tx.commit().await?;
        Ok(super::MemoryGraph { memories, edges })
    }

    pub async fn list(
        &self,
        terms: Option<&[String]>,
        kind: Option<MemoryKind>,
        after: Option<(&str, &str)>,
        limit: usize,
    ) -> Result<(Vec<Memory>, u64)> {
        // User memories stay outside the shared index. At most 30 are active.
        let mut user_ids = Vec::new();
        if let Some(terms) = terms
            && kind.is_none_or(|k| k == MemoryKind::User)
        {
            for memory in self.user_memories(None).await? {
                if memory_fts::tokens(&memory.content)
                    .iter()
                    .any(|t| terms.binary_search(t).is_ok())
                {
                    user_ids.push(memory.id);
                }
            }
        }
        let query = terms.map(match_query);
        let (after_updated_at, after_id) = after.unzip();
        let memories = sqlx::query_as(
            "SELECT * FROM bot_memories
             WHERE archived = 0 AND (?2 IS NULL OR kind = ?2)
               AND (?1 IS NULL
                    OR rowid IN (SELECT rowid FROM bot_memory_fts WHERE bot_memory_fts MATCH ?1)
                    OR id IN (SELECT value FROM json_each(?3)))
               AND (?4 IS NULL OR updated_at < ?4 OR (updated_at = ?4 AND id < ?5))
             ORDER BY updated_at DESC, id DESC LIMIT ?6",
        )
        .bind(&query)
        .bind(kind)
        .bind(sqlx::types::Json(&user_ids))
        .bind(after_updated_at)
        .bind(after_id)
        .bind((limit + 1) as i64)
        .fetch_all(&self.pool)
        .await?;
        let total: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM bot_memories WHERE archived = 0 AND (?2 IS NULL OR kind = ?2)
               AND (?1 IS NULL
                    OR rowid IN (SELECT rowid FROM bot_memory_fts WHERE bot_memory_fts MATCH ?1)
                    OR id IN (SELECT value FROM json_each(?3)))",
        )
        .bind(&query)
        .bind(kind)
        .bind(sqlx::types::Json(&user_ids))
        .fetch_one(&self.pool)
        .await?;
        Ok((memories, total as u64))
    }

    pub async fn search_neighbors(
        &self,
        ranked_ids: &[&str],
        seed_limit: usize,
        workspace: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Memory>> {
        Ok(sqlx::query_as(
            "WITH seeds AS (
                SELECT key AS rank, value AS id FROM json_each(?1) WHERE key < ?2
             ), neighbors AS (
                SELECT s.rank, e.memory_b_id AS id FROM seeds s JOIN bot_memory_edges e ON e.memory_a_id = s.id
                UNION ALL
                SELECT s.rank, e.memory_a_id AS id FROM seeds s JOIN bot_memory_edges e ON e.memory_b_id = s.id
             ), distinct_neighbors AS (
                SELECT id, min(rank) AS seed_rank FROM neighbors
                WHERE id NOT IN (SELECT value FROM json_each(?1))
                GROUP BY id
             )
             SELECT m.* FROM distinct_neighbors n JOIN bot_memories m ON m.id = n.id
             WHERE m.kind <> 'user' AND m.archived = 0 AND (?3 IS NULL OR m.workspace_id = ?3)
             ORDER BY n.seed_rank, CASE m.importance WHEN 'high' THEN 0 WHEN 'normal' THEN 1 ELSE 2 END,
                      julianday(coalesce(m.last_read_at, m.created_at)) DESC, m.id
             LIMIT ?4",
        )
        .bind(sqlx::types::Json(ranked_ids))
        .bind(seed_limit as i64)
        .bind(workspace)
        .bind(limit as i64)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn neighbors(
        &self,
        id: &str,
        workspace: Option<&str>,
        include_user_memories: bool,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Memory>> {
        Ok(sqlx::query_as(
            "SELECT m.* FROM bot_memories origin
             JOIN bot_memory_edges e ON e.memory_a_id = origin.id OR e.memory_b_id = origin.id
             JOIN bot_memories m ON m.id = CASE WHEN e.memory_a_id = origin.id THEN e.memory_b_id ELSE e.memory_a_id END
             WHERE origin.id = ? AND (? OR (origin.kind <> 'user' AND m.kind <> 'user')) AND origin.archived = 0 AND m.archived = 0
               AND (? IS NULL OR (origin.workspace_id = ? AND m.workspace_id = ?))
               AND (? IS NULL OR m.id > ?)
             ORDER BY m.id LIMIT ?"
        ).bind(id).bind(include_user_memories).bind(workspace).bind(workspace).bind(workspace).bind(after).bind(after)
            .bind((limit + 1) as i64).fetch_all(&self.pool).await?)
    }
}

fn append_ids<'a>(
    query: &mut QueryBuilder<'a, Sqlite>,
    ids: &'a [String],
    workspace: Option<&'a str>,
) {
    query
        .push("archived = 0 AND (")
        .push_bind(workspace)
        .push(" IS NULL OR workspace_id = ")
        .push_bind(workspace)
        .push(") AND id IN (");
    let mut separated = query.separated(", ");
    for id in ids {
        separated.push_bind(id);
    }
    separated.push_unseparated(")");
}

// Quote each token so FTS operators in the original text remain ordinary words.
pub(super) fn match_query(terms: &[String]) -> String {
    format!("\"{}\"", terms.join("\" OR \""))
}
