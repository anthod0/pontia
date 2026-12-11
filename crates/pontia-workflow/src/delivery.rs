use crate::WorkflowState;
use pontia_core::{
    Error, Result,
    delivery::{DeliveryOutcome, DeliveryTarget, TargetDispatcher, source_message},
};
use std::{collections::HashSet, sync::Arc, time::Duration};
use tokio::{sync::watch, task::JoinSet};

#[derive(sqlx::FromRow)]
pub(crate) struct PendingReport {
    workflow_id: String,
    state: String,
    failure_message: Option<String>,
    cancelled_at: Option<String>,
    report_revision: i64,
    title: String,
    origin_application_id: Option<String>,
    origin_ref: Option<String>,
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

    async fn input(&self, state: &WorkflowState) -> Result<String> {
        let id = &self.workflow_id;
        let nodes = state.list_nodes(id).await?;
        let mut input = format!("Workflow {} ({id}): workflow.{}", self.title, self.state);
        if let (Some(application), Some(reference)) =
            (&self.origin_application_id, &self.origin_ref)
        {
            let reference = if application == "schedule" {
                reference.split(':').next().unwrap_or(reference)
            } else {
                reference
            };
            input.push_str(&format!("\nOrigin: {application} {reference}"));
        }
        match self.state.as_str() {
            "blocked" => {
                for node in nodes.iter().filter(|node| node.blocked_reason.is_some()) {
                    append_node_report(&mut input, node, node.blocked_reason.as_deref());
                }
            }
            "failed" => {
                let failed: Vec<_> = nodes
                    .iter()
                    .filter(|node| node.failure_message.is_some())
                    .collect();
                if failed.is_empty() {
                    if let Some(message) = self.failure_message.as_deref() {
                        input.push_str(&format!("\nFailure: {message}"));
                    }
                } else {
                    for node in failed {
                        append_node_report(&mut input, node, node.failure_message.as_deref());
                    }
                }
            }
            "completed" => {
                let dependency_keys: HashSet<_> = nodes
                    .iter()
                    .flat_map(|node| node.depends_on.iter())
                    .collect();
                for node in nodes
                    .iter()
                    .filter(|node| !dependency_keys.contains(&node.node_key))
                {
                    input.push_str(&format!("\nNode: [{}] {}", node.node_key, node.title));
                    if let Some(reply) = node.final_reply.as_deref() {
                        input.push_str(&format!("\n{reply}"));
                    }
                }
            }
            "cancelled" => {
                if let Some(cancelled_at) = self.cancelled_at.as_deref() {
                    input.push_str(&format!("\nCancelled at: {cancelled_at}"));
                }
                let completed = nodes
                    .iter()
                    .filter(|node| node.completed_at.is_some())
                    .count();
                input.push_str(&format!("\nCompleted nodes: {completed}/{}", nodes.len()));
            }
            _ => {}
        }
        input.push_str(&format!("\nInspect: pontia workflow show {id}"));
        Ok(input)
    }

    async fn deliver(
        &self,
        state: &WorkflowState,
        dispatcher: &impl TargetDispatcher,
        mut shutdown: watch::Receiver<bool>,
    ) -> Result<()> {
        let target = self.target()?;
        let body = self.input(state).await?;
        let input = match &target {
            DeliveryTarget::Application { application_id, .. }
                if application_id == "bot" || application_id == "bot_topic" =>
            {
                source_message("workflow", &[], &body)
            }
            _ => body,
        };
        let mut delay = Duration::from_secs(1);
        loop {
            let outcome = dispatcher.dispatch(&target, &input).await;
            if outcome != DeliveryOutcome::Delivered {
                tracing::warn!(workflow_id = %self.workflow_id, ?outcome, "Workflow notification delivery");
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
                .settle_report(&self.workflow_id, self.report_revision)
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

fn append_node_report(
    input: &mut String,
    node: &crate::models::WorkflowNodeRow,
    reason: Option<&str>,
) {
    input.push_str(&format!(
        "\nNode: [{}] {} ({})",
        node.node_key, node.title, node.node_id
    ));
    if let Some(session) = &node.session_id {
        input.push_str(&format!("\nNode Session: {session}"));
    }
    if let Some(reason) = reason {
        input.push_str(&format!("\n{reason}"));
    }
}

impl WorkflowState {
    pub async fn run_delivery(
        self,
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
                        let id = report.workflow_id.clone();
                        if active.insert(id.clone()) {
                            let state = self.clone();
                            let dispatcher = dispatcher.clone();
                            let shutdown = shutdown.clone();
                            workers.spawn(async move {
                                if let Err(error) = report.deliver(&state, &*dispatcher, shutdown).await {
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
