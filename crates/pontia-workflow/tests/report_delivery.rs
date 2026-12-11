use pontia_agent_control::AgentControl;
use pontia_core::delivery::{DeliveryOutcome, DeliveryTarget, TargetDispatcher};
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use pontia_workflow::{
    WorkflowState,
    repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
struct Dispatcher {
    calls: Arc<Mutex<HashMap<String, Vec<DispatchCall>>>>,
}

struct DispatchCall {
    at: Instant,
    input: String,
}

impl TargetDispatcher for Dispatcher {
    async fn dispatch(&self, target: &DeliveryTarget, input: &str) -> DeliveryOutcome {
        let target_id = match target {
            DeliveryTarget::Session { session_id } => session_id,
            DeliveryTarget::Application { target_id, .. } => target_id,
        };
        let mut calls = self.calls.lock().unwrap();
        let attempts = calls.entry(target_id.clone()).or_default();
        attempts.push(DispatchCall {
            at: Instant::now(),
            input: input.to_string(),
        });
        match target_id.as_str() {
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
                initiator_session_id: Some(id.into()),
                workflow_id: id.into(),
                title: id.into(),
                cwd: "/work".into(),
                state: "running".into(),
            })
            .await
            .unwrap();
        state.complete_workflow(id).await.unwrap();
    }
    let dispatcher = Dispatcher::default();
    let (stop, shutdown) = tokio::sync::watch::channel(false);
    let worker = tokio::spawn(state.run_delivery(dispatcher.clone(), shutdown));
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let settled: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM workflows WHERE delivered_report_revision=report_revision AND report_revision=1",
            )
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
    assert!(slow[1].at - slow[0].at >= Duration::from_secs(1));
    assert!(slow[2].at - slow[1].at >= Duration::from_secs(2));
    for id in ["fast", "gone", "unknown"] {
        assert_eq!(calls[id].len(), 1);
        assert!(calls[id][0].at < slow[1].at);
    }
}

fn node(
    workflow_id: &str,
    node_id: &str,
    node_key: &str,
    depends_on: &[&str],
    step_index: i64,
) -> CreateWorkflowNodeRecord {
    CreateWorkflowNodeRecord {
        node_id: node_id.into(),
        workflow_id: workflow_id.into(),
        node_key: node_key.into(),
        depends_on: depends_on.iter().map(|value| (*value).into()).collect(),
        step_index,
        phase: "Test".into(),
        title: format!("{node_key} title"),
        instructions: "Test instructions".into(),
        execution_profile_id: None,
    }
}

async fn delivered_input(state: WorkflowState, dispatcher: Dispatcher, target_id: &str) -> String {
    let (stop, shutdown) = tokio::sync::watch::channel(false);
    let worker = tokio::spawn(state.run_delivery(dispatcher.clone(), shutdown));
    let input = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(input) = dispatcher
                .calls
                .lock()
                .unwrap()
                .get(target_id)
                .and_then(|calls| calls.first())
                .map(|call| call.input.clone())
            {
                break input;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    stop.send(true).unwrap();
    worker.await.unwrap();
    input
}

#[tokio::test]
async fn completed_report_includes_every_leaf_output_in_definition_order() {
    let home = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    let control = AgentControl::builder(pool.clone(), home.path().into()).build();
    let state = WorkflowState::new(pool.clone(), &control).await.unwrap();
    state
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("completed_target".into()),
                workflow_id: "wf_completed_report".into(),
                title: "Completed report".into(),
                cwd: "/work".into(),
                state: "running".into(),
            },
            vec![
                node("wf_completed_report", "node_root", "root", &[], 0),
                node("wf_completed_report", "node_a", "leaf_a", &["root"], 1),
                node("wf_completed_report", "node_b", "leaf_b", &["root"], 2),
            ],
        )
        .await
        .unwrap();
    for (node_id, reply) in [
        ("node_root", "root output"),
        ("node_a", "first leaf output"),
        ("node_b", "second leaf output"),
    ] {
        sqlx::query("UPDATE workflow_nodes SET final_reply=?, completed_at='2026-01-01T00:00:00Z' WHERE node_id=?")
            .bind(reply)
            .bind(node_id)
            .execute(&pool)
            .await
            .unwrap();
    }
    state
        .complete_workflow("wf_completed_report")
        .await
        .unwrap();

    let input = delivered_input(state, Dispatcher::default(), "completed_target").await;

    let first = input.find("first leaf output").unwrap();
    let second = input.find("second leaf output").unwrap();
    assert!(first < second);
    for value in ["leaf_a", "leaf_a title", "leaf_b", "leaf_b title"] {
        assert!(input.contains(value));
    }
    assert!(!input.contains("root output"));
}

#[tokio::test]
async fn terminal_reports_include_all_nodes_with_owned_reasons() {
    let home = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    let control = AgentControl::builder(pool.clone(), home.path().into()).build();
    let state = WorkflowState::new(pool.clone(), &control).await.unwrap();
    for (workflow_id, target, application, terminal_state, reason_column) in [
        (
            "wf_failed_report",
            "failed_target",
            "bot",
            "failed",
            "failure_message",
        ),
        (
            "wf_blocked_report",
            "bot:blocked_topic",
            "bot_topic",
            "blocked",
            "blocked_reason",
        ),
    ] {
        state
            .create_definition(
                CreateWorkflowRecord {
                    initiator_session_id: Some(target.into()),
                    workflow_id: workflow_id.into(),
                    title: format!("{terminal_state} report"),
                    cwd: "/work".into(),
                    state: "running".into(),
                },
                vec![
                    node(workflow_id, &format!("{workflow_id}_a"), "branch_a", &[], 0),
                    node(workflow_id, &format!("{workflow_id}_b"), "branch_b", &[], 1),
                ],
            )
            .await
            .unwrap();
        let update_nodes = format!(
            "UPDATE workflow_nodes SET {reason_column}=node_key || ' reason', session_id='session_' || node_key WHERE workflow_id=?"
        );
        sqlx::query(&update_nodes)
            .bind(workflow_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE workflows SET state=?, failure_message='workflow fallback', report_revision=1, target_kind='application', target_application_id=? WHERE workflow_id=?",
        )
        .bind(terminal_state)
        .bind(application)
        .bind(workflow_id)
        .execute(&pool)
        .await
        .unwrap();

        let input = delivered_input(state.clone(), Dispatcher::default(), target).await;
        assert!(input.starts_with(&format!("<source type=\"workflow\" />\n\nWorkflow {terminal_state} report ({workflow_id}): workflow.{terminal_state}\n")));
        for branch in ["branch_a", "branch_b"] {
            assert!(input.contains(branch));
            assert!(input.contains(&format!("{branch} title")));
            assert!(input.contains(&format!("session_{branch}")));
            assert!(input.contains(&format!("{branch} reason")));
        }
    }
}

#[tokio::test]
async fn cancelled_report_identifies_the_terminal_state_and_progress() {
    let home = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    let control = AgentControl::builder(pool.clone(), home.path().into()).build();
    let state = WorkflowState::new(pool.clone(), &control).await.unwrap();
    state
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("cancelled_target".into()),
                workflow_id: "wf_cancelled_report".into(),
                title: "Cancelled report".into(),
                cwd: "/work".into(),
                state: "paused".into(),
            },
            vec![
                node("wf_cancelled_report", "node_done", "done", &[], 0),
                node(
                    "wf_cancelled_report",
                    "node_pending",
                    "pending",
                    &["done"],
                    1,
                ),
            ],
        )
        .await
        .unwrap();
    sqlx::query("UPDATE workflow_nodes SET completed_at='2026-01-01T00:00:00Z', final_reply='completed output' WHERE node_id='node_done'")
        .execute(&pool)
        .await
        .unwrap();
    state.cancel_workflow("wf_cancelled_report").await.unwrap();

    let input = delivered_input(state, Dispatcher::default(), "cancelled_target").await;
    assert!(input.contains("workflow.cancelled"));
    assert!(input.contains("Cancelled at:"));
    assert!(input.contains("Completed nodes: 1/2"));
    assert!(!input.contains("completed output"));
}
