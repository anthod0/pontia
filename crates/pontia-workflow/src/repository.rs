use pontia_agent_control::ControlQueryService;
use pontia_agent_control::{AgentControl, DurableSubscription, EventScope, SubscriptionConfig};
use pontia_core::delivery::DeliveryTarget;
use sqlx::SqlitePool;
use std::sync::Arc;
use tokio::sync::Notify;

mod definition;
mod events;
mod lifecycle;
mod nodes;
mod queries;
mod reports;

fn target_columns(target: &DeliveryTarget) -> (&str, Option<&str>, &str) {
    match target {
        DeliveryTarget::Session { session_id } => ("session", None, session_id),
        DeliveryTarget::Application {
            application_id,
            target_id,
        } => ("application", Some(application_id), target_id),
    }
}

#[derive(Debug, Clone)]
pub struct CreateWorkflowRecord {
    pub initiator_session_id: String,
    pub workflow_id: String,
    pub title: String,
    pub cwd: String,
    pub state: String,
}

#[derive(Debug, Clone)]
pub struct CreateWorkflowNodeRecord {
    pub node_id: String,
    pub workflow_id: String,
    pub step_index: i64,
    pub phase: String,
    pub title: String,
    pub instructions: String,
    pub inputs: String,
    pub output: String,
    pub execution_profile_id: Option<String>,
}

#[derive(Clone)]
pub struct WorkflowState {
    pool: SqlitePool,
    application_target: fn(&pontia_agent_control::SessionOwnership) -> Option<&str>,
    pub(crate) reports_changed: Arc<Notify>,
    pub(crate) queries: ControlQueryService,
    pub(crate) subscription: Arc<DurableSubscription>,
    pub(crate) changed: Arc<Notify>,
}

impl WorkflowState {
    pub async fn new(pool: SqlitePool, control: &AgentControl) -> pontia_core::Result<Self> {
        let queries = control.queries();
        let changed = Arc::new(Notify::new());
        let notify = changed.clone();
        let config = SubscriptionConfig {
            scope: EventScope::Application("workflow".into()),
            event_types: [
                "turn.completed",
                "turn.interrupted",
                "turn.failed",
                "session.exited",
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
            queries,
            changed,
            application_target: |_| None,
            reports_changed: Arc::new(Notify::new()),
            subscription: Arc::new(subscription),
        })
    }

    pub fn with_application_target(
        mut self,
        resolve: fn(&pontia_agent_control::SessionOwnership) -> Option<&str>,
    ) -> Self {
        self.application_target = resolve;
        self
    }

    pub async fn catch_up(&self) -> pontia_core::Result<()> {
        self.subscription.catch_up().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pontia_storage_sqlite::{connect_sqlite, run_migrations};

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
}
