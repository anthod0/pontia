use super::*;
use crate::identity::{BotAccess, BotRole};
use pontia_memory::semantic::testing::{Mock, process_writes};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use tokio::time::{sleep, timeout};

async fn fixture() -> (MemoryService, SqlitePool, Arc<Mock>) {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    pontia_storage_sqlite::run_migrations(&pool).await.unwrap();
    (MemoryService::new(pool.clone()), pool, Arc::default())
}

async fn create(service: &MemoryService, text: &str) -> String {
    let command = serde_json::from_value(serde_json::json!({"action":"create","input":{
        "kind":"fact","content":text,"importance":if text=="seed" {"high"} else {"normal"},
        "workspace_id": if text=="outside" {"b"} else {"a"}
    }}))
    .unwrap();
    let MemoryResponse::Created { memory } = service
        .execute(
            &BotAccess {
                bot_id: None,
                role: BotRole::Bot,
                workspace_id: None,
            },
            command,
        )
        .await
        .unwrap()
    else {
        panic!()
    };
    memory.id
}

async fn search(service: &MemoryService, mode: SearchMode, limit: usize) -> (Vec<MemoryHit>, bool) {
    let command = MemoryCommand::Search(SearchMemories {
        bot_id: None,
        scope: SearchScope::Memory,
        before: None,
        kind: Default::default(),
        query: "部署".into(),
        mode,
        limit: Some(limit),
        workspace_id: None,
    });
    let MemoryResponse::Search {
        memory: Some(MemorySearchPage { results, has_more }),
        chat: None,
    } = service
        .execute(
            &BotAccess {
                bot_id: None,
                role: BotRole::Retrieval,
                workspace_id: Some("a".into()),
            },
            command,
        )
        .await
        .unwrap()
    else {
        panic!()
    };
    (results, has_more)
}

async fn wait_for(pool: &SqlitePool, predicate: &str) {
    timeout(Duration::from_secs(6), async {
        while !sqlx::query_scalar::<_, bool>(predicate)
            .fetch_one(pool)
            .await
            .unwrap()
        {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

async fn refreshed(pool: &SqlitePool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT content FROM bot_memories WHERE last_read_at IS NOT NULL ORDER BY content",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn fts_refreshes_only_close_matches_on_the_returned_page() {
    let (service, pool, _) = fixture().await;
    create(&service, "部署甲").await;
    create(&service, "部署乙").await;
    create(
        &service,
        "部署 one two three four five six seven eight nine ten",
    )
    .await;
    let (first, more) = search(&service, SearchMode::Fts, 1).await;
    assert!(more);
    assert_eq!(refreshed(&pool).await, [first[0].memory.content.as_str()]);
    let (all, _) = search(&service, SearchMode::Fts, 10).await;
    assert_eq!(all.len(), 3);
    assert_eq!(refreshed(&pool).await, ["部署乙", "部署甲"]);
}

#[tokio::test]
async fn semantic_refresh_requires_both_absolute_and_relative_relevance() {
    let (service, pool, mock) = fixture().await;
    service
        .semantic()
        .configure(SemanticSearch::Mock(mock))
        .await
        .unwrap();
    create(&service, "tail").await;
    wait_for(&pool, "SELECT count(*)=0 FROM bot_memory_embedding_queue").await;
    let (hits, _) = search(&service, SearchMode::Semantic, 10).await;
    assert_eq!(hits.len(), 1);
    assert!(refreshed(&pool).await.is_empty());

    create(&service, "runner").await;
    create(&service, "top").await;
    wait_for(&pool, "SELECT count(*)=0 FROM bot_memory_embedding_queue").await;
    let (hits, _) = search(&service, SearchMode::Semantic, 10).await;
    assert_eq!(hits.len(), 3);
    assert_eq!(refreshed(&pool).await, ["top"]);
}

#[tokio::test]
async fn debounce_maxp_partition_reranking_and_sparse_graph() {
    let (service, pool, mock) = fixture().await;
    let legacy = create(&service, "部署存量").await;
    service
        .semantic()
        .configure(SemanticSearch::Mock(mock.clone()))
        .await
        .unwrap();
    let seed = create(&service, "seed").await;
    create(&service, "runner").await;
    create(&service, "部署低相关").await;
    let neighbor = create(&service, "neighbor").await;
    sqlx::query(
        "INSERT INTO bot_memory_edges(memory_a_id,memory_b_id) VALUES(min(?1,?2),max(?1,?2))",
    )
    .bind(&seed)
    .bind(&neighbor)
    .execute(&pool)
    .await
    .unwrap();
    sleep(Duration::from_millis(1500)).await;
    assert!(mock.batches.lock().unwrap().is_empty());
    wait_for(&pool, "SELECT count(*)=0 FROM bot_memory_embedding_queue").await;
    assert_eq!(mock.batches.lock().unwrap().len(), 1);
    let (hits, more) = search(&service, SearchMode::Semantic, 2).await;
    assert!(more);
    assert_eq!(hits[1].memory.id, legacy);
    assert_eq!(refreshed(&pool).await, ["seed", "部署存量"]);
    let (hits, more) = search(&service, SearchMode::Auto, 10).await;
    assert!(!more);
    assert_eq!(
        hits.iter()
            .map(|h| h.memory.content.as_str())
            .collect::<Vec<_>>(),
        ["seed", "runner", "部署存量", "neighbor"]
    );
    assert!((hits[0].relevance - 0.55).abs() < 0.005);
    assert!((hits[0].score / hits[0].relevance - 1.12).abs() < 0.001);
    assert_eq!(hits[3].score, 0.);
    assert_eq!(refreshed(&pool).await, ["runner", "seed", "部署存量"]);
    assert_eq!(search(&service, SearchMode::Fts, 10).await.0.len(), 2);
    service
        .semantic()
        .backfill(BackfillAction::Start)
        .await
        .unwrap();
    wait_for(
        &pool,
        "SELECT backfill_status='completed' FROM bot_memory_semantic_state",
    )
    .await;
    let (hits, _) = search(&service, SearchMode::Auto, 10).await;
    assert_eq!(hits.len(), 3);
    assert_eq!(hits[2].memory.id, neighbor);
    mock.fail.store(true, Ordering::SeqCst);
    assert_eq!(search(&service, SearchMode::Semantic, 10).await.0.len(), 2);
}

#[tokio::test]
async fn explicit_backfill_resumes_after_pause_and_restart_and_preserves_committed_batches() {
    use BackfillAction::*;
    let (service, pool, mock) = fixture().await;
    for i in 0..12 {
        create(&service, &format!("item{i}")).await;
    }
    service
        .semantic()
        .configure(SemanticSearch::Mock(mock.clone()))
        .await
        .unwrap();
    sleep(Duration::from_millis(100)).await;
    assert!(mock.batches.lock().unwrap().is_empty());
    service.semantic().backfill(Start).await.unwrap();
    wait_for(
        &pool,
        "SELECT backfill_processed=4 FROM bot_memory_semantic_state",
    )
    .await;
    service.semantic().backfill(Pause).await.unwrap();
    drop(service);
    let service = MemoryService::new(pool.clone());
    service
        .semantic()
        .configure(SemanticSearch::Mock(mock.clone()))
        .await
        .unwrap();
    sleep(Duration::from_millis(100)).await;
    wait_for(&pool,"SELECT backfill_processed=4 AND backfill_total=12 AND backfill_cursor IS NOT NULL AND backfill_status='paused' FROM bot_memory_semantic_state").await;
    service.semantic().backfill(Resume).await.unwrap();
    wait_for(
        &pool,
        "SELECT backfill_processed=8 FROM bot_memory_semantic_state",
    )
    .await;
    service.semantic().backfill(Cancel).await.unwrap();
    wait_for(&pool,"SELECT backfill_processed=0 AND backfill_cursor IS NULL AND backfill_status='idle' FROM bot_memory_semantic_state").await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM bot_memory_embeddings")
            .fetch_one(&pool)
            .await
            .unwrap(),
        8
    );
    mock.fail.store(true, Ordering::SeqCst);
    service.semantic().backfill(Start).await.unwrap();
    wait_for(&pool,"SELECT backfill_status='failed' AND backfill_error='worker stopped' FROM bot_memory_semantic_state").await;
    mock.fail.store(false, Ordering::SeqCst);
    service.semantic().backfill(Resume).await.unwrap();
    wait_for(&pool,"SELECT backfill_status='completed' AND backfill_processed=4 AND backfill_total=4 FROM bot_memory_semantic_state").await;
    let batches = mock.batches.lock().unwrap();
    assert_eq!(batches.len(), 4);
    assert_eq!(batches[2], batches[3]);
    assert_eq!(
        batches[..3]
            .iter()
            .flatten()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        12
    );
}

#[tokio::test]
async fn edit_during_inference_discards_stale_hash_and_keeps_new_queue_entry() {
    let (service, pool, mock) = fixture().await;
    mock.hold.store(true, Ordering::SeqCst);
    service
        .semantic()
        .configure(SemanticSearch::WaitingForAssets)
        .await
        .unwrap();
    let id = create(&service, "部署").await;
    assert_eq!(search(&service, SearchMode::Auto, 10).await.0.len(), 1);
    let encoder = SemanticSearch::Mock(mock.clone());
    let work = tokio::spawn({
        let pool = pool.clone();
        async move { process_writes(&pool, &encoder).await.unwrap() }
    });
    timeout(Duration::from_secs(2), async {
        while mock.batches.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    service
        .edit_from_dashboard(MemoryEdit::Update(UpdateMemory {
            id,
            kind: MemoryKind::Fact,
            content: "new".into(),
            importance: Importance::Normal,
            occurred_at: None,
            sources: None,
        }))
        .await
        .unwrap();
    mock.release.notify_one();
    assert!(work.await.unwrap());
    assert_eq!(sqlx::query_as::<_,(String,i64)>("SELECT reason,(SELECT count(*) FROM bot_memory_embeddings) FROM bot_memory_embedding_queue").fetch_one(&pool).await.unwrap(),("update".into(),0));
}

#[tokio::test]
async fn disable_pauses_legacy_work_and_scoped_search_trims_distant_hits() {
    let (service, pool, mock) = fixture().await;
    for text in ["outside", "seed", "top", "runner", "tail"] {
        create(&service, text).await;
    }
    let index = service.semantic();
    index
        .configure(SemanticSearch::WaitingForAssets)
        .await
        .unwrap();
    index.backfill(BackfillAction::Start).await.unwrap();
    index.configure(SemanticSearch::Disabled).await.unwrap();
    index
        .configure(SemanticSearch::Mock(mock.clone()))
        .await
        .unwrap();
    wait_for(
        &pool,
        "SELECT backfill_status='paused' FROM bot_memory_semantic_state",
    )
    .await;
    index.backfill(BackfillAction::Resume).await.unwrap();
    wait_for(
        &pool,
        "SELECT backfill_status='completed' FROM bot_memory_semantic_state",
    )
    .await;
    let (hits, more) = search(&service, SearchMode::Semantic, 10).await;
    assert!(!more);
    assert_eq!(
        hits.iter()
            .map(|h| h.memory.content.as_str())
            .collect::<Vec<_>>(),
        ["top", "seed", "runner"]
    );
}

#[tokio::test]
async fn restart_drains_only_durable_writes_and_retries_worker_failure() {
    let (service, pool, mock) = fixture().await;
    create(&service, "legacy").await;
    service
        .semantic()
        .configure(SemanticSearch::WaitingForAssets)
        .await
        .unwrap();
    let id = create(&service, "runner").await;
    drop(service);

    let service = MemoryService::new(pool.clone());
    mock.fail.store(true, Ordering::SeqCst);
    service
        .semantic()
        .configure(SemanticSearch::Mock(mock.clone()))
        .await
        .unwrap();
    wait_for(&pool, "SELECT EXISTS(SELECT 1 FROM bot_memory_embedding_queue WHERE attempts=1 AND last_error IS NOT NULL)").await;
    mock.fail.store(false, Ordering::SeqCst);
    wait_for(&pool, "SELECT count(*)=0 FROM bot_memory_embedding_queue").await;
    let indexed: Vec<(String, Vec<u8>)> =
        sqlx::query_as("SELECT memory_id,content_hash FROM bot_memory_embeddings")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(indexed, [(id, Sha256::digest("runner").to_vec())]);
}

#[tokio::test]
async fn disable_and_purge_leave_cjk_search_intact() {
    let (service, pool, mock) = fixture().await;
    let id = create(&service, "部署流程").await;
    let index = service.semantic();
    index
        .configure(SemanticSearch::WaitingForAssets)
        .await
        .unwrap();
    assert_eq!(
        search(&service, SearchMode::Auto, 10).await.0[0].memory.id,
        id
    );
    index.configure(SemanticSearch::Mock(mock)).await.unwrap();
    let mut changes = index.changes();
    index.backfill(BackfillAction::Start).await.unwrap();
    changes.borrow_and_update();
    wait_for(
        &pool,
        "SELECT backfill_status='completed' FROM bot_memory_semantic_state",
    )
    .await;
    timeout(Duration::from_secs(1), changes.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(index.status().await.unwrap().indexed, 1);
    create(&service, "queued").await;
    index.configure(SemanticSearch::Disabled).await.unwrap();
    let status = index.status().await.unwrap();
    assert_eq!(status.indexed, 1);
    assert!(status.has_vectors);
    assert_eq!(
        search(&service, SearchMode::Auto, 10).await.0[0].memory.id,
        id
    );
    index.purge().await.unwrap();
    let status = index.status().await.unwrap();
    assert_eq!((status.indexed, status.unindexed), (0, 2));
    assert!(!status.has_vectors);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM bot_memory_embedding_queue")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    for mode in [SearchMode::Auto, SearchMode::Semantic, SearchMode::Fts] {
        assert_eq!(search(&service, mode, 10).await.0[0].memory.id, id);
    }
}
