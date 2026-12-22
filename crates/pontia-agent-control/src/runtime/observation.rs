use std::{os::unix::process::ExitStatusExt, time::Duration};

use serde_json::json;
use sqlx::SqlitePool;
use tokio::sync::watch;

use crate::client_contract::RuntimeBehavior;
use pontia_core::error::{Error, Result};
use pontia_runtime::{GenericRuntimeManager, ProcessFingerprint, ProcessObservation};
use pontia_storage_sqlite::repositories::{
    session_runtimes::{ActiveProcessBindingRow, SqliteSessionRuntimeRepository},
    sessions::SqliteSessionRepository,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    ControlQueryService, EventIngestService, PontiaEvent, PontiaEventSource, PontiaEventType,
};

const PROCESS_OBSERVATION_INTERVAL: Duration = Duration::from_secs(10);
const PROCESS_OBSERVATION_RETRY_DELAY: Duration = Duration::from_secs(1);
const STARTUP_GRACE_SECONDS: i64 = 3;
const STARTUP_TIMEOUT: Duration = Duration::from_secs(45);
const STARTUP_TIMEOUT_SWEEP_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone)]
pub struct RuntimeObservationService {
    pool: SqlitePool,
    runtime: GenericRuntimeManager,
    clients: crate::clients::ClientRegistry,
    event_ingest: EventIngestService,
}

impl RuntimeObservationService {
    pub(crate) fn new(
        pool: SqlitePool,
        clients: crate::clients::ClientRegistry,
        event_ingest: EventIngestService,
    ) -> Self {
        Self {
            pool,
            clients,
            runtime: GenericRuntimeManager,
            event_ingest,
        }
    }

    pub async fn run(self, mut shutdown: watch::Receiver<bool>) {
        let mut process_interval = tokio::time::interval(PROCESS_OBSERVATION_INTERVAL);
        process_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        // Tokio intervals tick immediately. Fingerprints are captured by the
        // binding path, so the first validation is intentionally delayed 10s.
        process_interval.tick().await;
        let mut startup_interval = tokio::time::interval(STARTUP_TIMEOUT_SWEEP_INTERVAL);
        startup_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            tokio::select! {
                _ = process_interval.tick() => {
                    if let Err(error) = self.sweep_active_processes().await {
                        tracing::warn!(%error, "runtime process fingerprint sweep failed");
                    }
                }
                _ = startup_interval.tick() => {
                    if let Err(error) = self.sweep_startup_timeouts().await {
                        tracing::warn!(%error, "runtime startup timeout sweep failed");
                    }
                }
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    }

    pub async fn sweep_startup_timeouts(&self) -> Result<()> {
        let cutoff = (OffsetDateTime::now_utc() - STARTUP_TIMEOUT)
            .format(&Rfc3339)
            .map_err(|error| Error::Domain(format!("invalid startup timeout cutoff: {error}")))?;
        let repository = SqliteSessionRepository::new(self.pool.clone());
        let mut sessions = Vec::new();
        for client in self.clients.registrations() {
            sessions.extend(
                repository
                    .starting_sessions_before(
                        &cutoff,
                        client.spec.client_type,
                        client.spec.adapter.control_runtime_role,
                    )
                    .await?,
            );
        }

        for session in sessions {
            let timeout_seconds = STARTUP_TIMEOUT.as_secs();
            let mut payload = json!({
                "reason": "startup_timeout",
                "startup_event_id": session.startup_event_id,
                "timeout_seconds": timeout_seconds,
                "failure": {
                    "message": format!(
                        "agent client did not report session.ready within {timeout_seconds} seconds"
                    )
                }
            });
            if let Some(runtime_id) = session.runtime_id {
                payload["runtime_id"] = json!(runtime_id);
            }
            let transitioned = self
                .ingest_service()
                .ingest_startup_timeout_event(PontiaEvent::new(
                    session.session_id.clone(),
                    None,
                    PontiaEventSource::RuntimeManager,
                    session.client_type,
                    PontiaEventType::SessionError,
                    payload,
                ))
                .await?;
            if transitioned
                && let Err(error) = super::terminate_runtime(
                    session.tmux_socket_path.as_deref(),
                    session.tmux_pane_id.as_deref(),
                    session.process_fingerprint.as_deref(),
                )
            {
                tracing::warn!(
                    session_id = %session.session_id,
                    %error,
                    "failed to terminate runtime after startup timeout"
                );
            }
        }
        Ok(())
    }

    pub async fn sweep_active_processes(&self) -> Result<()> {
        let repository = SqliteSessionRuntimeRepository::new(self.pool.clone());
        for client in self.clients.registrations() {
            let Some(observation) = client.spec.adapter.lifecycle.process_observation else {
                continue;
            };
            let bindings = repository
                .active_process_bindings(
                    client.spec.client_type,
                    observation.role,
                    observation
                        .observe_starting
                        .then_some(STARTUP_GRACE_SECONDS),
                    None,
                )
                .await?;
            for binding in bindings {
                if let Err(error) = self.observe_process(binding).await {
                    tracing::warn!(%error, "agent process observation failed");
                }
            }
        }
        Ok(())
    }

    pub async fn observe_session(&self, session_id: &str) -> Result<()> {
        let query = ControlQueryService::new(self.pool.clone());
        let session = query
            .get_session(session_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("session {session_id} not found")))?;
        if matches!(session.state.as_str(), "exited" | "error") {
            return Ok(());
        }

        let Some(client_spec) = self.clients.spec(&session.client_type) else {
            return Ok(());
        };
        if let Some(observation) = client_spec.adapter.lifecycle.process_observation {
            let bindings = SqliteSessionRuntimeRepository::new(self.pool.clone())
                .active_process_bindings(
                    &session.client_type,
                    observation.role,
                    observation
                        .observe_starting
                        .then_some(STARTUP_GRACE_SECONDS),
                    Some(session_id),
                )
                .await?;
            for binding in bindings {
                self.observe_process(binding).await?;
            }
            return Ok(());
        }
        match client_spec.adapter.runtime {
            RuntimeBehavior::Tmux(_) | RuntimeBehavior::Detached | RuntimeBehavior::External => {
                return Ok(());
            }
            RuntimeBehavior::InProcess => {
                let Some(runtime_target) = SqliteSessionRuntimeRepository::new(self.pool.clone())
                    .runtime_id(session_id, client_spec.adapter.control_runtime_role)
                    .await?
                else {
                    return Ok(());
                };
                if self.runtime.is_alive(&runtime_target) {
                    return Ok(());
                }
            }
        }

        self.record_runtime_error(session_id, &session.client_type)
            .await
    }

    async fn observe_process(&self, binding: ActiveProcessBindingRow) -> Result<()> {
        let Some(fingerprint) = binding
            .process_fingerprint
            .as_deref()
            .and_then(|value| serde_json::from_str::<ProcessFingerprint>(value).ok())
        else {
            return Ok(());
        };
        if fingerprint.observe() != ProcessObservation::Exited {
            return Ok(());
        }
        tokio::time::sleep(PROCESS_OBSERVATION_RETRY_DELAY).await;
        if fingerprint.observe() != ProcessObservation::Exited {
            return Ok(());
        }

        let Some(observation) = self
            .clients
            .spec(&binding.client_type)
            .and_then(|spec| spec.adapter.lifecycle.process_observation)
        else {
            return Ok(());
        };
        self.record_process_exit(binding, observation, &fingerprint)
            .await
    }

    async fn record_process_exit(
        &self,
        binding: ActiveProcessBindingRow,
        observation: crate::client_contract::ProcessObservationBehavior,
        fingerprint: &ProcessFingerprint,
    ) -> Result<()> {
        let event_type = observation.exit_event;
        let mut payload = json!({
            "runtime_id": binding.runtime_id,
            "role": binding.role,
            "reason": observation.exit_reason,
            "process_fingerprint": binding.process_fingerprint,
        });
        if event_type == PontiaEventType::SessionError {
            use pontia_core::domain::{FailureCategory, FailureInfo};
            let exit = pontia_runtime::process_exit(fingerprint);
            let code = exit.as_ref().and_then(|exit| {
                exit.status
                    .code()
                    .map(|code| format!("exit_code:{code}"))
                    .or_else(|| {
                        exit.status
                            .signal()
                            .map(|signal| format!("signal:{signal}"))
                    })
            });
            let detail = exit
                .as_ref()
                .filter(|exit| !exit.stderr_tail.is_empty())
                .map(|exit| String::from_utf8_lossy(&exit.stderr_tail).into_owned());
            payload["failure"] = json!(FailureInfo {
                category: FailureCategory::ClientProcess,
                summary: format!("{} process exited unexpectedly", binding.client_type),
                detail,
                code,
                retryable: true,
            });
        }
        self.ingest_service()
            .ingest_runtime_observation_event(PontiaEvent::new(
                binding.session_id,
                None,
                PontiaEventSource::RuntimeManager,
                binding.client_type,
                event_type,
                payload,
            ))
            .await?;
        Ok(())
    }

    async fn record_runtime_error(&self, session_id: &str, client_type: &str) -> Result<()> {
        self.ingest_service()
            .ingest_pontia_event(PontiaEvent::new(
                session_id.to_string(),
                None,
                PontiaEventSource::RuntimeManager,
                client_type.to_string(),
                PontiaEventType::SessionError,
                json!({ "failure": { "message": "runtime is not alive" } }),
            ))
            .await?;
        Ok(())
    }

    fn ingest_service(&self) -> EventIngestService {
        self.event_ingest.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pontia_core::{
        domain::{EventSource, EventType, ReportedEvent},
        ids::new_event_id,
    };
    use pontia_storage_sqlite::{connect_sqlite, run_migrations};

    async fn pool() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("startup-timeout.db");
        let pool = connect_sqlite(&format!("sqlite://{}", db_path.display()))
            .await
            .expect("connect");
        run_migrations(&pool).await.expect("migrate");
        (pool, dir)
    }

    async fn create_starting_session(pool: &SqlitePool, session_id: &str) {
        let ingest = EventIngestService::for_projection_tests(pool.clone());
        ingest
            .ingest_pontia_event(PontiaEvent::new(
                session_id.to_string(),
                None,
                PontiaEventSource::ExternalApi,
                "generic".to_string(),
                PontiaEventType::SessionCreated,
                json!({}),
            ))
            .await
            .expect("create session");
        ingest
            .ingest_pontia_event(PontiaEvent::new(
                session_id.to_string(),
                None,
                PontiaEventSource::ExternalApi,
                "generic".to_string(),
                PontiaEventType::SessionStarting,
                json!({}),
            ))
            .await
            .expect("start session");
    }

    #[tokio::test]
    async fn startup_timeout_transitions_starting_session_to_error() {
        let (pool, _dir) = pool().await;
        create_starting_session(&pool, "sess_timeout").await;
        sqlx::query(
            "UPDATE events SET created_at = '2000-01-01T00:00:00.000Z' WHERE session_id = 'sess_timeout' AND event_type = 'session.starting'",
        )
        .execute(&pool)
        .await
        .expect("age startup event");

        crate::AgentControl::builder(pool.clone(), _dir.path().into())
            .clients(crate::clients::testing::clients())
            .build()
            .runtime_observer()
            .sweep_startup_timeouts()
            .await
            .expect("sweep startup timeouts");

        let state: String =
            sqlx::query_scalar("SELECT state FROM sessions WHERE session_id = 'sess_timeout'")
                .fetch_one(&pool)
                .await
                .expect("session state");
        let (reason, timeout_seconds): (String, i64) = sqlx::query_as(
            "SELECT json_extract(payload, '$.reason'), json_extract(payload, '$.timeout_seconds') FROM events WHERE session_id = 'sess_timeout' AND event_type = 'session.error'",
        )
        .fetch_one(&pool)
        .await
        .expect("timeout event");

        assert_eq!(state, "error");
        assert_eq!(reason, "startup_timeout");
        assert_eq!(timeout_seconds, 45);
    }

    #[tokio::test]
    async fn startup_timeout_does_not_change_session_that_became_ready() {
        let (pool, _dir) = pool().await;
        create_starting_session(&pool, "sess_ready").await;
        EventIngestService::for_projection_tests(pool.clone())
            .ingest_reported_event(ReportedEvent::new(
                new_event_id().to_string(),
                "sess_ready".to_string(),
                None,
                EventSource::AgentClient,
                "generic".to_string(),
                EventType::SessionReady,
                json!({}),
            ))
            .await
            .expect("ready session");

        crate::AgentControl::builder(pool.clone(), _dir.path().into())
            .clients(crate::clients::testing::clients())
            .build()
            .runtime_observer()
            .sweep_startup_timeouts()
            .await
            .expect("sweep startup timeouts");

        let state: String =
            sqlx::query_scalar("SELECT state FROM sessions WHERE session_id = 'sess_ready'")
                .fetch_one(&pool)
                .await
                .expect("session state");
        let timeout_events: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM events WHERE session_id = 'sess_ready' AND event_type = 'session.error'",
        )
        .fetch_one(&pool)
        .await
        .expect("timeout event count");

        assert_eq!(state, "idle");
        assert_eq!(timeout_events, 0);
    }
}
