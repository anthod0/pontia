use super::*;
use crate::{
    LiveOutputBatch, LiveOutputIdentity, LiveOutputProducer, LiveOutputSnapshotReplacement,
    LiveOutputSource,
    client_contract::{AgentClientCapabilities, AgentClientSpec, TEST_SPEC, test_registration},
    clients::testing,
    live_output::LiveOutputStore,
};
use pontia_core::domain::{DomainEvent, EventSource};
use serde_json::json;
use tokio::time::{sleep, timeout};

struct Fixture {
    service: TurnCommandService,
    channel: Arc<testing::Channel>,
    store: LiveOutputStore,
}

fn tool(id: &str) -> LiveOutputItem {
    serde_json::from_value(json!({"kind":"tool_call","item_id":id,"call_id":id,"tool_name":"bash","arguments":{},"status":{"phase":"running"}})).unwrap()
}

fn producer() -> LiveOutputProducer {
    LiveOutputProducer {
        identity: LiveOutputIdentity {
            session_id: "s".into(),
            turn_id: "t".into(),
            stream_id: "stream".into(),
        },
        source: LiveOutputSource::SharedBackend,
    }
}

impl Fixture {
    async fn new(stream: bool) -> Self {
        const SPEC: AgentClientSpec = AgentClientSpec {
            adapter: crate::client_contract::AgentClientAdapter {
                runtime_binding: crate::client_contract::RuntimeBindingBehavior::SharedBackend,
                ..TEST_SPEC.adapter
            },
            capabilities: AgentClientCapabilities {
                interrupt: true,
                stream_output: true,
                ..TEST_SPEC.capabilities
            },
            ..TEST_SPEC
        };
        const NO_STREAM: AgentClientSpec = AgentClientSpec {
            capabilities: AgentClientCapabilities {
                stream_output: false,
                ..SPEC.capabilities
            },
            ..SPEC
        };
        let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
            .await
            .unwrap();
        pontia_storage_sqlite::run_migrations(&pool).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO sessions(session_id,client_type,state) VALUES ('s','generic','busy');
        INSERT INTO turns(turn_id,session_id,state) VALUES ('t','s','running');",
        )
        .execute(&pool)
        .await
        .unwrap();
        let channel = testing::channel();
        let mut clients = crate::clients::ClientRegistry::default();
        let mut registration = test_registration();
        registration.session = Some(channel.clone());
        registration.spec = if stream { &SPEC } else { &NO_STREAM };
        clients.register(registration);
        let app = crate::AgentControl::builder(pool.clone(), "/unused".into())
            .clients(clients)
            .build();
        let mut service = app.turn_commands();
        let store = LiveOutputStore::default();
        service.safe.output = LiveOutputService::new(pool, store.clone());
        Self {
            service,
            channel,
            store,
        }
    }
    fn snapshot(&self, sequence: u64, items: Vec<LiveOutputItem>) {
        self.store
            .replace_snapshot(LiveOutputSnapshotReplacement {
                producer: producer(),
                sequence,
                items,
            })
            .unwrap();
    }
    fn update(&self, sequence: u64, updates: Vec<LiveOutputUpdate>) {
        self.store
            .publish_batch(LiveOutputBatch {
                producer: producer(),
                first_sequence: sequence,
                updates,
            })
            .unwrap();
    }
    fn count(&self) -> usize {
        self.channel
            .interrupt_requests
            .load(std::sync::atomic::Ordering::SeqCst)
    }
    async fn defer(&self) {
        let result = self
            .service
            .interrupt_current_turn_with_mode("s", InterruptMode::Safe)
            .await
            .unwrap();
        assert_eq!(result.data["turn"]["turn_id"], "t");
        assert_eq!(result.data["mode"], "safe");
        assert_eq!(result.data["status"], "waiting_for_tools");
        assert_eq!(self.count(), 0);
    }
    async fn finished(&self) {
        timeout(Duration::from_secs(2), async {
            while !self.service.safe.pending.lock().unwrap().is_empty() {
                sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
    }
    fn event(&self, kind: EventType, turn: &str) {
        self.service.safe.events.publish(DomainEvent::new(
            "id".into(),
            "s".into(),
            Some(turn.into()),
            EventSource::AgentClient,
            "generic".into(),
            kind,
            json!({}),
        ));
    }
}

#[tokio::test]
async fn immediate_paths_including_running_plan() {
    for case in [
        "absent",
        "empty",
        "plan",
        "interaction",
        "no_stream",
        "no_turn",
    ] {
        let f = Fixture::new(case != "no_stream").await;
        match case {
            "absent" => {}
            "empty" => f.snapshot(1, vec![]),
            "plan" => {
                let mut value = serde_json::to_value(tool("plan")).unwrap();
                value["tool_name"] = json!("plan");
                value["managed_tool_use"] =
                    json!({"tool_name":"plan","input":{"type":"plan","entries":[]}});
                f.snapshot(1, vec![serde_json::from_value(value).unwrap()]);
            }
            _ => f.snapshot(1, vec![tool("a")]),
        }
        if matches!(case, "interaction" | "no_turn") {
            sqlx::query("UPDATE sessions SET state='waiting_for_interaction'")
                .execute(&f.service.pool)
                .await
                .unwrap();
        }
        if case == "no_turn" {
            sqlx::query("UPDATE turns SET state='completed'")
                .execute(&f.service.pool)
                .await
                .unwrap();
        }
        let result = f
            .service
            .interrupt_current_turn_with_mode("s", InterruptMode::Safe)
            .await
            .unwrap();
        assert_eq!(result.data["turn"].is_null(), case == "no_turn");
        assert_eq!(result.data["mode"], "safe");
        assert_eq!(result.data["status"], "requested", "{case}");
        assert_eq!(f.count(), 1);
    }
}

#[tokio::test]
async fn serial_and_parallel_tools_restart_only_the_debounce() {
    let f = Fixture::new(true).await;
    f.snapshot(1, vec![tool("a"), tool("b")]);
    f.defer().await;
    f.snapshot(2, vec![tool("b")]);
    sleep(DEBOUNCE + Duration::from_millis(25)).await;
    assert_eq!(f.count(), 0);
    f.snapshot(3, vec![]);
    sleep(Duration::from_millis(100)).await;
    f.defer().await;
    f.snapshot(4, vec![tool("c")]);
    sleep(DEBOUNCE).await;
    assert_eq!(f.count(), 0);
    let ended = Instant::now();
    f.snapshot(5, vec![]);
    f.finished().await;
    assert!(ended.elapsed() >= DEBOUNCE);
    assert_eq!(f.count(), 1);
}

#[tokio::test]
async fn resumed_output_shortens_debounce() {
    for delta in [
        LiveOutputUpdate::AssistantTextDelta {
            item_id: "answer".into(),
            delta: "a".into(),
        },
        LiveOutputUpdate::ReasoningDelta {
            item_id: "thinking".into(),
            delta: "a".into(),
            truncated: false,
        },
    ] {
        let f = Fixture::new(true).await;
        f.snapshot(1, vec![tool("a")]);
        f.defer().await;
        f.update(
            2,
            vec![LiveOutputUpdate::ToolStatusUpdated {
                call_id: "a".into(),
                status: LiveToolStatus {
                    phase: LiveToolPhase::Ended,
                    outcome: None,
                },
            }],
        );
        f.update(3, vec![delta]);
        timeout(DEBOUNCE, f.finished()).await.unwrap();
        assert_eq!(f.count(), 1);
    }
}

#[tokio::test]
async fn duplicate_safe_keeps_original_deadline_and_times_out_once() {
    let mut f = Fixture::new(true).await;
    assert_eq!(f.service.safe.timeout, Duration::from_secs(30));
    f.service.safe.timeout = Duration::from_millis(150);
    f.snapshot(1, vec![tool("a")]);
    f.defer().await;
    let deadline = f.service.safe.pending.lock().unwrap()["s"].deadline;
    let duplicate = f
        .service
        .interrupt_turn_with_mode("s", "t", InterruptMode::Safe)
        .await
        .unwrap();
    assert_eq!(duplicate.data["status"], "waiting_for_tools");
    assert_eq!(
        deadline,
        f.service.safe.pending.lock().unwrap()["s"].deadline
    );
    f.finished().await;
    assert!(Instant::now() >= deadline);
    assert_eq!(f.count(), 1);
}

#[tokio::test]
async fn force_cancels_waiter_and_delivers_once() {
    let f = Fixture::new(true).await;
    f.snapshot(1, vec![tool("a")]);
    f.defer().await;
    let result = timeout(Duration::from_secs(1), f.service.interrupt_turn("s", "t"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.data["mode"], "force");
    assert_eq!(result.data["status"], "requested");
    assert!(f.service.safe.pending.lock().unwrap().is_empty());
    f.snapshot(2, vec![]);
    sleep(DEBOUNCE + Duration::from_millis(30)).await;
    assert_eq!(f.count(), 1);
}

#[tokio::test]
async fn terminal_events_and_shutdown_clean_up_without_delivery() {
    for kind in [
        Some(EventType::TurnCompleted),
        Some(EventType::TurnFailed),
        Some(EventType::TurnDispatchFailed),
        Some(EventType::TurnInterrupted),
        Some(EventType::SessionExited),
        Some(EventType::SessionError),
        None,
    ] {
        let f = Fixture::new(true).await;
        f.snapshot(1, vec![tool("a")]);
        f.defer().await;
        f.event(EventType::TurnCompleted, "other");
        tokio::task::yield_now().await;
        assert_eq!(f.service.safe.pending.lock().unwrap().len(), 1);
        if let Some(kind) = kind {
            f.event(kind, "t");
        } else {
            f.service.safe.shutdown.notify();
        }
        f.finished().await;
        assert_eq!(f.count(), 0);
    }
}

#[tokio::test]
async fn rechecks_tools_and_turn_after_reacquiring_actor() {
    let f = Fixture::new(true).await;
    f.snapshot(1, vec![tool("a")]);
    f.defer().await;
    let actor = f.service.scheduler.session("s");
    let guard = actor.lock().await;
    f.snapshot(2, vec![]);
    sleep(DEBOUNCE + Duration::from_millis(50)).await;
    f.snapshot(3, vec![tool("b")]);
    drop(guard);
    sleep(Duration::from_millis(50)).await;
    assert_eq!(f.count(), 0);
    sqlx::raw_sql("UPDATE turns SET state='completed'; INSERT INTO turns(turn_id,session_id,state) VALUES ('new','s','running');").execute(&f.service.pool).await.unwrap();
    f.snapshot(4, vec![]);
    f.finished().await;
    assert_eq!(f.count(), 0);
}

#[tokio::test]
async fn lagged_stream_reloads_snapshot_and_lagged_broker_rechecks_active_turn() {
    let f = Fixture::new(true).await;
    f.snapshot(1, vec![tool("a")]);
    f.defer().await;
    for seq in 2..100 {
        f.snapshot(seq, vec![]);
    }
    f.finished().await;
    assert_eq!(f.count(), 1);

    let f = Fixture::new(true).await;
    f.snapshot(1, vec![tool("a")]);
    f.defer().await;
    sqlx::query("UPDATE turns SET state='completed'")
        .execute(&f.service.pool)
        .await
        .unwrap();
    for _ in 0..1100 {
        f.event(EventType::TurnCompleted, "other");
    }
    f.finished().await;
    assert_eq!(f.count(), 0);
}
