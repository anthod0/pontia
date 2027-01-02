mod commit;
mod effects;
mod enrichment;
mod persistence;
mod reporting;
mod validation;

use sqlx::SqlitePool;

use pontia_core::{
    domain::{DomainEvent, ReportedEvent, SessionProjection, SessionState, TurnProjection},
    error::Result,
};
use pontia_storage_sqlite::repositories::{
    events::SqliteEventRepository, sessions::SqliteSessionRepository, turns::SqliteTurnRepository,
};

use self::validation::ensure_confirmed_event_matches_session_boundary;
use super::{
    EventIngestResult, PontiaEvent,
    projection_rows::{event_from_row, session_from_row, turn_from_row},
};
use crate::UpsertAgentBindingRequest;
#[cfg(any(test, feature = "generic-test-client"))]
use crate::{AgentEventBroker, LiveOutputService};
pub(crate) use effects::PostCommitEffects;
#[cfg(any(test, feature = "generic-test-client"))]
use pontia_core::domain::TurnTopology;

#[derive(Clone)]
pub struct EventIngestService {
    store: crate::ClientControlStore,
    clients: crate::clients::ClientRegistry,
    effects: PostCommitEffects,
    pub(crate) cache: Option<crate::timeline_cache::TimelineCache>,
}

impl EventIngestService {
    pub fn agent_events(&self) -> Option<&crate::AgentEventBroker> {
        self.effects.agent_events.as_ref()
    }

    pub fn history_changed(&self, session: &str) {
        if let Some(output) = &self.effects.live_output {
            output.discard_session(session);
        }
        if let Some(events) = &self.effects.agent_events {
            events.history_changed(session);
        }
    }

    pub fn clients(&self) -> crate::clients::ClientRegistry {
        self.clients.clone()
    }
    #[cfg(any(test, feature = "generic-test-client"))]
    pub fn with_clients(mut self, clients: crate::clients::ClientRegistry) -> Self {
        self.clients = clients;
        self
    }

    /// Notifies the input scheduler that a client channel can accept work.
    pub fn control_available(&self, session: &str) {
        self.effects.scheduler.wake(session.into());
    }

    pub fn store(&self) -> crate::ClientControlStore {
        self.store.clone()
    }

    pub fn native_sessions(&self) -> crate::sessions::NativeSessionService {
        crate::sessions::NativeSessionService::new(self.db(), self.clone())
    }
    pub fn native_turns(&self) -> crate::turns::NativeTurnService {
        crate::turns::NativeTurnService::new(self.db(), self.clone())
    }

    pub(crate) fn db(&self) -> SqlitePool {
        self.store.pool.clone()
    }

    pub(crate) fn new(
        store: crate::ClientControlStore,
        clients: crate::clients::ClientRegistry,
        effects: PostCommitEffects,
    ) -> Self {
        Self {
            store,
            clients,
            cache: None,
            effects,
        }
    }

    #[cfg(any(test, feature = "generic-test-client"))]
    pub fn for_projection_tests(pool: SqlitePool) -> Self {
        Self {
            store: crate::ClientControlStore::new(pool),
            clients: Default::default(),
            cache: None,
            effects: PostCommitEffects::default(),
        }
    }

    #[cfg(any(test, feature = "generic-test-client"))]
    pub fn with_agent_events(mut self, agent_events: AgentEventBroker) -> Self {
        self.effects.agent_events = Some(agent_events);
        self
    }

    pub fn live_output(&self) -> Option<crate::LiveOutputService> {
        self.effects.live_output.clone()
    }

    #[cfg(any(test, feature = "generic-test-client"))]
    pub fn with_live_output(mut self, live_output: LiveOutputService) -> Self {
        self.effects.live_output = Some(live_output);
        self
    }

    pub(crate) async fn recover_timeline_boundary(
        &self,
        session_id: &str,
        turn_id: &str,
        client_type: &str,
        binding_id: &str,
        boundary: pontia_core::domain::TimelineBoundary,
    ) -> Result<()> {
        use pontia_core::domain::{EventSource, EventType, TimelineBoundary};
        let position = match &boundary {
            TimelineBoundary::Head { .. } => "head",
            TimelineBoundary::Tail { .. } => "tail",
        };
        let event = DomainEvent::new(
            format!("timeline-recovery:{binding_id}:{turn_id}:{position}"),
            session_id.into(),
            Some(turn_id.into()),
            EventSource::SystemMonitor,
            client_type.into(),
            EventType::TurnTimelineBoundaryRecovered,
            serde_json::json!({"binding_id": binding_id}),
        )
        .with_timeline_boundary(boundary);
        self.ingest_domain_event(event, None, false, None).await?;
        Ok(())
    }

    pub(crate) async fn recover_turn_topology(
        &self,
        binding: &crate::AgentBinding,
        turn_id: &str,
        topology: pontia_core::domain::TurnTopology,
    ) -> Result<()> {
        use pontia_core::domain::{EventSource, EventType};
        let event = DomainEvent::new(
            format!("topology-recovery:{}:{turn_id}", binding.id),
            binding.session_id.clone(),
            Some(turn_id.into()),
            EventSource::SystemMonitor,
            binding.client_type.clone(),
            EventType::TurnTopologyRecovered,
            serde_json::json!({"binding_id": binding.id}),
        )
        .with_topology(topology);
        self.ingest_domain_event(event, None, false, None).await?;
        Ok(())
    }

    pub async fn ingest_pontia_event(&self, event: PontiaEvent) -> Result<EventIngestResult> {
        self.ingest_domain_event(event.into_reported_event().into(), None, false, None)
            .await
            .map(|result| result.expect("unconditional event ingestion returns a result"))
    }

    pub(crate) async fn ingest_startup_timeout_event(&self, event: PontiaEvent) -> Result<bool> {
        Ok(self
            .ingest_domain_event(
                event.into_reported_event().into(),
                None,
                false,
                Some(commit::CommitCondition::SessionState(
                    SessionState::Starting,
                )),
            )
            .await?
            .is_some())
    }

    /// Ingests a Pontia runtime observation while fencing it to the currently
    /// bound runtime instance.
    pub async fn ingest_runtime_observation_event(
        &self,
        event: PontiaEvent,
    ) -> Result<EventIngestResult> {
        self.ingest_domain_event(event.into_reported_event().into(), None, true, None)
            .await
            .map(|result| result.expect("unconditional event ingestion returns a result"))
    }

    /// Injects an event for storage/projection tests and the in-process generic test client.
    ///
    /// Available only with test support enabled.
    /// It bypasses fact normalization, report validation and runtime fencing; it still
    /// runs the shared persistence, projection and configured post-commit effects.
    /// Do not use it for production adapters or add a replay path through it.
    /// Client facts must use [`Self::report_fact`]; Pontia-owned facts must use
    /// [`Self::ingest_pontia_event`] (or [`Self::ingest_runtime_observation_event`]
    /// for runtime observations that require fencing).
    #[cfg(any(test, feature = "generic-test-client"))]
    pub async fn ingest_reported_event(&self, event: ReportedEvent) -> Result<EventIngestResult> {
        self.ingest_domain_event(event.into(), None, false, None)
            .await
            .map(|result| result.expect("unconditional event ingestion returns a result"))
    }

    /// Injects ready only for the generic test client; real clients return no event here.
    /// Production client readiness must be reported through [`Self::report_fact`].
    pub(crate) async fn ingest_in_process_ready_event(
        &self,
        client_type: &str,
        session_id: &str,
        runtime_id: Option<&str>,
    ) -> Result<()> {
        let Some(event) = runtime_id.and_then(|runtime_id| {
            self.clients
                .get(client_type)
                .and_then(|entry| entry.session.as_ref())
                .and_then(|client| client.ready(session_id, runtime_id))
        }) else {
            return Ok(());
        };
        self.ingest_domain_event(event.into(), None, false, None)
            .await?;
        Ok(())
    }

    /// Persists an already normalized event with transaction-time runtime fencing.
    ///
    /// This is the lower-level persistence step used by [`Self::report_fact`].
    /// "Confirmed" means the caller has already normalized and validated the fact;
    /// this method does not perform the full report validation itself.
    /// Production adapters must call [`Self::report_fact`], even for in-process reports.
    pub(crate) async fn ingest_confirmed_event(
        &self,
        event: ReportedEvent,
    ) -> Result<EventIngestResult> {
        self.ingest_domain_event(event.into(), None, true, None)
            .await
            .map(|result| result.expect("unconditional event ingestion returns a result"))
    }

    /// Injects an event with explicit topology for storage/projection and query tests.
    /// Like [`Self::ingest_reported_event`], this bypasses report validation and runtime
    /// fencing and requires test support. Production client facts
    /// must use [`Self::report_fact`], which derives topology through normal ingestion.
    #[cfg(any(test, feature = "generic-test-client"))]
    pub async fn ingest_event_with_topology(
        &self,
        event: ReportedEvent,
        topology: TurnTopology,
    ) -> Result<EventIngestResult> {
        let mut event: DomainEvent = event.into();
        event.topology = Some(topology);
        self.ingest_domain_event(event, None, false, None)
            .await
            .map(|result| result.expect("unconditional event ingestion returns a result"))
    }

    pub(crate) async fn ingest_pontia_event_with_agent_binding(
        &self,
        event: PontiaEvent,
        binding: UpsertAgentBindingRequest,
    ) -> Result<EventIngestResult> {
        self.ingest_domain_event(
            event.into_reported_event().into(),
            Some(binding),
            false,
            None,
        )
        .await
        .map(|result| result.expect("unconditional event ingestion returns a result"))
    }

    pub(crate) async fn create_subscription_if_unbound(
        &self,
        event: PontiaEvent,
        binding: UpsertAgentBindingRequest,
    ) -> Result<bool> {
        Ok(self
            .ingest_domain_event(
                event.into_reported_event().into(),
                Some(binding),
                false,
                Some(commit::CommitCondition::NativeSessionUnbound),
            )
            .await?
            .is_some())
    }

    async fn ingest_domain_event(
        &self,
        event: DomainEvent,
        initial_agent_binding: Option<UpsertAgentBindingRequest>,
        enforce_runtime_fence: bool,
        condition: Option<commit::CommitCondition>,
    ) -> Result<Option<EventIngestResult>> {
        let outcome = commit::EventCommitter::new(self)
            .commit(
                event,
                initial_agent_binding,
                enforce_runtime_fence,
                condition,
                None,
            )
            .await?;
        self.apply_outcome(outcome).await
    }

    async fn apply_outcome(
        &self,
        outcome: commit::CommitOutcome,
    ) -> Result<Option<EventIngestResult>> {
        match outcome {
            commit::CommitOutcome::Skipped => Ok(None),
            commit::CommitOutcome::Duplicate { result, .. } => Ok(Some(result)),
            commit::CommitOutcome::Committed {
                result,
                events,
                max_position,
                phase,
            } => {
                // A commit may also include an accompanying runtime event.
                // Only the primary event changes phase, once per transaction.
                if let Some(phase) = phase {
                    self.effects
                        .scheduler
                        .observe_phase(&result.session_id, max_position, phase);
                }
                self.effects.advance_head(max_position);
                if let (Some(cache), Some(event)) = (&self.cache, events.last())
                    && self
                        .clients
                        .data(&event.client_type)
                        .and_then(|data| data.timeline_cache_policy())
                        .is_some()
                {
                    cache
                        .touch(
                            &event.session_id,
                            time::OffsetDateTime::now_utc().unix_timestamp(),
                        )
                        .await;
                }
                for event in events {
                    if event.event_type
                        == pontia_core::domain::EventType::SessionCompactionCompleted
                        && let Some(cache) = &self.cache
                        && self
                            .clients
                            .data(&event.client_type)
                            .and_then(|data| data.timeline_cache_policy())
                            .is_some_and(|policy| policy.preserve_pre_compaction)
                        && let Err(error) = cache.record_compaction(&event).await
                    {
                        tracing::warn!(%error,"timeline compaction marker write failed");
                    }
                    self.effects.apply(&event).await?;
                }
                Ok(Some(result))
            }
        }
    }

    async fn ensure_confirmed_event_matches_session_boundary(
        &self,
        event: &DomainEvent,
    ) -> Result<()> {
        let runtime_bound = self
            .clients
            .spec(&event.client_type)
            .is_none_or(|spec| spec.adapter.runtime_binding.requires_session_runtime());
        ensure_confirmed_event_matches_session_boundary(
            &self.db(),
            event,
            runtime_bound,
            self.clients.control_runtime_role(&event.client_type),
        )
        .await
    }

    pub async fn get_session(&self, session_id: &str) -> Result<Option<SessionProjection>> {
        let mut sessions = self.load_session_projection(session_id).await?;
        Ok(sessions.pop())
    }

    pub async fn get_turn(&self, turn_id: &str) -> Result<Option<TurnProjection>> {
        SqliteTurnRepository::new(self.db())
            .get_projection(turn_id)
            .await?
            .map(turn_from_row)
            .transpose()
    }

    pub async fn list_events(&self, session_id: &str) -> Result<Vec<DomainEvent>> {
        let rows = SqliteEventRepository::new(self.db())
            .list_domain_event_rows(session_id)
            .await?;

        rows.into_iter().map(event_from_row).collect()
    }

    async fn load_session_projection(&self, session_id: &str) -> Result<Vec<SessionProjection>> {
        let rows = SqliteSessionRepository::new(self.db())
            .load_projection_rows(session_id)
            .await?;

        rows.into_iter().map(session_from_row).collect()
    }
}
