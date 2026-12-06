mod cursor;
mod dispatch;
mod execution;
mod reconcile;
mod sse;

pub use reconcile::catch_up;

use crate::{
    service::{RecoveryState, ServiceManager},
    shared::Shared,
};
use pontia_agent_control::{ClientServiceContext, ControlChange};
use pontia_core::{Error, Result};
use sse::pump_event_sse;
use std::{sync::Arc, time::Duration};
use tokio::sync::{mpsc, watch};

const EVENT_BUFFER: usize = 128;

pub struct Bus {
    state: ClientServiceContext,
    shared: Arc<Shared>,
}

impl Bus {
    pub fn new(state: ClientServiceContext, shared: Arc<Shared>) -> Self {
        Self { state, shared }
    }

    pub async fn run(self, mut shutdown: watch::Receiver<bool>) -> Result<()> {
        let mut event_delay = Duration::from_millis(250);
        let mut recovery = RecoveryState::default();
        loop {
            if *shutdown.borrow() {
                return Ok(());
            }
            if !crate::service::is_needed(&self.state).await? {
                return Ok(());
            }
            let manager = self.shared.manager_at(Some(self.state.pontia_home()))?;
            let was_degraded = recovery.degraded;
            let service = if recovery.degraded {
                match manager.discover().await {
                    Ok(Some(service)) => Ok(service),
                    Ok(None) => Err(Error::Unavailable(
                        "OpenCode service remains unavailable".into(),
                    )),
                    Err(error) => Err(error),
                }
            } else {
                manager.ensure().await
            };
            let service = match service {
                Ok(service) => {
                    recovery.recovered();
                    if was_degraded {
                        event_delay = Duration::from_millis(250);
                    }
                    service
                }
                Err(error) => {
                    let delay = recovery.failed();
                    if recovery.degraded {
                        self.shared.health.set_unavailable();
                    } else {
                        self.shared.health.set_reconnecting();
                    }
                    tracing::warn!(%error, "OpenCode event service unavailable");
                    tokio::select! {
                        _ = shutdown.changed() => continue,
                        _ = tokio::time::sleep(delay) => {}
                    }
                    continue;
                }
            };
            let connected_at = tokio::time::Instant::now();
            match self.connection(&manager, &service, &mut shutdown).await {
                Ok(()) if *shutdown.borrow() => return Ok(()),
                Ok(()) => {}
                Err(error) => tracing::warn!(%error, "OpenCode event connection lost"),
            }
            crate::interactions::await_reconnect(&self.shared).await;
            self.shared.health.set_reconnecting();
            tokio::select! {
                _ = shutdown.changed() => {}
                _ = tokio::time::sleep(event_delay) => {}
            }
            event_delay = if connected_at.elapsed() >= Duration::from_secs(30) {
                Duration::from_millis(250)
            } else {
                (event_delay * 2).min(Duration::from_secs(10))
            };
        }
    }

    async fn connection(
        &self,
        manager: &ServiceManager,
        service: &crate::service::DiscoveredService,
        shutdown: &mut watch::Receiver<bool>,
    ) -> Result<()> {
        let response = service
            .client
            .event_stream()
            .await
            .map_err(|error| Error::Unavailable(error.to_string()))?;
        let (processor_errors, mut processor_error) = mpsc::unbounded_channel();
        let (start_processing, processing_started) = watch::channel(false);
        let mut reader = tokio::spawn(pump_event_sse(
            response,
            self.state.event_ingest_service(),
            self.shared.clone(),
            service.client.clone(),
            service.instance_id.clone(),
            processor_errors,
            processing_started,
        ));
        if let Err(error) = self.reconcile(service).await {
            reader.abort();
            return Err(error);
        }
        start_processing
            .send(true)
            .map_err(|_| Error::Unavailable("OpenCode event reader stopped".into()))?;
        self.shared.health.set_healthy();
        let mut control_changes = self.state.control_changes().subscribe();
        let mut health_check = tokio::time::interval(Duration::from_secs(30));
        health_check.tick().await;
        loop {
            tokio::select! {
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        reader.abort();
                        return Ok(());
                    }
                }
                _ = health_check.tick() => {
                    if !crate::service::is_needed(&self.state).await? {
                        reader.abort();
                        return Ok(());
                    }
                    let current = match manager.discover().await {
                        Ok(Some(current)) => current,
                        Ok(None) => {
                            reader.abort();
                            return Err(Error::Unavailable("OpenCode service is unavailable".into()));
                        }
                        Err(error) => {
                            reader.abort();
                            return Err(error);
                        }
                    };
                    if current.instance_id != service.instance_id {
                        reader.abort();
                        return Err(Error::Unavailable("OpenCode service was replaced".into()));
                    }
                }
                error = processor_error.recv() => {
                    reader.abort();
                    return Err(error.unwrap_or_else(|| Error::Unavailable("OpenCode event processor stopped".into())));
                }
                result = &mut reader => {
                    return result.map_err(|error| Error::Unavailable(error.to_string()))?;
                }
                change = control_changes.recv() => {
                    match change {
                        Ok(ControlChange::WorkspaceRegistered { canonical_path, .. }) => {
                            self.discover_newly_matched(service, Some(&canonical_path)).await?;
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            self.discover_newly_matched(service, None).await?;
                        }
                        Ok(ControlChange::AgentClientConfigurationChanged { client_type }) if client_type == "opencode" => {
                            reader.abort();
                            return Ok(());
                        }
                        Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Closed) => {}
                    }
                }
            }
        }
    }
}

fn report_error(error: pontia_agent_control::EventReportError) -> Error {
    match error {
        pontia_agent_control::EventReportError::InvalidFact(message) => Error::Domain(message),
        pontia_agent_control::EventReportError::Ingestion(error) => error,
    }
}
