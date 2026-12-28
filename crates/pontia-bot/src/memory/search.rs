use futures_util::TryStreamExt;
use pontia_memory::{MODEL, cosine};
use sqlx::{FromRow, Row, SqliteConnection};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{
    Importance, Memory, MemoryHit, Result,
    storage::{Store, match_query},
};

fn score(
    relevance: f64,
    importance: Importance,
    timestamp: &str,
    now: OffsetDateTime,
    semantic: bool,
) -> Result<f64> {
    let base = OffsetDateTime::parse(timestamp, &Rfc3339)?;
    let days = (now - base).as_seconds_f64().max(0.0) / 86_400.0;
    let freshness = 2_f64.powf(-days / 6.0);
    let importance = match importance {
        Importance::Low => 0.0,
        Importance::Normal => 0.5,
        Importance::High => 1.0,
    };
    let (i, f) = if semantic {
        (0.08, 0.04)
    } else {
        (2.0 / 3.0, 1.0 / 6.0)
    };
    Ok(relevance * (1.0 + i * importance + f * freshness))
}

pub(super) struct Candidate {
    pub hit: MemoryHit,
    pub refresh: bool,
}

impl Store {
    pub async fn search(
        &self,
        terms: &[String],
        workspace: Option<&str>,
        query: Option<&[f32]>,
        now: OffsetDateTime,
        limit: usize,
    ) -> Result<Vec<Candidate>> {
        // Keep coverage, MaxP and the complementary FTS slice on the same snapshot.
        let mut tx = self.pool.begin().await?;
        let (mut hits, partial) = if let Some(query) = query {
            match vectors(&mut tx, query, workspace, now, limit).await? {
                Some((hits, false)) => return Ok(hits),
                Some((hits, true)) => (hits, true),
                None => (Vec::new(), false),
            }
        } else {
            (Vec::new(), false)
        };
        let rows = sqlx::query(
            "SELECT m.*, -bm25(bot_memory_fts) AS relevance
             FROM bot_memory_fts JOIN bot_memories m ON m.rowid = bot_memory_fts.rowid
             WHERE bot_memory_fts MATCH ?1 AND m.kind <> 'user' AND m.archived = 0 AND (?2 IS NULL OR m.workspace_id = ?2)
             AND (?3 IS NULL OR NOT EXISTS (SELECT 1 FROM bot_memory_embeddings e WHERE e.memory_id=m.id AND e.model_id=?3))
             ORDER BY bm25(bot_memory_fts), m.id LIMIT 100"
        ).bind(match_query(terms)).bind(workspace).bind(partial.then_some(MODEL)).fetch_all(&mut *tx).await?;
        let mut lexical = Vec::with_capacity(rows.len());
        // SQL orders by raw relevance before importance and freshness are applied.
        let Some(first) = rows.first() else {
            return Ok(hits);
        };
        let best_lexical: f64 = first.try_get("relevance")?;
        for row in rows {
            let memory = Memory::from_row(&row)?;
            let relevance = row.try_get("relevance")?;
            let score = score(
                relevance,
                memory.importance,
                memory.last_read_at.as_deref().unwrap_or(&memory.created_at),
                now,
                false,
            )?;
            lexical.push(Candidate {
                refresh: relevance >= best_lexical * 0.7,
                hit: MemoryHit {
                    memory,
                    relevance,
                    score,
                },
            });
        }
        lexical.sort_by(|a, b| {
            b.hit
                .score
                .total_cmp(&a.hit.score)
                .then_with(|| a.hit.memory.id.cmp(&b.hit.memory.id))
        });
        // Reserve one slot for the best legacy match on crowded pages.
        if hits.len() >= limit && limit > 1 && !lexical.is_empty() {
            hits.insert(limit - 1, lexical.remove(0));
        }
        hits.extend(lexical);
        Ok(hits)
    }
}

async fn vectors(
    conn: &mut SqliteConnection,
    query: &[f32],
    workspace: Option<&str>,
    now: OffsetDateTime,
    limit: usize,
) -> Result<Option<(Vec<Candidate>, bool)>> {
    let mut partial = false;
    let mut ranked = Vec::new();
    let mut best = 0.0_f64;
    {
        let mut rows = sqlx::query(
            "SELECT m.id,m.importance,coalesce(m.last_read_at,m.created_at) AS stamp,e.vector
             FROM bot_memories m LEFT JOIN bot_memory_embeddings e ON m.id=e.memory_id AND e.model_id=?1
             WHERE m.archived=0 AND m.kind <> 'user' AND (?2 IS NULL OR m.workspace_id=?2)
             ORDER BY m.id,e.chunk_index"
        ).bind(MODEL).bind(workspace).fetch(&mut *conn);
        while let Some(row) = rows.try_next().await? {
            let Some(bytes) = row.try_get::<Option<&[u8]>, _>("vector")? else {
                partial = true;
                continue;
            };
            let Ok(similarity) = cosine(query, bytes) else {
                return Ok(None);
            };
            if similarity < 0.30 {
                continue;
            }
            let relevance = f64::from(similarity);
            best = best.max(relevance);
            let id: &str = row.try_get("id")?;
            if let Some((last, previous, _)) = ranked.last()
                && last == id
            {
                if *previous >= relevance {
                    continue;
                }
                ranked.pop();
            }
            let weighted = score(
                relevance,
                row.try_get("importance")?,
                row.try_get("stamp")?,
                now,
                true,
            )?;
            ranked.push((id.to_owned(), relevance, weighted));
        }
    }
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let keep = ranked.partition_point(|(_, r, _)| *r >= best - 0.18).max(3);
    ranked.truncate(keep);
    ranked.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    ranked.truncate(limit + 1);
    let ids: Vec<_> = ranked.iter().map(|(id, _, _)| id).collect();
    let memories: Vec<Memory> = sqlx::query_as(
        "SELECT m.* FROM json_each(?) ids JOIN bot_memories m ON m.id=ids.value ORDER BY ids.key",
    )
    .bind(sqlx::types::Json(ids))
    .fetch_all(conn)
    .await?;
    let hits = ranked
        .into_iter()
        .zip(memories)
        .map(|((_, relevance, score), memory)| Candidate {
            refresh: relevance >= best - 0.10 && relevance >= 0.38,
            hit: MemoryHit {
                memory,
                relevance,
                score,
            },
        })
        .collect();
    Ok(Some((hits, partial)))
}
