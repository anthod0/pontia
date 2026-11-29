use crate::{WorkflowState, models::WorkflowEventRow};
use pontia_core::{
    Error, Result,
    delivery::{DeliveryOutcome, DeliveryTarget, TargetDispatcher},
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{sync::watch, task::JoinSet};

#[derive(sqlx::FromRow)]
pub(crate) struct PendingReport {
    #[sqlx(flatten)]
    event: WorkflowEventRow,
    title: String,
    follows_termination: bool,
    target_kind: String,
    target_application_id: Option<String>,
    target_id: String,
}

impl PendingReport {
    fn target(&self) -> Result<DeliveryTarget> {
        match (self.target_kind.as_str(), &self.target_application_id) {
            ("session", None) => Ok(DeliveryTarget::Session {
                session_id: self.target_id.clone(),
            }),
            ("application", Some(app)) => Ok(DeliveryTarget::Application {
                application_id: app.clone(),
                target_id: self.target_id.clone(),
            }),
            _ => Err(Error::Domain(format!(
                "invalid Workflow delivery target {}",
                self.target_kind
            ))),
        }
    }

    async fn input(&self, state: &WorkflowState, home: &Path) -> Result<String> {
        let event = &self.event;
        let id = &event.workflow_id;
        let handoff = home.join("workflows").join(id).join("handoff");
        let payload: serde_json::Value = serde_json::from_str(&event.payload)?;
        let nodes = state.list_nodes(id).await?;
        let mut input = format!("Workflow {} ({id}): {}", self.title, event.event_type);
        if let Some(node) = nodes
            .iter()
            .find(|node| Some(node.node_id.as_str()) == payload["node_id"].as_str())
        {
            input.push_str(&format!("\nNode: {} ({})", node.title, node.node_id));
            if let Some(session) = &node.session_id {
                input.push_str(&format!("\nNode Session: {session}"));
            }
        }
        if let Some(reason) = payload["reason"]
            .as_str()
            .or_else(|| payload["failure_message"].as_str())
        {
            input.push_str(&format!("\n{reason}"));
        }
        input.push_str(&format!("\nHandoff directory: {}", handoff.display()));
        for node in nodes.iter().filter(|node| node.submitted_at.is_some()) {
            input.push_str(&format!(
                "\nSubmitted output: {}",
                handoff.join(&node.output).display()
            ));
        }
        input.push_str(&format!("\nInspect: pontia workflow show {id}"));
        Ok(input)
    }

    async fn deliver(
        &self,
        state: &WorkflowState,
        home: &Path,
        dispatcher: &impl TargetDispatcher,
        mut shutdown: watch::Receiver<bool>,
    ) -> Result<()> {
        if self.follows_termination {
            return state
                .advance_report_cursor(&self.event.workflow_id, self.event.sequence)
                .await;
        }
        let target = self.target()?;
        let input = self.input(state, home).await?;
        let mut delay = Duration::from_secs(1);
        loop {
            let outcome = dispatcher.dispatch(&target, &input).await;
            if outcome != DeliveryOutcome::Delivered {
                tracing::warn!(workflow_id = %self.event.workflow_id, sequence = self.event.sequence, ?outcome, "Workflow notification delivery");
            }
            if outcome != DeliveryOutcome::RetryableFailure {
                break;
            }
            tokio::select! {
                biased;
                _ = shutdown.wait_for(|stop| *stop) => return Ok(()),
                _ = tokio::time::sleep(delay) => {},
            }
            delay = (delay * 2).min(Duration::from_secs(60));
        }
        // Retry the cursor write independently once the target has settled the report.
        loop {
            match state
                .advance_report_cursor(&self.event.workflow_id, self.event.sequence)
                .await
            {
                Ok(()) => return Ok(()),
                Err(error) => tracing::error!(%error, "Workflow report cursor update failed"),
            }
            tokio::select! {
                _ = shutdown.wait_for(|stop| *stop) => return Ok(()),
                _ = tokio::time::sleep(Duration::from_secs(1)) => {},
            }
        }
    }
}

impl WorkflowState {
    pub async fn run_delivery(
        self,
        home: PathBuf,
        dispatcher: impl TargetDispatcher,
        mut shutdown: watch::Receiver<bool>,
    ) {
        let dispatcher = Arc::new(dispatcher);
        let mut active = HashSet::new();
        let mut workers = JoinSet::new();
        while !*shutdown.borrow() {
            let pending = self.pending_reports().await;
            let failed = pending.is_err();
            match pending {
                Ok(reports) => {
                    for report in reports {
                        let id = report.event.workflow_id.clone();
                        if active.insert(id.clone()) {
                            let state = self.clone();
                            let home = home.clone();
                            let dispatcher = dispatcher.clone();
                            let shutdown = shutdown.clone();
                            workers.spawn(async move {
                                if let Err(error) = report.deliver(&state, &home, &*dispatcher, shutdown).await {
                                    tracing::error!(%error, workflow_id = %id, "Workflow report preparation failed");
                                    tokio::time::sleep(Duration::from_secs(1)).await;
                                }
                                id
                            });
                        }
                    }
                }
                Err(error) => tracing::error!(%error, "Workflow report query failed"),
            }
            tokio::select! {
                biased;
                _ = shutdown.wait_for(|stop| *stop) => break,
                Some(worker) = workers.join_next(), if !workers.is_empty() => {
                    active.remove(&worker.expect("Workflow report worker panicked"));
                },
                _ = self.reports_changed.notified() => {},
                _ = tokio::time::sleep(Duration::from_secs(1)), if failed => {},
            }
        }
        workers.join_all().await;
    }
}
