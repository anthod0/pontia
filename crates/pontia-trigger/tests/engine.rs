use jiff::Timestamp;
use pontia_core::{
    Error,
    delivery::{DeliveryOutcome, DeliveryTarget, TargetDispatcher},
};
use pontia_trigger::{
    sampler::{LoadSampler, SystemLoadSample, Task},
    *,
};
use serde_json::json;
use sqlx::{SqlitePool, sqlite::SqlitePoolOptions};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU8, Ordering},
};
use std::time::Duration;
use tokio::sync::watch;

#[derive(Default)]
struct Cpu(AtomicU8);
impl LoadSampler for Cpu {
    fn sample<'a>(&'a self, _: Option<&'a str>) -> Task<'a, SystemLoadSample> {
        Box::pin(async move {
            let cpu = self.0.load(Ordering::Relaxed);
            if cpu > 100 {
                return Err(Error::Unavailable("sample error".into()));
            }
            Ok(SystemLoadSample {
                cpu_percent: cpu.into(),
                ..Default::default()
            })
        })
    }
}
struct Dispatch(DeliveryOutcome, Mutex<Vec<String>>);
impl TargetDispatcher for Dispatch {
    async fn dispatch(&self, _: &DeliveryTarget, message: &str) -> DeliveryOutcome {
        self.1.lock().unwrap().push(message.into());
        self.0
    }
}
struct Fixture {
    db: SqlitePool,
    s: TriggerService,
    id: String,
    cpu: Arc<Cpu>,
    dispatch: Dispatch,
    now: Timestamp,
}

impl Fixture {
    async fn new(sustain: u32, outcome: DeliveryOutcome) -> Self {
        let db = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        pontia_storage_sqlite::run_migrations(&db).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO bots(bot_id, name, client_type, client_key, model) VALUES('b',
             'B', 'c', 'k', 'm'), ('bb', 'BB', 'c', 'k', 'm');
             INSERT INTO bot_topics(id, bot_id, title) VALUES ('t', 'b', 'T'), ('tt',
             'bb', 'TT');
             INSERT INTO sessions(session_id, client_type, state) VALUES ('s', 'c',
             'idle'), ('x', 'c', 'exited')",
        )
        .execute(&db)
        .await
        .unwrap();
        let cpu = Arc::new(Cpu::default());
        let s = TriggerService::with_sampler(db.clone(), cpu.clone());
        let cfg = json!({"cpu_percent":90,"sustain_sec":sustain,"notify_on_recovery":true});
        let id = s
            .create(CreateTrigger {
                name: "cpu <&".into(),
                source_config: cfg,
                action_config: ActionConfig {
                    note: Some("Check CPU".into()),
                },
                target: DeliveryTarget::bot("b"),
                disabled: false,
                poll_interval_sec: Some(5),
                cooldown_sec: None,
            })
            .await
            .unwrap();
        Self {
            db,
            s,
            id,
            cpu,
            dispatch: Dispatch(outcome, Mutex::default()),
            now: Timestamp::now() + Duration::from_secs(1),
        }
    }
    async fn tick(&self, t: u64, cpu: u8) {
        self.cpu.0.store(cpu, Ordering::Relaxed);
        let (_tx, rx) = watch::channel(false);
        self.s
            .poll(
                &self.id,
                self.now + Duration::from_secs(t),
                &self.dispatch,
                rx,
            )
            .await
            .unwrap()
    }
    async fn row(&self) -> TriggerRow {
        self.s.get(&self.id).await.unwrap()
    }
    async fn events(&self) -> Vec<TriggerEvent> {
        self.s.events(&self.id, 99, None).await.unwrap()
    }
    async fn transfer(&self, target: DeliveryTarget, enable: bool) {
        self.s
            .transfer(&self.id, TransferTrigger { target, enable })
            .await
            .unwrap()
    }
}

fn session(id: &str) -> DeliveryTarget {
    DeliveryTarget::Session {
        session_id: id.into(),
    }
}

#[tokio::test]
async fn sustained_edges_recovery_and_merged_suppression() {
    let f = Fixture::new(5, DeliveryOutcome::Delivered).await;
    f.tick(0, 90).await;
    assert_eq!(f.row().await.source_state["phase"], "pending");
    f.tick(5, 89).await;
    assert_eq!(f.row().await.source_state["phase"], "ok");
    f.tick(10, 90).await;
    f.tick(140, 90).await;
    assert!(f.events().await.is_empty());
    f.tick(145, 90).await;
    let until = f.row().await.cooldown_until;
    f.tick(150, 87).await;
    assert_eq!(f.row().await.source_state["phase"], "alerting");
    f.tick(155, 85).await;
    for t in [160, 180] {
        f.tick(t, 90).await;
        f.tick(t + 5, 91).await;
        f.tick(t + 10, 99).await;
        f.tick(t + 15, 70).await;
    }
    assert_eq!(f.row().await.cooldown_until, until);
    let events = f.events().await;
    assert_eq!(
        events
            .iter()
            .map(|e| e.event_kind.as_str())
            .collect::<Vec<_>>(),
        ["suppressed", "recovered", "fired"]
    );
    assert_eq!(events[0].occurrence_count, 2);
    assert_eq!(
        events[0].summary,
        format!("Cooldown active until {}", until.unwrap())
    );
    assert_eq!(events[1].summary, "cpu <&: recovered");
    assert_eq!(events[2].payload["sample"]["cpu_percent"], 90.0);
    assert_eq!(events[2].payload["breached"][0], events[2].summary);
    assert_eq!(events[1].delivery_status, "delivered");
    {
        let messages = f.dispatch.1.lock().unwrap();
        assert_eq!(messages.len(), 2);
        for message in messages.iter() {
            assert!(message.contains("\n\nTrigger "));
            assert!(!message.contains("UNTRUSTED MESSAGE"));
            assert!(message.ends_with("\nRule note: Check CPU"));
        }
    }
    assert_eq!(
        f.s.events(&f.id, 1, Some(&events[0].event_id))
            .await
            .unwrap()[0]
            .event_id,
        events[1].event_id
    );
}

#[tokio::test]
async fn absent_interval_skips_scheduling_and_direct_polls() {
    let f = Fixture::new(0, DeliveryOutcome::Delivered).await;
    f.s.disable(&f.id).await.unwrap();
    sqlx::query("UPDATE triggers SET poll_interval_sec=NULL WHERE trigger_id=?")
        .bind(&f.id)
        .execute(&f.db)
        .await
        .unwrap();
    f.s.enable(&f.id).await.unwrap();
    let before = f.row().await;
    assert!(before.enabled && before.next_check_at.is_none());
    f.tick(0, 99).await;
    assert_eq!(f.row().await, before);
    assert!(f.events().await.is_empty());
}

#[tokio::test]
async fn automatic_disable_keeps_only_the_last_load_sample() {
    let f = Fixture::new(0, DeliveryOutcome::Delivered).await;
    f.tick(0, 99).await;
    let sample = f.row().await.source_state["last_sample"].clone();
    TriggerService::disable_for_bot(&mut f.db.acquire().await.unwrap(), "b", None)
        .await
        .unwrap();
    let row = f.row().await;
    assert!(!row.enabled && row.next_check_at.is_none());
    assert_eq!(row.source_state.0, json!({"last_sample":sample}));
    let view = f.s.describe(&f.id).await.unwrap();
    assert_eq!(view.load.unwrap().phase, source::Phase::Ok);
}

#[tokio::test]
async fn live_probe_and_sampling_errors() {
    let f = Fixture::new(0, DeliveryOutcome::Delivered).await;
    f.tick(0, 30).await;
    let persisted = f.row().await;
    f.tick(5, 31).await;
    assert_eq!(f.row().await, persisted);
    assert_eq!(
        f.s.describe(&f.id)
            .await
            .unwrap()
            .load
            .unwrap()
            .last_sample
            .as_ref()
            .unwrap()
            .cpu_percent,
        31.
    );
    f.tick(60, 50).await;
    assert_ne!(f.row().await.last_checked_at, persisted.last_checked_at);
    f.tick(65, 99).await;
    f.tick(70, 255).await;
    assert_eq!(f.row().await.consecutive_errors, 1);
    assert_eq!(f.row().await.source_state["phase"], "alerting");
    f.tick(75, 98).await;
    assert!(f.row().await.last_error.is_none());
    assert_eq!(f.events().await.len(), 1);
}

#[tokio::test]
async fn test_isolation_and_invalid_target() {
    let f = Fixture::new(0, DeliveryOutcome::RetryableFailure).await;
    f.s.disable(&f.id).await.unwrap();
    let before = f.row().await;
    let preview = f.s.dry_run(&f.id).await.unwrap().message;
    assert!(preview.contains(r#"event="fired""#));
    assert!(preview.contains("\n\nTrigger fired: cpu &lt;&"));
    assert!(!preview.contains("UNTRUSTED MESSAGE"));
    assert!(f.events().await.is_empty());
    let mut changes = f.s.subscribe_changes();
    let e = f.s.test_fire(&f.id, &f.dispatch).await.unwrap();
    assert_eq!(changes.try_recv().unwrap(), before.delivery_target());
    assert_eq!(changes.try_recv().unwrap(), before.delivery_target());
    let snapshot = sqlx::query_as::<_, (String, String, Option<String>)>(
        "SELECT trigger_name, source_kind, note FROM trigger_events WHERE event_id=?",
    )
    .bind(&e.event_id)
    .fetch_one(&f.db)
    .await
    .unwrap();
    assert_eq!(
        snapshot,
        (
            before.name.clone(),
            before.source_kind.clone(),
            before.action_config.note.clone()
        )
    );
    assert_eq!(e.delivery_status, "retryable_failure");
    assert_eq!(f.row().await, before);
    assert_eq!(f.dispatch.1.lock().unwrap().len(), 1);
    assert!(f.dispatch.1.lock().unwrap()[0].contains("\n\n[TEST FIRE"));
    sqlx::query("DELETE FROM bots WHERE bot_id='b'")
        .execute(&f.db)
        .await
        .unwrap();
    assert_eq!(
        f.s.dry_run(&f.id).await.unwrap().invalid_reason,
        Some("bot_deleted")
    );
    assert!(matches!(
        f.s.test_fire(&f.id, &f.dispatch).await,
        Err(Error::Conflict {
            code: "bot_deleted",
            ..
        })
    ));
    assert_eq!(f.events().await.len(), 1);
    assert_eq!(f.row().await, before);
}

#[tokio::test]
async fn transactional_invalidation_and_transfer() {
    let f = Fixture::new(0, DeliveryOutcome::Delivered).await;
    f.transfer(DeliveryTarget::bot_topic("b", "t"), false).await;
    let mut tx = f.db.begin().await.unwrap();
    TriggerService::disable_for_bot(&mut tx, "b", Some("t"))
        .await
        .unwrap();
    TriggerService::disable_for_bot(&mut tx, "b", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let before = f.row().await;
    assert_eq!(before.disabled_reason.as_deref(), Some("topic_archived"));
    for target in [session("x"), DeliveryTarget::bot_topic("b", "tt")] {
        assert!(
            f.s.transfer(
                &f.id,
                TransferTrigger {
                    target,
                    enable: true
                }
            )
            .await
            .is_err()
        );
        assert_eq!(f.row().await, before);
    }
    f.transfer(session("s"), false).await;
    assert_eq!(f.row().await.disabled_reason.as_deref(), Some("manual"));
    f.transfer(DeliveryTarget::bot_topic("bb", "tt"), true)
        .await;
    TriggerService::disable_for_bot(&mut f.db.acquire().await.unwrap(), "b", None)
        .await
        .unwrap();
    assert!(f.row().await.enabled);
    TriggerService::disable_for_bot(&mut f.db.acquire().await.unwrap(), "bb", None)
        .await
        .unwrap();
    assert_eq!(
        f.row().await.disabled_reason.as_deref(),
        Some("bot_deleted")
    );
    f.transfer(DeliveryTarget::bot("b"), true).await;
    assert!(f.row().await.enabled);
}

#[tokio::test]
async fn permanent_failure_requires_authoritative_invalidation() {
    let f = Fixture::new(0, DeliveryOutcome::PermanentFailure).await;
    f.tick(0, 99).await;
    assert!(f.row().await.enabled);
    assert_eq!(f.events().await[0].delivery_status, "permanent_failure");
    f.transfer(session("s"), true).await;
    sqlx::query("UPDATE sessions SET state='error'")
        .execute(&f.db)
        .await
        .unwrap();
    f.tick(5, 99).await;
    assert_eq!(
        f.row().await.disabled_reason.as_deref(),
        Some("target_unavailable")
    );
    assert_eq!(f.events().await[1].target_id, "b");
}
struct RacingDispatcher {
    service: TriggerService,
    id: String,
    db: SqlitePool,
    outcome: DeliveryOutcome,
}

impl TargetDispatcher for RacingDispatcher {
    async fn dispatch(&self, target: &DeliveryTarget, _: &str) -> DeliveryOutcome {
        assert_eq!(target, &DeliveryTarget::bot("b"));
        self.service
            .transfer(
                &self.id,
                TransferTrigger {
                    target: session("s"),
                    enable: true,
                },
            )
            .await
            .unwrap();
        sqlx::query("DELETE FROM bots WHERE bot_id='b'")
            .execute(&self.db)
            .await
            .unwrap();
        self.outcome
    }
}

#[tokio::test]
async fn transfer_during_dispatch_prevents_disable_or_retry() {
    for outcome in [
        DeliveryOutcome::PermanentFailure,
        DeliveryOutcome::RetryableFailure,
    ] {
        let f = Fixture::new(0, outcome).await;
        f.cpu.0.store(99, Ordering::Relaxed);
        let (_tx, rx) = watch::channel(false);
        let dispatcher = RacingDispatcher {
            service: f.s.clone(),
            id: f.id.clone(),
            db: f.db.clone(),
            outcome,
        };
        f.s.poll(&f.id, f.now, &dispatcher, rx).await.unwrap();
        let row = f.row().await;
        assert!(row.enabled && row.cooldown_until.is_none());
        assert_eq!(row.target_version, 2);
        assert_eq!(row.delivery_target(), session("s"));
        let e = &f.events().await[0];
        assert_eq!(e.target_id, "b");
        if outcome == DeliveryOutcome::PermanentFailure {
            assert_eq!(e.delivery_status, "target_unavailable")
        } else {
            assert_eq!(
                e.delivery_error.as_deref(),
                Some("aborted: trigger updated or disabled")
            )
        }
    }
}

#[tokio::test]
async fn engine_dispatches_once_on_uncertain_and_shuts_down() {
    let f = Fixture::new(0, DeliveryOutcome::Uncertain).await;
    f.cpu.0.store(99, Ordering::Relaxed);
    let (tx, rx) = watch::channel(false);
    let worker = tokio::spawn(
        f.s.clone()
            .run_engine(Dispatch(DeliveryOutcome::Uncertain, Mutex::default()), rx),
    );
    tokio::time::timeout(Duration::from_secs(5), async {
        while f
            .events()
            .await
            .first()
            .is_none_or(|e| e.delivery_status != "uncertain")
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    tx.send(true).unwrap();
    worker.await.unwrap();
    assert!(f.row().await.enabled);
}

#[tokio::test]
async fn retry_exhaustion_and_shutdown() {
    let f = Fixture::new(0, DeliveryOutcome::RetryableFailure).await;
    f.tick(0, 99).await;
    assert_eq!(f.dispatch.1.lock().unwrap().len(), 4);
    assert_eq!(f.events().await[0].delivery_status, "retryable_failure");
    assert!(f.row().await.enabled);
    f.transfer(session("s"), true).await;
    let (_tx, rx) = watch::channel(true);
    f.s.poll(&f.id, f.now + Duration::from_secs(30), &f.dispatch, rx)
        .await
        .unwrap();
    assert_eq!(f.dispatch.1.lock().unwrap().len(), 5);
    assert_eq!(
        f.events().await[0].delivery_error.as_deref(),
        Some("aborted: shutdown")
    );
}

#[tokio::test]
async fn history_is_bounded_and_test_preserves_pending_state() {
    let f = Fixture::new(60, DeliveryOutcome::Delivered).await;
    f.tick(0, 99).await;
    let before = f.row().await;
    sqlx::query(
        "WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<500)
         INSERT INTO trigger_events(event_id, trigger_id, trigger_name, source_kind, event_kind, summary,
         action_kind, target_kind, target_application_id, target_id, delivery_status,
         occurred_at)
         SELECT 'old'||i, ?, 'queued', 'github', 'test', 'test', 'notify', 'application', 'bot', 'b',
         'delivered', '2000-01-01T00:00:00.000Z' FROM seq",
    )
    .bind(&f.id)
    .execute(&f.db)
    .await
    .unwrap();
    f.s.test_fire(&f.id, &f.dispatch).await.unwrap();
    assert_eq!(f.s.events(&f.id, 501, None).await.unwrap().len(), 500);
    assert_eq!(f.row().await, before);
    f.s.delete(&f.id).await.unwrap();
    assert!(f.events().await.is_empty());
}

#[tokio::test]
async fn enabling_during_an_edit_keeps_the_target_and_cooldown() {
    let f = Fixture::new(0, DeliveryOutcome::Delivered).await;
    f.tick(0, 95).await;
    let before = f.row().await;
    assert!(before.cooldown_until.is_some());
    f.s.disable(&f.id).await.unwrap();
    f.s.update_rule(
        &f.id,
        UpdateTrigger {
            name: Some("Renamed".into()),
            ..Default::default()
        },
        Some(true),
    )
    .await
    .unwrap();
    let after = f.row().await;
    assert!(after.enabled);
    assert_eq!(after.name, "Renamed");
    assert_eq!(after.cooldown_until, before.cooldown_until);
    assert_eq!(after.target_version, before.target_version);
}

impl Fixture {
    async fn watch(config: serde_json::Value, cooldown: u32) -> Self {
        let mut f = Self::new(0, DeliveryOutcome::Delivered).await;
        f.id =
            f.s.create_source(
                "path_watch",
                CreateTrigger {
                    name: "Files".into(),
                    source_config: config,
                    action_config: ActionConfig::default(),
                    target: DeliveryTarget::bot("b"),
                    disabled: false,
                    poll_interval_sec: Some(5),
                    cooldown_sec: Some(cooldown),
                },
            )
            .await
            .unwrap();
        f.tick(0, 0).await;
        assert!(f.events().await.is_empty());
        assert!(f.row().await.source_state["snapshot"].is_object());
        f
    }
}

#[tokio::test]
async fn path_watch_file_baseline_preview_and_cooldown() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("report");
    let f = Fixture::watch(json!({"path":path}), 20).await;
    std::fs::write(&path, "a").unwrap();
    let preview = f.s.dry_run(&f.id).await.unwrap();
    assert_eq!(preview.evaluation["changes"][0]["change"], "created");
    assert_eq!(
        f.s.test_fire(&f.id, &f.dispatch).await.unwrap().event_kind,
        "test"
    );
    f.tick(5, 0).await;
    assert_eq!(f.events().await[0].event_kind, "fired");
    std::fs::write(&path, "longer").unwrap();
    f.tick(10, 0).await;
    assert_eq!(
        f.events().await[0].payload["changes"][0]["change"],
        "modified"
    );
    std::fs::remove_file(&path).unwrap();
    f.tick(15, 0).await;
    f.tick(25, 0).await;
    let events = f.events().await;
    assert_eq!(events.len(), 3);
    assert_eq!(events[0].event_kind, "suppressed");
    assert_eq!(events[0].occurrence_count, 2);
    assert_eq!(f.row().await.source_state["snapshot"], json!({}));
}

#[tokio::test]
async fn path_watch_directory_only_reports_matching_direct_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join("sub.csv")).unwrap();
    let f = Fixture::watch(json!({"path":root,"extension":".csv"}), 0).await;
    std::fs::write(root.join("sub.csv/nested.csv"), "x").unwrap();
    std::fs::write(root.join("ignored.txt"), "x").unwrap();
    f.tick(5, 0).await;
    assert!(f.events().await.is_empty());
    let path = root.join("file.csv");
    std::fs::write(&path, "a").unwrap();
    f.tick(10, 0).await;
    std::fs::write(&path, "ab").unwrap();
    f.tick(15, 0).await;
    std::fs::remove_file(path).unwrap();
    f.tick(20, 0).await;
    f.tick(25, 0).await;
    let events = f.events().await;
    assert_eq!(events.len(), 3);
    for (event, change) in events.iter().zip(["removed", "modified", "created"]) {
        assert_eq!(
            event.payload["changes"],
            json!([{"name":"file.csv","change":change}])
        );
    }
}

#[tokio::test]
async fn archived_bot_blocks_trigger_delivery_until_manual_reactivation() {
    let f = Fixture::new(0, DeliveryOutcome::Delivered).await;
    f.transfer(DeliveryTarget::bot_topic("b", "t"), true).await;
    let mut tx = f.db.begin().await.unwrap();
    sqlx::query("UPDATE bots SET archived_at='now' WHERE bot_id='b'")
        .execute(&mut *tx)
        .await
        .unwrap();
    TriggerService::disable_for_bot(&mut tx, "b", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        f.row().await.disabled_reason.as_deref(),
        Some("bot_archived")
    );
    assert!(matches!(
        f.s.test_fire(&f.id, &f.dispatch).await,
        Err(Error::Conflict {
            code: "bot_archived",
            ..
        })
    ));
    sqlx::query("UPDATE bots SET archived_at=NULL WHERE bot_id='b'")
        .execute(&f.db)
        .await
        .unwrap();
    assert!(!f.row().await.enabled);
    f.transfer(DeliveryTarget::bot("b"), true).await;
    assert!(f.row().await.enabled);
}
