mod node_execution;

use std::time::Duration;

use crate::repository::WorkflowState;
use pontia_agent_control::SessionCommandService;
use pontia_core::domain::EventType;
use tokio::sync::watch;

use crate::{Result, SessionCreator};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AgentTerminal {
    TurnCompleted,
    TurnFailed,
    TurnInterrupted,
    SessionExited,
    SessionError,
    TurnDispatchFailed,
}

impl AgentTerminal {
    fn from_event_type(event_type: &str) -> Option<Self> {
        match event_type.parse::<EventType>().ok()? {
            EventType::TurnCompleted => Some(Self::TurnCompleted),
            EventType::TurnFailed => Some(Self::TurnFailed),
            EventType::TurnInterrupted => Some(Self::TurnInterrupted),
            EventType::SessionError => Some(Self::SessionError),
            EventType::TurnDispatchFailed => Some(Self::TurnDispatchFailed),
            EventType::SessionExited => Some(Self::SessionExited),
            _ => None,
        }
    }

    fn is_session_terminal(self) -> bool {
        matches!(self, Self::SessionExited | Self::SessionError)
    }
}

pub struct WorkflowRuntime<S> {
    repository: WorkflowState,
    sessions: S,
    commands: SessionCommandService,
    turns: pontia_agent_control::TurnCommandService,
    inbox: std::sync::Arc<pontia_agent_control::InboxCommandService>,
    timeline: pontia_agent_control::TurnTimelineService,
}

impl WorkflowRuntime<pontia_agent_control::AgentControl> {
    pub fn new(repository: WorkflowState, app: &pontia_agent_control::AgentControl) -> Self {
        Self::with_services(repository, app, app.clone())
    }
}

impl<S> WorkflowRuntime<S>
where
    S: SessionCreator + Send + Sync + 'static,
{
    pub fn with_services(
        repository: WorkflowState,
        app: &pontia_agent_control::AgentControl,
        sessions: S,
    ) -> Self {
        Self {
            repository,
            sessions,
            commands: app
                .session_commands()
                .with_origin(pontia_agent_control::CommandOrigin::application("workflow")),
            turns: app
                .turn_commands()
                .with_origin(pontia_agent_control::CommandOrigin::application("workflow")),
            inbox: app.inbox_commands(),
            timeline: pontia_agent_control::TurnTimelineService::new(app.event_ingest_service()),
        }
    }

    pub async fn run(self, shutdown: watch::Receiver<bool>) -> pontia_core::Result<()> {
        let subscription = self.repository.subscription.clone();
        let (delivery, ()) = tokio::join!(
            subscription.run(shutdown.clone()),
            self.run_reconciliation(shutdown)
        );
        delivery
    }

    async fn run_reconciliation(&self, mut shutdown: watch::Receiver<bool>) {
        if *shutdown.borrow() {
            return;
        }
        loop {
            let result = self.reconcile_all().await;
            let failed = result.is_err();
            if let Err(error) = result {
                tracing::error!(%error, "Workflow reconciliation failed");
            }
            tokio::select! {
                biased;
                _ = shutdown.wait_for(|stop| *stop) => break,
                _ = self.repository.changed.notified() => {},
                _ = tokio::time::sleep(Duration::from_secs(1)), if failed => {},
            }
        }
    }

    async fn reconcile_all(&self) -> Result<()> {
        let mut failure = None;
        for workflow in self
            .repository
            .list_workflows_requiring_convergence()
            .await?
        {
            if let Err(error) = self.reconcile(&workflow.workflow_id).await {
                tracing::error!(workflow_id = %workflow.workflow_id, %error, "Workflow convergence failed");
                failure = Some(error);
            }
        }
        failure.map_or(Ok(()), Err)
    }

    pub async fn reconcile(&self, workflow_id: &str) -> Result<()> {
        let Some(workflow) = self.repository.get_workflow(workflow_id).await? else {
            return Ok(());
        };
        if workflow.state != "running" {
            return Ok(());
        }
        self.reconcile_node_execution(workflow_id, &workflow).await
    }
}
