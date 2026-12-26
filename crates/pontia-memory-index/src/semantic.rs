use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use pontia_embed::{EmbedWorkerSupervisor, MODEL};
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqlitePool, Transaction};
use tokio::{
    sync::{Notify, watch},
    task::JoinHandle,
    time::{sleep, timeout},
};

#[derive(Debug, thiserror::Error)]
pub enum BackfillError {
    #[error("{0}")]
    InvalidInput(String),
    #[error(transparent)]
    Storage(#[from] sqlx::Error),
}

#[derive(sqlx::FromRow)]
pub struct IndexStatus {
    pub indexed: i64,
    pub unindexed: i64,
    pub vector_bytes: i64,
    pub backfill_status: String,
    pub backfill_processed: i64,
    pub backfill_total: i64,
    pub last_error: Option<String>,
    #[sqlx(default)]
    pub worker_resident: bool,
}

const RESET:&str = "UPDATE bot_memory_semantic_state SET backfill_status='idle', backfill_cursor=NULL,
                backfill_processed=0, backfill_total=0, backfill_error=NULL, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')";

const YIELD: Duration = Duration::from_millis(50);

#[derive(Default, Clone)]
pub enum SemanticSearch {
    #[default]
    Disabled,
    WaitingForAssets,
    Ready(EmbedWorkerSupervisor),
    #[cfg(feature = "test-support")]
    Mock(Arc<testing::Mock>),
}

impl SemanticSearch {
    async fn encode(&self, texts: Vec<String>) -> std::result::Result<Vec<Vec<Vec<u8>>>, String> {
        match self {
            Self::Ready(worker) => worker.documents(texts).await.map_err(|e| e.to_string()),
            #[cfg(feature = "test-support")]
            Self::Mock(mock) => mock.encode(texts).await,
            _ => unreachable!(),
        }
    }

    fn ready(&self) -> bool {
        !matches!(self, Self::Disabled | Self::WaitingForAssets)
    }

    fn finish(&self) {
        if let Self::Ready(worker) = self {
            worker.finish_backfill();
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackfillAction {
    Start,
    Pause,
    Resume,
    Cancel,
}

#[derive(Default)]
struct Runtime {
    search: SemanticSearch,
    task: Option<JoinHandle<()>>,
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

#[derive(Clone)]
pub struct SemanticIndexCoordinator {
    pool: SqlitePool,
    runtime: Arc<Mutex<Runtime>>,
    writes: Arc<Notify>,
    control: Arc<Notify>,
    changes: watch::Sender<()>,
}

impl SemanticIndexCoordinator {
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            runtime: Arc::default(),
            writes: Arc::default(),
            control: Arc::default(),
            changes: watch::Sender::new(()),
        }
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Supply a supervisor only once the local asset generation is ready.
    /// Reconfiguration stops the old consumers without deleting durable work.
    pub async fn configure(&self, search: SemanticSearch) -> sqlx::Result<()> {
        let disabled = matches!(search, SemanticSearch::Disabled);
        let mut old = self.replace_runtime(search);
        if let Some(task) = old.task.take() {
            task.abort();
            let _ = task.await;
        }
        if let SemanticSearch::Ready(worker) = &old.search {
            worker.shutdown().await;
        }
        if disabled {
            sqlx::query(
                "UPDATE bot_memory_semantic_state SET backfill_status='paused',
                updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE backfill_status='running'",
            )
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    fn replace_runtime(&self, search: SemanticSearch) -> Runtime {
        let mut rt = self.runtime.lock().unwrap();
        let old = std::mem::take(&mut *rt);
        rt.search = search.clone();
        if search.ready() {
            let pool = self.pool.clone();
            let writes = self.writes.clone();
            let control = self.control.clone();
            let changes = self.changes.clone();
            rt.task = Some(tokio::spawn(async move {
                tokio::join!(
                    incremental(&pool, &search, &writes, &changes),
                    backfill(&pool, &search, &control, &changes)
                );
            }));
        }
        old
    }

    pub async fn query(&self, text: String) -> Option<Vec<f32>> {
        let search = self.runtime.lock().unwrap().search.clone();
        let vector = match search {
            SemanticSearch::Ready(worker) => worker.query(text).await.ok()?,
            #[cfg(feature = "test-support")]
            SemanticSearch::Mock(mock) => mock.query(&text)?,
            _ => return None,
        };
        (vector.len() == pontia_embed::DIM && vector.iter().all(|v| v.is_finite()))
            .then_some(vector)
    }

    pub async fn maintain(
        &self,
        mut tx: Transaction<'_, Sqlite>,
        id: &str,
        eligible: bool,
        reason: &str,
    ) -> sqlx::Result<()> {
        if reason != "create" {
            sqlx::query("DELETE FROM bot_memory_embeddings WHERE memory_id = ?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM bot_memory_embedding_queue WHERE memory_id = ?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        let enqueue = eligible
            && !matches!(
                self.runtime.lock().unwrap().search,
                SemanticSearch::Disabled
            );
        if enqueue {
            sqlx::query("INSERT INTO bot_memory_embedding_queue(memory_id, reason) VALUES (?, ?)")
                .bind(id)
                .bind(reason)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        if enqueue {
            self.writes.notify_one();
        }
        Ok(())
    }

    pub fn changes(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }

    pub async fn status(&self) -> sqlx::Result<IndexStatus> {
        let mut status = sqlx::query_as::<_,IndexStatus>(
            "WITH eligible AS (
              SELECT EXISTS(SELECT 1 FROM bot_memory_embeddings WHERE memory_id=m.id AND model_id=?) AS indexed
              FROM bot_memories m WHERE archived=0 AND kind IN ('fact','lesson')
            )
            SELECT (SELECT count(*) FROM eligible WHERE indexed) AS indexed,
            (SELECT count(*) FROM eligible WHERE NOT indexed) AS unindexed,
            (SELECT coalesce(sum(length(vector)),0) FROM bot_memory_embeddings) AS vector_bytes,
            backfill_status,backfill_processed,backfill_total,
            coalesce(backfill_error,(SELECT last_error FROM bot_memory_embedding_queue WHERE last_error IS NOT NULL ORDER BY enqueued_at DESC LIMIT 1)) AS last_error FROM bot_memory_semantic_state"
        ).bind(MODEL).fetch_one(&self.pool).await?;
        status.worker_resident = matches!(&self.runtime.lock().unwrap().search,SemanticSearch::Ready(worker) if worker.resident());
        Ok(status)
    }

    pub async fn purge(&self) -> sqlx::Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("DELETE FROM bot_memory_embeddings")
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM bot_memory_embedding_queue")
            .execute(&mut *tx)
            .await?;
        sqlx::query(RESET).execute(&mut *tx).await?;
        tx.commit().await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn backfill(&self, action: BackfillAction) -> Result<(), BackfillError> {
        use BackfillAction::*;
        if matches!(action, Start | Resume)
            && matches!(
                self.runtime.lock().unwrap().search,
                SemanticSearch::Disabled
            )
        {
            return Err(BackfillError::InvalidInput(
                "Enable semantic search first".into(),
            ));
        }
        let sql = match action {
            Start => "UPDATE bot_memory_semantic_state SET backfill_status='running', backfill_cursor=NULL,
                backfill_processed=0, backfill_error=NULL, backfill_total=(
                  SELECT count(*) FROM bot_memories m WHERE archived=0 AND kind <> 'user'
                  AND NOT EXISTS (SELECT 1 FROM bot_memory_embeddings WHERE memory_id=m.id AND model_id=?)
                  AND NOT EXISTS (SELECT 1 FROM bot_memory_embedding_queue WHERE memory_id=m.id)
                ), updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE backfill_status IN ('idle','completed')",
            Resume => "UPDATE bot_memory_semantic_state SET backfill_status='running', backfill_error=NULL,
                updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE backfill_status IN ('paused','failed')",
            Pause => "UPDATE bot_memory_semantic_state SET backfill_status='paused',
                updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE backfill_status='running'",
            Cancel => RESET,
        };
        let mut query = sqlx::query(sql);
        if matches!(action, Start) {
            query = query.bind(MODEL);
        }
        if query.execute(&self.pool).await?.rows_affected() == 0 {
            return Err(BackfillError::InvalidInput(
                "Invalid backfill transition".into(),
            ));
        }
        self.control.notify_one();
        self.changes.send_replace(());
        Ok(())
    }
}

async fn incremental(
    pool: &SqlitePool,
    search: &SemanticSearch,
    writes: &Notify,
    changes: &watch::Sender<()>,
) {
    'debounce: loop {
        // Drain durable work after restart too. Bound the quiet window under continuous writes.
        let _ = timeout(Duration::from_secs(10), async {
            while timeout(Duration::from_secs(2), writes.notified())
                .await
                .is_ok()
            {}
        })
        .await;
        loop {
            let result = batch(pool, search, false).await;
            changes.send_replace(());
            match result {
                Ok(true) => tokio::select! {
                    _ = writes.notified() => continue 'debounce,
                    _ = sleep(YIELD) => {}
                },
                Ok(false) => break,
                Err(e) => {
                    tracing::warn!(%e, "memory indexing failed");
                    sleep(Duration::from_secs(10)).await;
                }
            }
        }
        writes.notified().await;
    }
}

async fn backfill(
    pool: &SqlitePool,
    search: &SemanticSearch,
    control: &Notify,
    changes: &watch::Sender<()>,
) {
    loop {
        let result = tokio::select! {
            biased;
            _ = control.notified() => continue,
            result = batch(pool, search, true) => result,
        };
        changes.send_replace(());
        match result {
            Ok(true) => sleep(YIELD).await,
            Ok(false) => {
                search.finish();
                control.notified().await;
            }
            Err(e) => {
                tracing::warn!(%e, "memory backfill failed");
                sleep(Duration::from_secs(10)).await;
            }
        }
    }
}

async fn batch(pool: &SqlitePool, search: &SemanticSearch, legacy: bool) -> sqlx::Result<bool> {
    let rows: Vec<(String, String)> = if legacy {
        let Some(cursor) = sqlx::query_scalar::<_, String>(
            "SELECT coalesce(backfill_cursor,'') FROM bot_memory_semantic_state WHERE backfill_status='running'"
        ).fetch_optional(pool).await? else {
            return Ok(false);
        };
        sqlx::query_as(
            "SELECT m.id,m.content FROM bot_memories m
            WHERE m.id > ?
            AND m.archived=0 AND m.kind <> 'user'
            AND NOT EXISTS (SELECT 1 FROM bot_memory_embeddings WHERE memory_id=m.id AND model_id=?)
            AND NOT EXISTS (SELECT 1 FROM bot_memory_embedding_queue WHERE memory_id=m.id)
            ORDER BY m.id LIMIT 4",
        )
        .bind(cursor)
        .bind(MODEL)
        .fetch_all(pool)
        .await?
    } else {
        sqlx::query_as("SELECT m.id,m.content FROM bot_memory_embedding_queue q JOIN bot_memories m ON m.id=q.memory_id
            WHERE m.archived=0 AND m.kind <> 'user' ORDER BY q.attempts, q.enqueued_at, m.id LIMIT 4")
            .fetch_all(pool).await?
    };
    if rows.is_empty() {
        if legacy {
            sqlx::query("UPDATE bot_memory_semantic_state SET backfill_status='completed', backfill_total=backfill_processed,
                updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE backfill_status='running'").execute(pool).await?;
        }
        return Ok(false);
    }
    let vectors = search
        .encode(rows.iter().map(|(_, content)| content.clone()).collect())
        .await;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    if legacy
        && !sqlx::query_scalar::<_, bool>(
            "SELECT backfill_status='running' FROM bot_memory_semantic_state",
        )
        .fetch_one(&mut *tx)
        .await?
    {
        return Ok(false);
    }
    let vectors = match vectors {
        Ok(v) => v,
        Err(error) => {
            if legacy {
                sqlx::query("UPDATE bot_memory_semantic_state SET backfill_status='failed', backfill_error=?,
                    updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')").bind(error).execute(&mut *tx).await?;
            } else {
                let mut retry = false;
                for (id, content) in &rows {
                    let attempts = sqlx::query_scalar::<_, i64>("UPDATE bot_memory_embedding_queue SET attempts=attempts+1,last_error=?
                        WHERE memory_id=? AND EXISTS (SELECT 1 FROM bot_memories WHERE id=memory_id AND content=?)
                        RETURNING attempts")
                        .bind(&error).bind(id).bind(content).fetch_optional(&mut *tx).await?;
                    retry |= attempts.is_some_and(|n| n < 3);
                }
                tx.commit().await?;
                if retry {
                    sleep(Duration::from_secs(2)).await;
                }
                return Ok(retry);
            }
            tx.commit().await?;
            return Ok(false);
        }
    };
    let mut processed = 0;
    for ((id, content), chunks) in rows.iter().zip(vectors) {
        let current: Option<String> = sqlx::query_scalar(
            "SELECT content FROM bot_memories m
            WHERE id=? AND archived=0 AND kind <> 'user'
            AND EXISTS(SELECT 1 FROM bot_memory_embedding_queue WHERE memory_id=m.id) = ?",
        )
        .bind(id)
        .bind(!legacy)
        .fetch_optional(&mut *tx)
        .await?;
        let hash = Sha256::digest(content);
        if !current.is_some_and(|text| Sha256::digest(text) == hash) {
            continue;
        }
        sqlx::query("DELETE FROM bot_memory_embeddings WHERE memory_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        for (index, chunk) in chunks.into_iter().enumerate() {
            sqlx::query("INSERT INTO bot_memory_embeddings(memory_id,chunk_index,model_id,content_hash,quant_format,dim,vector)
                VALUES (?,?,?,?,'i8_scale',?,?)").bind(id).bind(index as i64).bind(MODEL).bind(&hash[..])
                .bind(pontia_embed::DIM as i64).bind(chunk).execute(&mut *tx).await?;
        }
        if !legacy {
            sqlx::query("DELETE FROM bot_memory_embedding_queue WHERE memory_id=?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        processed += 1;
    }
    if legacy {
        sqlx::query("UPDATE bot_memory_semantic_state SET backfill_cursor=?, backfill_processed=backfill_processed+?,
            updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')").bind(&rows.last().unwrap().0).bind(processed).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(true)
}

#[cfg(feature = "test-support")]
pub mod testing;
