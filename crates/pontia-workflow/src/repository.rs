use pontia_agent_control::{AgentControl, DurableSubscription, EventScope, SubscriptionConfig};
use pontia_agent_control::{AgentProfileService, ControlQueryService};
use pontia_core::{Error, delivery::DeliveryTarget};
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use tokio::sync::{Notify, broadcast};

mod definition;
mod lifecycle;
mod nodes;
mod queries;
mod reports;

pub use queries::target_workflow_timeline_rows;

fn target_columns(target: &DeliveryTarget) -> (&str, Option<&str>, &str) {
    match target {
        DeliveryTarget::Session { session_id } => ("session", None, session_id),
        DeliveryTarget::Application {
            application_id,
            target_id,
        } => ("application", Some(application_id), target_id),
    }
}

pub(crate) fn decode_target(
    kind: &str,
    application: Option<String>,
    id: String,
) -> pontia_core::Result<DeliveryTarget> {
    match (kind, application) {
        ("session", None) => Ok(DeliveryTarget::Session { session_id: id }),
        ("application", Some(application_id)) => Ok(DeliveryTarget::Application {
            application_id,
            target_id: id,
        }),
        _ => Err(Error::Domain(format!(
            "invalid Workflow delivery target {kind}"
        ))),
    }
}

#[derive(Debug, Clone)]
pub struct CreateWorkflowRecord {
    pub initiator_session_id: Option<String>,
    pub workflow_id: String,
    pub title: String,
    pub cwd: String,
    pub state: String,
}

#[derive(Debug, Clone)]
pub struct CreateWorkflowNodeRecord {
    pub node_id: String,
    pub workflow_id: String,
    pub node_key: String,
    pub depends_on: Vec<String>,
    pub step_index: i64,
    pub phase: String,
    pub title: String,
    pub instructions: String,
    pub execution_profile_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelWorkflowRecordOutcome {
    pub session_ids: Vec<String>,
    pub cancelled_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowChanged {
    pub workflow_id: String,
}

type ControlLocks = HashMap<String, Weak<tokio::sync::Mutex<()>>>;

#[derive(Clone)]
pub struct WorkflowState {
    pub(crate) pool: SqlitePool,
    control_locks: Arc<Mutex<ControlLocks>>,
    application_target: fn(&pontia_agent_control::SessionOwnership) -> Option<DeliveryTarget>,
    pub(crate) reports_changed: Arc<Notify>,
    pub(crate) profiles: AgentProfileService,
    pub(crate) queries: ControlQueryService,
    pub(crate) subscription: Arc<DurableSubscription>,
    pub(crate) changed: Arc<Notify>,
    dashboard_changes: broadcast::Sender<WorkflowChanged>,
}

impl WorkflowState {
    pub async fn new(pool: SqlitePool, control: &AgentControl) -> pontia_core::Result<Self> {
        let queries = control.queries();
        let changed = Arc::new(Notify::new());
        let dashboard_changes = broadcast::channel(1024).0;
        let notify = changed.clone();
        let config = SubscriptionConfig {
            scope: EventScope::Application("workflow".into()),
            event_types: [
                "turn.completed",
                "turn.interrupted",
                "turn.failed",
                "session.exited",
                "session.error",
                "turn.dispatch_failed",
            ]
            .map(String::from)
            .into(),
            ..SubscriptionConfig::new("workflow.lifecycle")
        };
        let subscription = control
            .events()
            .register_durable(config, move |_| {
                notify.notify_one();
                async { Ok(()) }
            })
            .await?;
        Ok(Self {
            pool,
            control_locks: Arc::default(),
            profiles: control.agent_profiles(),
            queries,
            changed,
            application_target: |_| None,
            reports_changed: Arc::new(Notify::new()),
            subscription: Arc::new(subscription),
            dashboard_changes,
        })
    }

    pub fn with_application_target(
        mut self,
        resolve: fn(&pontia_agent_control::SessionOwnership) -> Option<DeliveryTarget>,
    ) -> Self {
        self.application_target = resolve;
        self
    }

    pub async fn catch_up(&self) -> pontia_core::Result<()> {
        self.subscription.catch_up().await
    }

    pub fn subscribe_changes(&self) -> broadcast::Receiver<WorkflowChanged> {
        self.dashboard_changes.subscribe()
    }

    // A blocked reply delivers input before its SQLite transition. Keep edits and
    // other control commands from replacing its Session between those operations.
    pub(crate) async fn lock_control(&self, workflow_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self.control_locks.lock().unwrap();
            locks.retain(|_, lock| lock.strong_count() > 0);
            let entry = locks.entry(workflow_id.to_owned()).or_default();
            entry.upgrade().unwrap_or_else(|| {
                let lock = Arc::default();
                *entry = Arc::downgrade(&lock);
                lock
            })
        };
        lock.lock_owned().await
    }

    pub(crate) fn notify_changed(&self, workflow_id: &str) {
        self.changed.notify_one();
        let _ = self.dashboard_changes.send(WorkflowChanged {
            workflow_id: workflow_id.to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pontia_storage_sqlite::{connect_sqlite, run_migrations};

    async fn next_change(
        changes: &mut tokio::sync::broadcast::Receiver<WorkflowChanged>,
    ) -> WorkflowChanged {
        tokio::time::timeout(std::time::Duration::from_secs(3), changes.recv())
            .await
            .expect("workflow change timeout")
            .expect("workflow change channel closed")
    }

    #[tokio::test]
    async fn only_workflow_terminal_events_wake_reconciliation() {
        let root = tempfile::tempdir().unwrap();
        let pool = connect_sqlite("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        let app = AgentControl::builder(pool.clone(), root.path().into()).build();
        let workflow = WorkflowState::new(pool.clone(), &app).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO sessions(session_id, client_type, state, application_id) VALUES
                ('helper', 'generic', 'busy', 'bot'), ('node', 'generic', 'busy', 'workflow')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (session, kind, wakes) in [
            ("helper", "turn.completed", false),
            ("node", "session.title_updated", false),
            ("node", "turn.completed", true),
        ] {
            sqlx::query("INSERT INTO events(event_id, session_id, source, client_type, event_type, occurred_at)
                         VALUES (?1 || ?2, ?1, 'agent_client', 'generic', ?2, '2026-01-01')")
                .bind(session).bind(kind).execute(&pool).await.unwrap();
            workflow.catch_up().await.unwrap();
            let notified = tokio::select! {
                biased;
                _ = workflow.changed.notified() => true,
                _ = std::future::ready(()) => false,
            };
            assert_eq!(notified, wakes, "{session} {kind}");
        }
    }

    #[tokio::test]
    async fn stale_report_settlement_cannot_cover_a_newer_revision() {
        let root = tempfile::tempdir().unwrap();
        let pool = connect_sqlite("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        let app = AgentControl::builder(pool.clone(), root.path().into()).build();
        let workflows = WorkflowState::new(pool.clone(), &app).await.unwrap();
        sqlx::query(
            "INSERT INTO workflows(workflow_id,title,cwd,state,initiator_session_id,report_revision) VALUES ('wf_report','Report','/work','blocked','origin',1)",
        )
        .execute(&pool)
        .await
        .unwrap();
        workflows.settle_report("wf_report", 1).await.unwrap();
        sqlx::query("UPDATE workflows SET state='cancelled', cancelled_at='2026-01-01T00:00:00Z', report_revision=2 WHERE workflow_id='wf_report'")
            .execute(&pool)
            .await
            .unwrap();

        workflows.settle_report("wf_report", 1).await.unwrap();
        let delivered: i64 = sqlx::query_scalar(
            "SELECT delivered_report_revision FROM workflows WHERE workflow_id='wf_report'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(delivered, 1);

        workflows.settle_report("wf_report", 2).await.unwrap();
        let delivered: i64 = sqlx::query_scalar(
            "SELECT delivered_report_revision FROM workflows WHERE workflow_id='wf_report'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(delivered, 2);
    }

    #[tokio::test]
    async fn lifecycle_mutations_publish_dashboard_changes() {
        let root = tempfile::tempdir().unwrap();
        let pool = connect_sqlite("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        let app = AgentControl::builder(pool.clone(), root.path().into()).build();
        let workflows = WorkflowState::new(pool.clone(), &app).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO workflows(workflow_id,title,cwd,state,initiator_session_id) VALUES
                ('start','Start','/work','pending','origin'),
                ('pause','Pause','/work','running','origin'),
                ('complete','Complete','/work','running','origin'),
                ('failed','Failed','/work','running','origin'),
                ('blocked','Blocked','/work','running','origin'),
                ('cancel','Cancel','/work','pending','origin');
             INSERT INTO workflow_nodes(node_id,workflow_id,node_key,depends_on,step_index,phase,title,instructions) VALUES
                ('start_node','start','start','[]',0,'Work','Start','Start'),
                ('failed_node','failed','failed','[]',0,'Work','Fail','Fail'),
                ('blocked_node','blocked','blocked','[]',0,'Work','Block','Block');
             UPDATE workflow_nodes SET blocked_reason='needs input' WHERE node_id='blocked_node';",
        )
        .execute(&pool)
        .await
        .unwrap();
        let mut changes = workflows.subscribe_changes();

        workflows.start_workflow("start").await.unwrap();
        assert_eq!(next_change(&mut changes).await.workflow_id, "start");
        workflows.pause_workflow("pause").await.unwrap();
        assert_eq!(next_change(&mut changes).await.workflow_id, "pause");
        workflows.resume_workflow("pause").await.unwrap();
        assert_eq!(next_change(&mut changes).await.workflow_id, "pause");
        workflows.complete_workflow("complete").await.unwrap();
        assert_eq!(next_change(&mut changes).await.workflow_id, "complete");
        workflows
            .fail_unfinished_workflow_node(
                "failed",
                "failed_node",
                &pontia_core::domain::FailureInfo::from_message("failure"),
            )
            .await
            .unwrap();
        assert_eq!(next_change(&mut changes).await.workflow_id, "failed");
        workflows
            .finish_blocked_node("blocked", "blocked_node")
            .await
            .unwrap();
        assert_eq!(next_change(&mut changes).await.workflow_id, "blocked");
        workflows.cancel_workflow("cancel").await.unwrap();
        assert_eq!(next_change(&mut changes).await.workflow_id, "cancel");
    }
}

#[cfg(test)]
mod target_tests {
    use super::*;

    #[test]
    fn target_columns_round_trip() {
        for target in [
            DeliveryTarget::Session {
                session_id: "s".into(),
            },
            DeliveryTarget::bot("b"),
            DeliveryTarget::bot_topic("b", "t"),
            DeliveryTarget::Application {
                application_id: "other".into(),
                target_id: "id".into(),
            },
        ] {
            let (kind, app, id) = target_columns(&target);
            assert_eq!(
                decode_target(kind, app.map(str::to_owned), id.into()).unwrap(),
                target
            );
        }
    }

    #[test]
    fn rejects_inconsistent_target_columns() {
        for (kind, app) in [
            ("session", Some("other")),
            ("application", None),
            ("other", None),
        ] {
            let result = decode_target(kind, app.map(str::to_owned), "id".into());
            assert!(
                matches!(result, Err(Error::Domain(message)) if message == format!("invalid Workflow delivery target {kind}"))
            );
        }
    }
}
