use super::{CodexService, live_output::CodexLiveOutput};
use crate::runtime::{CodexRuntime, SubscriptionState};
use pontia_core::{
    Error, Result,
    domain::{DomainEvent, EventType, FailureCategory, FailureInfo},
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{broadcast, watch},
    time::Instant,
};

const INITIAL_DISCONNECT_BACKOFF: Duration = Duration::from_secs(5);
const MAX_DISCONNECT_BACKOFF: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DisconnectBackoff {
    failures: u32,
    next_attempt: Instant,
}

struct RecoveryTracker {
    disconnect_backoff: HashMap<String, DisconnectBackoff>,
    deprioritized: HashSet<String>,
    initial_backoff: Duration,
    max_backoff: Duration,
}

impl RecoveryTracker {
    fn new(initial_backoff: Duration, max_backoff: Duration) -> Self {
        Self {
            disconnect_backoff: HashMap::new(),
            deprioritized: HashSet::new(),
            initial_backoff,
            max_backoff,
        }
    }

    fn plan(
        &mut self,
        sessions: Vec<String>,
        now: Instant,
    ) -> (Vec<String>, HashMap<String, Instant>) {
        let active: HashSet<&str> = sessions.iter().map(String::as_str).collect();
        self.disconnect_backoff
            .retain(|session, _| active.contains(session.as_str()));
        self.deprioritized
            .retain(|session| active.contains(session.as_str()));

        let mut healthy = Vec::new();
        let mut deprioritized_ready = Vec::new();
        let mut due_retry = Vec::new();
        let mut deferred = HashMap::new();

        for session in sessions {
            if let Some(backoff) = self.disconnect_backoff.get(&session) {
                if backoff.next_attempt <= now {
                    due_retry.push((backoff.failures, backoff.next_attempt, session));
                } else {
                    deferred.insert(session, backoff.next_attempt);
                }
            } else if self.deprioritized.contains(&session) {
                deprioritized_ready.push(session);
            } else {
                healthy.push(session);
            }
        }

        due_retry.sort_by(|left, right| {
            (left.0, left.1, left.2.as_str()).cmp(&(right.0, right.1, right.2.as_str()))
        });
        let ordered = healthy
            .into_iter()
            .chain(deprioritized_ready)
            .chain(due_retry.into_iter().map(|(_, _, session)| session))
            .collect();
        (ordered, deferred)
    }

    fn record_disconnect(&mut self, session: &str, now: Instant) -> (u32, Duration) {
        let failures = self
            .disconnect_backoff
            .get(session)
            .map_or(0, |entry| entry.failures)
            .saturating_add(1);
        let multiplier = 1u32
            .checked_shl(failures.saturating_sub(1).min(16))
            .unwrap_or(u32::MAX);
        let delay = self
            .initial_backoff
            .saturating_mul(multiplier)
            .min(self.max_backoff);
        self.disconnect_backoff.insert(
            session.into(),
            DisconnectBackoff {
                failures,
                next_attempt: now + delay,
            },
        );
        self.deprioritized.insert(session.into());
        (failures, delay)
    }

    fn record_failure(&mut self, session: &str) {
        self.disconnect_backoff.remove(session);
        self.deprioritized.insert(session.into());
    }

    fn clear(&mut self, session: &str) {
        self.disconnect_backoff.remove(session);
        self.deprioritized.remove(session);
    }
}

impl Default for RecoveryTracker {
    fn default() -> Self {
        Self::new(INITIAL_DISCONNECT_BACKOFF, MAX_DISCONNECT_BACKOFF)
    }
}

enum ReconcileOutcome {
    Healthy,
    Unchanged,
    Failed { disconnected: bool },
}

struct Observation {
    unbound: HashSet<String>,
    events: Option<pontia_agent_control::AgentEventBroker>,
    threads: HashMap<String, String>,
    output: CodexLiveOutput,
    restored: HashMap<String, u64>,
    title_boundaries: HashMap<String, u64>,
    deferred_retry: HashMap<String, Instant>,
}

// Before the first input there is no subscription. Control follows the socket itself.
impl Drop for Observation {
    fn drop(&mut self) {
        if let Some(events) = &self.events {
            for session in &self.unbound {
                events.session_state_changed(
                    session,
                    pontia_agent_control::SessionStateScope::Control,
                );
            }
        }
    }
}

pub struct CodexObserver {
    service: CodexService,
    changes: broadcast::Receiver<(PathBuf, String)>,
    session_events: broadcast::Receiver<DomainEvent>,
    root: PathBuf,
    live_output: pontia_agent_control::LiveOutputService,
    interactions: pontia_agent_control::interactions::InteractionService,
    recovery: RecoveryTracker,
}

impl CodexObserver {
    pub fn new(state: &pontia_agent_control::ClientServiceContext, root: PathBuf) -> Self {
        Self {
            service: CodexService::new(state.event_ingest_service()),
            changes: super::observation_changes().subscribe(),
            session_events: state.agent_events().subscribe(),
            live_output: state.live_output(),
            interactions: state.interactions(),
            root,
            recovery: RecoveryTracker::default(),
        }
    }

    #[cfg(test)]
    pub(super) fn with_disconnect_backoff(
        mut self,
        initial_backoff: Duration,
        max_backoff: Duration,
    ) -> Self {
        self.recovery = RecoveryTracker::new(initial_backoff, max_backoff);
        self
    }

    pub async fn prepare(&self) -> Result<()> {
        self.root.canonicalize()?;
        Ok(())
    }

    pub async fn run(mut self, mut shutdown: watch::Receiver<bool>) {
        self.root = match self.root.canonicalize() {
            Ok(root) => root,
            Err(error) => {
                tracing::error!(%error, "Codex observation root is unavailable");
                return;
            }
        };
        loop {
            if *shutdown.borrow() {
                break;
            }
            let active = match self.has_active_sessions().await {
                Ok(active) => active,
                Err(error) => {
                    tracing::error!(%error, "Codex observation could not read Sessions");
                    tokio::select! {
                        _ = shutdown.changed() => break,
                        _ = tokio::time::sleep(Duration::from_secs(1)) => continue,
                    }
                }
            };
            if !active {
                tokio::select! {
                    _ = shutdown.changed() => break,
                    change = self.changes.recv() => {
                        match change {
                            Ok((root, _)) if root == self.root => {},
                            Err(broadcast::error::RecvError::Lagged(_)) => {},
                            _ => continue,
                        }
                    }
                }
                continue;
            }
            let observed = match CodexRuntime::ensure(&self.root).await {
                Ok(runtime) => {
                    match self.observe(runtime.clone(), &mut shutdown).await {
                        Ok(()) => {
                            runtime.clear_subscriptions().await;
                            break;
                        }
                        Err(error) => tracing::warn!(%error, "Codex observation interrupted"),
                    }
                    Some(runtime)
                }
                Err(error) => {
                    tracing::warn!(%error, "Codex app-server unavailable");
                    None
                }
            };
            if *shutdown.borrow() {
                break;
            }
            tokio::select! {
                _ = shutdown.changed() => break,
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
            if let Some(runtime) = observed {
                // The socket can close before the reaper publishes the exit diagnostics.
                if runtime.connection().await.is_err()
                    && let Some(exit) = runtime.process_exit()
                    && !exit.status.success()
                {
                    self.report_crash(&runtime, exit).await;
                }
                runtime.clear_subscriptions().await;
            }
        }
    }

    pub(super) async fn report_crash(
        &self,
        runtime: &CodexRuntime,
        exit: pontia_runtime::ProcessExit,
    ) {
        use std::os::unix::process::ExitStatusExt;
        // Management shutdown holds the exclusive lock while deliberately terminating servers.
        let _launch = match pontia_runtime::launch_lock::launch(&runtime.root) {
            Ok(lock) => lock,
            Err(Error::StateConflict(_)) => return,
            Err(error) => {
                tracing::warn!(%error, "Could not check Codex shutdown state");
                return;
            }
        };
        let failure = FailureInfo {
            category: FailureCategory::ClientProcess,
            summary: format!("Codex app-server exited unexpectedly ({})", exit.status),
            code: exit
                .status
                .code()
                .map(|n| format!("exit_code:{n}"))
                .or_else(|| exit.status.signal().map(|n| format!("signal:{n}"))),
            detail: (!exit.stderr_tail.is_empty())
                .then(|| String::from_utf8_lossy(&exit.stderr_tail).into_owned()),
            retryable: false,
        };
        for session in runtime.subscribed_sessions().await {
            let _operation = runtime.lock_session(&session).await;
            let result: Result<()> = async {
                if !self.observes(runtime, &session).await? {
                    return Ok(());
                }
                if let Some(current) =
                    CodexRuntime::for_session(&self.service.store, &session).await?
                    && !std::ptr::eq(current.as_ref(), runtime)
                    && current.subscription(&session).await.is_some()
                {
                    return Ok(());
                }
                self.service
                    .session_error(&session, "app_server_crashed", &failure)
                    .await
            }
            .await;
            if let Err(error) = result {
                tracing::warn!(%session, %error, "Could not report Codex app-server crash");
            }
        }
    }

    pub(super) async fn has_active_sessions(&self) -> Result<bool> {
        use pontia_core::domain::SessionState;
        let states = [
            SessionState::Created,
            SessionState::Starting,
            SessionState::Idle,
            SessionState::Busy,
            SessionState::WaitingForInteraction,
            SessionState::Interrupted,
        ];
        let sessions: Vec<String> = self
            .service
            .queries()
            .list_sessions_by_client(
                "codex",
                &states,
                Some(("codex_control_root", self.root.to_string_lossy().as_ref())),
            )
            .await?;
        Ok(!sessions.is_empty())
    }

    async fn observes(&self, runtime: &CodexRuntime, session: &str) -> Result<bool> {
        Ok(!CodexService::has_confirmed_exit(session).await
            && matches!(
                runtime.subscription(session).await,
                Some(
                    SubscriptionState::Available
                        | SubscriptionState::AwaitingFirstInput
                        | SubscriptionState::Reconciling
                )
            )
            && self
                .service
                .queries()
                .session_state(session)
                .await?
                .is_some_and(|state| state != pontia_core::domain::SessionState::Exited))
    }

    fn apply_reconcile_outcome(
        &mut self,
        session: &str,
        outcome: ReconcileOutcome,
        observation: &mut Observation,
    ) -> Result<()> {
        match outcome {
            ReconcileOutcome::Healthy => {
                self.recovery.clear(session);
                observation.deferred_retry.remove(session);
                Ok(())
            }
            ReconcileOutcome::Unchanged => Ok(()),
            ReconcileOutcome::Failed { disconnected: true } => {
                let (failures, backoff) = self.recovery.record_disconnect(session, Instant::now());
                observation.deferred_retry.remove(session);
                tracing::warn!(
                    %session,
                    failures,
                    backoff_ms = backoff.as_millis() as u64,
                    "Codex session disconnected during recovery; backing off"
                );
                Err(Error::Unavailable("Codex disconnected".into()))
            }
            ReconcileOutcome::Failed {
                disconnected: false,
            } => {
                self.recovery.record_failure(session);
                observation.deferred_retry.remove(session);
                Ok(())
            }
        }
    }

    async fn reconcile_all(
        &mut self,
        runtime: &CodexRuntime,
        connection: &Arc<crate::runtime::protocol::Connection>,
        observation: &mut Observation,
    ) -> Result<()> {
        let sessions: Vec<String> = self
            .service
            .queries()
            .list_sessions_by_client(
                "codex",
                &[],
                Some((
                    "codex_control_root",
                    runtime.root.to_string_lossy().as_ref(),
                )),
            )
            .await?;
        let (ordered, deferred) = self.recovery.plan(sessions, Instant::now());
        observation.deferred_retry = deferred;
        for session in ordered {
            if !connection.is_connected() {
                return Err(Error::Unavailable("Codex disconnected".into()));
            }
            let outcome = self
                .reconcile_session(runtime, connection, &session, true, observation)
                .await?;
            self.apply_reconcile_outcome(&session, outcome, observation)?;
        }
        Ok(())
    }

    async fn reconcile_session(
        &self,
        runtime: &CodexRuntime,
        connection: &Arc<crate::runtime::protocol::Connection>,
        session: &str,
        recover: bool,
        observation: &mut Observation,
    ) -> Result<ReconcileOutcome> {
        let _operation = runtime.lock_session(session).await;
        let Some(fields) = self
            .service
            .queries()
            .client_session_fields(session)
            .await?
        else {
            return Ok(ReconcileOutcome::Healthy);
        };
        let state = fields.state;
        let thread = fields.client_session_key;
        if fields.client_type != "codex"
            || fields.metadata["codex_control_root"].as_str()
                != Some(runtime.root.to_string_lossy().as_ref())
        {
            return Ok(ReconcileOutcome::Healthy);
        }
        if let Some(thread) = &thread {
            observation.unbound.remove(session);
            observation.threads.insert(thread.clone(), session.into());
        }
        let unloaded = connection
            .unloaded_threads
            .lock()
            .await
            .contains_key(thread.as_deref().unwrap_or(""));
        if unloaded {
            self.service.suspend_reload(session).await?;
        }
        if state == pontia_core::domain::SessionState::Error {
            runtime.clear_subscription(session).await;
            return Ok(ReconcileOutcome::Healthy);
        }
        if state == pontia_core::domain::SessionState::Exited
            || CodexService::has_confirmed_exit(session).await
            || runtime.subscription(session).await == Some(SubscriptionState::ExitPending)
            || unloaded
            || (self.service.reload_suspended(session).await?
                && runtime.subscription(session).await.is_none())
        {
            super::interactions::expire_matching(&self.interactions, connection, |i| {
                i.session == session
            })
            .await?;
            observation.output.invalidate(session);
            observation.restored.remove(session);
            runtime.clear_subscription(session).await;
            if recover
                && state != pontia_core::domain::SessionState::Exited
                && let Some(thread) = thread
            {
                if !connection.is_connected() {
                    return Err(Error::Unavailable("Codex disconnected".into()));
                }
                // Unloading prevents reload, but persisted history can still confirm a
                // terminal fact lost before the unload notification.
                let result: Result<()> = async {
                    if let Some(turns) = self.service.turns(connection, &thread).await? {
                        self.service
                            .reconcile_turns(session, runtime, &turns)
                            .await?;
                    }
                    Ok(())
                }
                .await;
                if let Err(error) = result {
                    tracing::warn!(%session, %error, "Codex unloaded thread history unavailable");
                    if !connection.is_connected() {
                        return Ok(ReconcileOutcome::Failed { disconnected: true });
                    }
                }
            }
            return Ok(ReconcileOutcome::Healthy);
        }
        let Some(thread) = thread else {
            if observation.unbound.insert(session.into())
                && let Some(events) = &observation.events
            {
                drop(_operation);
                events.session_state_changed(
                    session,
                    pontia_agent_control::SessionStateScope::Control,
                );
            }
            self.service.event_ingest.control_available(session);
            return Ok(ReconcileOutcome::Healthy);
        };
        if !connection.is_connected() {
            return Err(Error::Unavailable("Codex disconnected".into()));
        }
        let result: Result<()> = async {
            if recover
                && !matches!(
                    runtime.subscription(session).await,
                    Some(SubscriptionState::Available | SubscriptionState::AwaitingFirstInput)
                )
            {
                self.service
                    .subscribe(session, runtime, &thread, false)
                    .await?;
            }
            if runtime.subscription(session).await == Some(SubscriptionState::Available)
                && (recover
                    || observation.restored.get(session).copied()
                        != runtime.subscription_revision(session).await)
            {
                if recover {
                    let (snapshot, boundary) = connection
                        .call_observed(
                            "thread/read",
                            serde_json::json!({"threadId":thread,"includeTurns":false}),
                        )
                        .await?;
                    let _current = runtime.current_guard().await?;
                    if snapshot["thread"]["status"]["type"] == "systemError" {
                        self.service.system_error(session).await?;
                        return Ok(());
                    }
                    if let Some(title) = snapshot["thread"].get("name") {
                        self.service.title_fact(session, title).await?;
                        observation
                            .title_boundaries
                            .insert(session.into(), boundary);
                    }
                }
                observation
                    .output
                    .restore(&self.service, runtime, session, &thread)
                    .await?;
                if let Some(revision) = runtime.subscription_revision(session).await {
                    observation.restored.insert(session.into(), revision);
                }
            }
            super::interactions::reconcile(
                &self.interactions,
                &self.service.event_ingest,
                connection,
            )
            .await
        }
        .await;
        if let Err(error) = result {
            observation.output.invalidate(session);
            observation.restored.remove(session);
            if runtime.subscription(session).await == Some(SubscriptionState::Reconciling) {
                runtime.clear_subscription(session).await;
            }
            tracing::warn!(%session, %error, "Codex observation recovery failed");
            return Ok(ReconcileOutcome::Failed {
                disconnected: !connection.is_connected(),
            });
        }
        if recover
            || matches!(
                runtime.subscription(session).await,
                Some(SubscriptionState::Available | SubscriptionState::AwaitingFirstInput)
            )
        {
            Ok(ReconcileOutcome::Healthy)
        } else {
            Ok(ReconcileOutcome::Unchanged)
        }
    }

    async fn observe(
        &mut self,
        runtime: Arc<CodexRuntime>,
        shutdown: &mut watch::Receiver<bool>,
    ) -> Result<()> {
        let connection = runtime.connection().await?;
        let result = self
            .observe_connection(runtime, &connection, shutdown)
            .await;
        let associations = connection.interactions.lock().await;
        let waiting = associations
            .iter()
            .map(|(id, native)| (native.session.clone(), id.clone()))
            .collect();
        self.interactions.await_reconnect(waiting).await;
        result
    }

    async fn observe_connection(
        &mut self,
        runtime: Arc<CodexRuntime>,
        connection: &Arc<crate::runtime::protocol::Connection>,
        shutdown: &mut watch::Receiver<bool>,
    ) -> Result<()> {
        if let Some(events) = self.service.event_ingest.agent_events() {
            runtime.events.get_or_init(|| events.clone());
        }
        runtime
            .instructions_service
            .get_or_init(|| self.service.instructions());
        let mut events = connection.events.subscribe();
        if !connection.is_connected() {
            return Err(Error::Unavailable("Codex disconnected".into()));
        }
        let mut observation = Observation {
            unbound: HashSet::new(),
            events: runtime.events.get().cloned(),
            threads: HashMap::new(),
            output: CodexLiveOutput::new(self.live_output.clone()),
            restored: Default::default(),
            title_boundaries: Default::default(),
            deferred_retry: HashMap::new(),
        };
        self.reconcile_all(&runtime, connection, &mut observation)
            .await?;
        let mut permission_retry = tokio::time::interval(Duration::from_secs(1));
        loop {
            let next_retry = observation
                .deferred_retry
                .iter()
                .min_by_key(|(session, deadline)| (*deadline, session.as_str()))
                .map(|(session, deadline)| (session.clone(), *deadline));
            let retry_sleep = async {
                match next_retry.as_ref() {
                    Some((_, deadline)) => tokio::time::sleep_until(*deadline).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = retry_sleep, if next_retry.is_some() => {
                    if let Some((session, _)) = next_retry {
                        observation.deferred_retry.remove(&session);
                        let outcome = self
                            .reconcile_session(&runtime, connection, &session, true, &mut observation)
                            .await?;
                        self.apply_reconcile_outcome(&session, outcome, &mut observation)?;
                    }
                }
                _ = permission_retry.tick(), if !connection.interaction_events.lock().await.is_empty() => {
                    super::interactions::observe_native(&self.interactions, &self.service.event_ingest, connection).await?;
                }
                _ = shutdown.changed() => return Ok(()),
                change = self.changes.recv() => {
                    match change {
                        Ok((root, session)) if root == runtime.root => {
                            let outcome = self.reconcile_session(&runtime, connection, &session, false, &mut observation).await?;
                            self.apply_reconcile_outcome(&session, outcome, &mut observation)?;
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            self.reconcile_all(&runtime, connection, &mut observation).await?;
                        }
                        _ => {},
                    }
                }
                event = self.session_events.recv() => {
                    match event {
                        Ok(event) if event.client_type == "codex" && matches!(event.event_type, EventType::SessionExited | EventType::SessionError) => {
                            let outcome = self.reconcile_session(&runtime, connection, &event.session_id, false, &mut observation).await?;
                            self.apply_reconcile_outcome(&event.session_id, outcome, &mut observation)?;
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            self.reconcile_all(&runtime, connection, &mut observation).await?;
                        }
                        _ => {},
                    }
                }
                event = events.recv() => {
                    let event = match event {
                        Ok(event) => event,
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            super::interactions::reconcile(&self.interactions, &self.service.event_ingest, connection).await?;
                            for session in observation.threads.values() { observation.output.invalidate(session); }
                            observation.restored.clear();
                            self.reconcile_all(&runtime, connection, &mut observation).await?;
                            continue;
                        }
                        Err(_) => return Err(Error::Unavailable("Codex event stream closed".into())),
                    };
                    if event["method"] == "pontia/disconnected" { return Err(Error::Unavailable("Codex disconnected".into())); }
                    let result: Result<()> = async {
                    super::interactions::reconcile(&self.interactions, &self.service.event_ingest, connection).await?;
                    let Some(thread) = event.pointer("/params/threadId").and_then(Value::as_str) else { return Ok(()) };
                    let session = match observation.threads.get(thread) {
                        Some(session) => session.clone(),
                        None => match self.service.store.bindings().binding_for_client_session("codex", thread).await? {
                            Some(binding) => binding.session_id,
                            _ => return Ok(()),
                        },
                    };
                    observation.threads.insert(thread.to_string(), session.clone());
                    if event["method"] == "thread/reverted" {
                        let _operation = runtime.lock_session(&session).await;
                        let _current = runtime.current_guard().await?;
                        observation.output.invalidate(&session);
                        observation.restored.remove(&session);
                        self.service.event_ingest.history_changed(&session);
                        // Successful revert has already reloaded the native thread and kept
                        // its subscriptions. Only retire unloads preceding that confirmation.
                        let mut unloaded = connection.unloaded_threads.lock().await;
                        if unloaded.get(thread).is_some_and(|sequence| *sequence > event.sequence)
                            || runtime.subscription(&session).await == Some(SubscriptionState::ExitPending)
                            || CodexService::has_confirmed_exit(&session).await
                            || !self.service.session_accepts_control(&session).await? {
                            return Ok(());
                        }
                        let reloaded = unloaded.remove(thread).is_some();
                        self.service.clear_reload_suspended(&session).await?;
                        let changed = runtime.record_subscription(&session, SubscriptionState::Available).await;
                        drop(unloaded);
                        drop(_current);
                        drop(_operation);
                        if changed || reloaded { runtime.control_changed(&session); }
                        self.service.event_ingest.control_available(&session);
                        return Ok(());
                    }
                    if connection.unloaded_threads.lock().await.contains_key(thread) {
                        let _operation = runtime.lock_session(&session).await;
                        // Explicit resume may have completed while this event waited for the lock.
                        if !connection.unloaded_threads.lock().await.contains_key(thread) { return Ok(()); }
                        self.service.suspend_reload(&session).await?;
                        observation.output.invalidate(&session);
                        observation.restored.remove(&session);
                        runtime.clear_subscription(&session).await;
                        if event["method"] == "thread/status/changed" && self.service.session_accepts_control(&session).await?
                            && let Some(turns) = self.service.turns(connection, thread).await? {
                            self.service.reconcile_turns(&session, &runtime, &turns).await?;
                        }
                        if event["method"] == "turn/completed" && self.service.session_accepts_control(&session).await? {
                            let _current = runtime.current_guard().await?;
                            self.service.turn_fact(&session, &event["params"]["turn"], "notification").await?;
                        }
                        return Ok(());
                    }
                    if !matches!(runtime.subscription(&session).await, Some(SubscriptionState::Available | SubscriptionState::AwaitingFirstInput | SubscriptionState::Reconciling)) { return Ok(()); }
                    match event["method"].as_str() {
                        Some("thread/name/updated") => {
                            let _operation = runtime.lock_session(&session).await;
                            if !self.observes(&runtime, &session).await?
                                || observation.title_boundaries.get(&session).is_some_and(|boundary| event.sequence <= *boundary) {
                                return Ok(());
                            }
                            let _current = runtime.current_guard().await?;
                            self.service.title_fact(&session, &event["params"]["threadName"]).await?;
                        }
                        Some("thread/tokenUsage/updated") => {
                            let _operation = runtime.lock_session(&session).await;
                            if !self.observes(&runtime, &session).await? { return Ok(()); }
                            let _current = runtime.current_guard().await?;
                            self.service.context_usage_fact(&session, &event["params"]["tokenUsage"]).await?;
                        }
                        Some("thread/settings/updated") => {
                            let _current = runtime.current_guard().await?;
                            self.service.model_fact(&session, &event["params"]["threadSettings"]).await?;
                        }
                        Some("turn/started") => {
                            let _operation = runtime.lock_session(&session).await;
                            if !self.observes(&runtime, &session).await? { return Ok(()); }
                            if let Some(turns) = self.service.turns(connection, thread).await? {
                                self.service.reconcile_turns(&session, &runtime, &turns).await?;
                                if connection.unloaded_threads.lock().await.contains_key(thread) { return Ok(()); }
                                runtime.set_subscription(&session, SubscriptionState::Available).await;
                                observation.output.reconcile(&self.service, &runtime, &session, thread).await;
                                if let Some(revision) = runtime.subscription_revision(&session).await {
                                    observation.restored.insert(session.clone(), revision);
                                }
                            }
                        }
                        Some("item/started" | "item/completed") if event["params"]["item"]["type"] == "contextCompaction" => {
                            self.service.compaction_notification(&runtime, &session, &event).await?;
                        }
                        Some("item/started" | "item/completed") => {
                            let native = super::string(&event["params"], "turnId")?;
                            let bound = self.service.native_turns().is_bound(&session, native).await?;
                            if !bound {
                                // An empty native start was deferred until its operation
                                // became identifiable. Keep the real native Turn timestamps.
                                let mut turn = self.service.turns(connection, thread).await?
                                    .unwrap_or_default().into_iter().find(|turn| turn["id"] == native)
                                    .unwrap_or_else(|| serde_json::json!({"id":native,"status":"inProgress","items":[]}));
                                if turn["items"].as_array().is_none_or(|items| items.iter().all(|item| item["type"] == "contextCompaction")) {
                                    turn["items"] = serde_json::json!([event["params"]["item"]]);
                                }
                                let _operation = runtime.lock_session(&session).await;
                                let _current = runtime.current_guard().await?;
                                self.service.turn_fact(&session, &turn, "notification").await?;
                            }
                            if event["params"]["item"]["type"] == "userMessage" {
                                if let Err(error) = observation.output.user_message(&self.service, &runtime, &session, &event).await {
                                    tracing::warn!(%session, %error, "Codex live user input rejected");
                                }
                            } else if let Err(error) = observation.output.tool_call(&self.service, &runtime, &session, &event).await {
                                tracing::warn!(%session, %error, "Codex live output tool call rejected");
                            }
                        }
                        Some("error") => {
                            let params = &event["params"];
                            if params["willRetry"].as_bool() != Some(false) {
                                tracing::warn!(%session, error = %params["error"]["message"], "Codex turn error without terminal confirmation");
                                return Ok(());
                            }
                            let _operation = runtime.lock_session(&session).await;
                            if !self.observes(&runtime, &session).await? { return Ok(()); }
                            self.service.turn_error_notification(&session, &runtime, thread, params).await?;
                        }
                        Some("thread/status/changed") if event["params"]["status"]["type"] == "systemError" => {
                            let _operation = runtime.lock_session(&session).await;
                            if !self.observes(&runtime, &session).await? { return Ok(()); }
                            let _current = runtime.current_guard().await?;
                            self.service.system_error(&session).await?;
                        }
                        Some("item/commandExecution/outputDelta") => {
                            if let Err(error) = observation.output.tool_output(&self.service, &runtime, &session, &event).await {
                                tracing::warn!(%session, %error, "Codex live tool output rejected");
                            }
                        }
                        Some("item/agentMessage/delta") => {
                            if let Err(error) = observation.output.delta(&self.service, &runtime, &session, &event).await {
                                tracing::warn!(%session, %error, "Codex live output delta rejected");
                            }
                        }
                        Some("item/reasoning/summaryTextDelta") => {
                            if let Err(error) = observation.output.reasoning(&self.service, &runtime, &session, &event).await {
                                tracing::warn!(%session, %error, "Codex live reasoning delta rejected");
                            }
                        }
                        Some("turn/completed") => {
                            let _operation = runtime.lock_session(&session).await;
                            let _current = runtime.current_guard().await?;
                            self.service.turn_fact(&session, &event["params"]["turn"], "notification").await?;
                        }
                        _ => {}
                    }
                    Ok(())
                    }.await;
                    if let Err(error) = result {
                        tracing::warn!(%error, "Codex notification observation failed");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disconnect_backoff_doubles_caps_and_orders_healthy_sessions_first() {
        let mut tracker = RecoveryTracker::new(Duration::from_secs(5), Duration::from_secs(300));
        let start = Instant::now();

        assert_eq!(
            tracker.record_disconnect("poison", start),
            (1, Duration::from_secs(5))
        );
        let (ordered, deferred) = tracker.plan(
            vec!["poison".into(), "healthy-a".into(), "healthy-b".into()],
            start + Duration::from_secs(1),
        );
        assert_eq!(ordered, vec!["healthy-a", "healthy-b"]);
        assert_eq!(
            deferred.get("poison"),
            Some(&(start + Duration::from_secs(5)))
        );

        let (ordered, deferred) = tracker.plan(
            vec!["poison".into(), "healthy-a".into(), "healthy-b".into()],
            start + Duration::from_secs(5),
        );
        assert_eq!(ordered, vec!["healthy-a", "healthy-b", "poison"]);
        assert!(deferred.is_empty());

        let expected = [
            (2, 10),
            (3, 20),
            (4, 40),
            (5, 80),
            (6, 160),
            (7, 300),
            (8, 300),
        ];
        for (failures, secs) in expected {
            assert_eq!(
                tracker.record_disconnect("poison", start),
                (failures, Duration::from_secs(secs))
            );
        }

        tracker.clear("poison");
        let (ordered, deferred) = tracker.plan(
            vec!["poison".into(), "healthy-a".into()],
            start + Duration::from_secs(1),
        );
        assert_eq!(ordered, vec!["poison", "healthy-a"]);
        assert!(deferred.is_empty());
    }

    #[test]
    fn non_disconnect_failures_deprioritize_without_deferring_and_prune_inactive() {
        let mut tracker = RecoveryTracker::new(Duration::from_secs(5), Duration::from_secs(300));
        let now = Instant::now();

        tracker.record_failure("flaky");
        let (ordered, deferred) = tracker.plan(vec!["flaky".into(), "healthy".into()], now);
        assert_eq!(ordered, vec!["healthy", "flaky"]);
        assert!(deferred.is_empty());

        // Inactive sessions are pruned from tracker state.
        let (ordered, deferred) = tracker.plan(vec!["healthy".into()], now);
        assert_eq!(ordered, vec!["healthy"]);
        assert!(deferred.is_empty());
        let (ordered, _) = tracker.plan(vec!["flaky".into(), "healthy".into()], now);
        assert_eq!(ordered, vec!["flaky", "healthy"]);
    }

    #[test]
    fn due_retries_order_by_fewest_failures_then_earliest_deadline() {
        let mut tracker = RecoveryTracker::new(Duration::from_secs(5), Duration::from_secs(300));
        let start = Instant::now();

        tracker.record_disconnect("heavy", start);
        tracker.record_disconnect("heavy", start);
        tracker.record_disconnect("light-later", start + Duration::from_secs(2));
        tracker.record_disconnect("light-earlier", start + Duration::from_secs(1));

        let (ordered, deferred) = tracker.plan(
            vec![
                "heavy".into(),
                "light-later".into(),
                "healthy".into(),
                "light-earlier".into(),
            ],
            start + Duration::from_secs(30),
        );
        assert_eq!(
            ordered,
            vec!["healthy", "light-earlier", "light-later", "heavy"]
        );
        assert!(deferred.is_empty());
    }
}
