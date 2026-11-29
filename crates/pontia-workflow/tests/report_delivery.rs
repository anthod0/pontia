use pontia_agent_control::AgentControl;
use pontia_core::delivery::{DeliveryOutcome, DeliveryTarget, TargetDispatcher};
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use pontia_workflow::{WorkflowState, repository::CreateWorkflowRecord};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
struct Dispatcher {
    calls: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
}

impl TargetDispatcher for Dispatcher {
    async fn dispatch(&self, target: &DeliveryTarget, _input: &str) -> DeliveryOutcome {
        let DeliveryTarget::Session { session_id } = target else {
            panic!("expected a Session")
        };
        let mut calls = self.calls.lock().unwrap();
        let attempts = calls.entry(session_id.clone()).or_default();
        attempts.push(Instant::now());
        match session_id.as_str() {
            "slow" if attempts.len() <= 2 => DeliveryOutcome::RetryableFailure,
            "unknown" => DeliveryOutcome::Uncertain,
            "gone" => DeliveryOutcome::PermanentFailure,
            _ => DeliveryOutcome::Delivered,
        }
    }
}

#[tokio::test]
async fn only_retryable_reports_back_off_and_other_workflows_settle_independently() {
    let home = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    let control = AgentControl::builder(pool.clone(), home.path().into()).build();
    let state = WorkflowState::new(pool.clone(), &control).await.unwrap();
    for id in ["slow", "unknown", "gone", "fast"] {
        state
            .create_workflow(CreateWorkflowRecord {
                initiator_session_id: id.into(),
                workflow_id: id.into(),
                title: id.into(),
                cwd: "/work".into(),
                state: "running".into(),
            })
            .await
            .unwrap();
        state.complete_workflow(id, id).await.unwrap();
    }
    let dispatcher = Dispatcher::default();
    let (stop, shutdown) = tokio::sync::watch::channel(false);
    let worker = tokio::spawn(state.run_delivery(home.path().into(), dispatcher.clone(), shutdown));
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let settled: i64 =
                sqlx::query_scalar("SELECT count(*) FROM workflows WHERE last_report_sequence=1")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            if settled == 4 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    stop.send(true).unwrap();
    worker.await.unwrap();
    let calls = dispatcher.calls.lock().unwrap();
    let slow = &calls["slow"];
    assert_eq!(slow.len(), 3);
    assert!(slow[1] - slow[0] >= Duration::from_secs(1));
    assert!(slow[2] - slow[1] >= Duration::from_secs(2));
    for id in ["fast", "gone", "unknown"] {
        assert_eq!(calls[id].len(), 1);
        assert!(calls[id][0] < slow[1]);
    }
}
