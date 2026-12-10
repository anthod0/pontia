use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use pontia_agent_control::CreateSessionRequest;
use pontia_core::domain::{EventSource, EventType};
use pontia_workflow::{SessionCreator, WorkflowRuntime};
use serde_json::json;

#[derive(Clone)]
pub(super) struct SequencedSessionCreator {
    outcomes: Arc<Mutex<VecDeque<Option<String>>>>,
    pub(super) requests: Arc<Mutex<Vec<CreateSessionRequest>>>,
}

impl SequencedSessionCreator {
    pub(super) fn new(outcomes: impl IntoIterator<Item = Option<&'static str>>) -> Self {
        Self {
            outcomes: Arc::new(Mutex::new(
                outcomes
                    .into_iter()
                    .map(|outcome| outcome.map(str::to_string))
                    .collect(),
            )),
            requests: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl SessionCreator for SequencedSessionCreator {
    async fn resolve_profile(
        &self,
        id: &str,
    ) -> pontia_workflow::Result<pontia_workflow::ProfileSessionConfig> {
        assert_eq!(id, "writer");
        Ok(pontia_workflow::ProfileSessionConfig {
            mode: Default::default(),
            client_type: "pi".into(),
            metadata: json!({}),
            model: None,
            reasoning_effort: None,
            system_instructions: None,
        })
    }

    async fn create_session(
        &self,
        request: CreateSessionRequest,
    ) -> pontia_workflow::Result<String> {
        self.requests
            .lock()
            .expect("session requests lock")
            .push(request);
        self.outcomes
            .lock()
            .expect("session outcomes lock")
            .pop_front()
            .expect("configured Session outcome")
            .ok_or_else(|| std::io::Error::other("configured Session creation failure").into())
    }
}

#[derive(Clone)]
pub(super) struct TestAgentEvents {
    pool: sqlx::SqlitePool,
    state: pontia_workflow::WorkflowState,
}

impl TestAgentEvents {
    pub(super) fn new(pool: sqlx::SqlitePool, state: pontia_workflow::WorkflowState) -> Self {
        Self { pool, state }
    }

    pub(super) async fn publish(&self, session_id: &str, event_type: EventType) {
        let source = if event_type == EventType::TurnDispatchFailed {
            EventSource::RuntimeManager
        } else if event_type.is_turn_event() {
            EventSource::AgentAdapter
        } else {
            EventSource::AgentClient
        };
        let event_id = format!("evt_{session_id}_{event_type}");
        let payload = if matches!(
            event_type,
            EventType::TurnFailed | EventType::SessionError | EventType::TurnDispatchFailed
        ) {
            json!({"failure":{"category":"quota","summary":"Daily quota exhausted","code":"provider_limit","detail":"Reset at midnight","retryable":true}})
        } else if matches!(
            event_type,
            EventType::TurnStarted | EventType::SessionExited
        ) {
            json!({ "runtime_id": format!("runtime_{session_id}") })
        } else {
            json!({})
        };
        sqlx::query("INSERT OR IGNORE INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES (?1,'pi','busy','workflow',?1)")
            .bind(session_id).execute(&self.pool).await.unwrap();
        sqlx::query(
            r#"INSERT OR IGNORE INTO events
               (event_id, session_id, turn_id, source, client_type, event_type, occurred_at, payload)
               VALUES (?, ?, ?, ?, 'pi', ?, '2026-07-31T00:00:00Z', ?)"#,
        )
        .bind(&event_id)
        .bind(session_id)
        .bind(event_type.is_turn_event().then_some("turn_root"))
        .bind(source.to_string())
        .bind(event_type.to_string())
        .bind(payload.to_string())
        .execute(&self.pool)
        .await
        .expect("persist Agent fact");
        self.state.catch_up().await.unwrap();
    }
}

pub(super) fn spawn_coordinator<S>(
    pool: sqlx::SqlitePool,
    sessions: S,
    events: TestAgentEvents,
    pontia_home: std::path::PathBuf,
) -> tokio::task::JoinHandle<()>
where
    S: SessionCreator + Clone + Send + Sync + 'static,
{
    let (shutdown_tx, shutdown) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        let _keepalive = shutdown_tx;
        let app = pontia_agent_control::AgentControl::builder(pool, pontia_home.clone())
            .clients(crate::test_doubles::clients())
            .build();
        let delivery = events.state.clone().run_delivery(
            crate::session_dispatcher::SessionDispatcher(app.clone()),
            shutdown.clone(),
        );
        let runtime =
            WorkflowRuntime::with_services(events.state.clone(), &app, sessions).run(shutdown);
        tokio::join!(delivery, runtime).1.unwrap();
    })
}

// This fixture uses the persisted client identifier without loading its native adapter.
pub(super) fn clients() -> pontia_agent_control::clients::ClientRegistry {
    static SPEC: std::sync::OnceLock<pontia_agent_control::client_contract::AgentClientSpec> =
        std::sync::OnceLock::new();
    let spec = SPEC.get_or_init(|| {
        let mut spec = pontia_agent_control::client_contract::TEST_SPEC.clone();
        spec.client_type = "pi";
        spec.adapter.dispatch = pontia_agent_control::client_contract::DispatchBehavior::Connected;
        spec.adapter.terminate =
            pontia_agent_control::client_contract::TerminateBehavior::Connected;
        spec.adapter.runtime = pontia_agent_control::client_contract::RuntimeBehavior::Tmux(
            pontia_agent_control::client_contract::TmuxRuntimeBehavior { hook_log: None },
        );
        spec.adapter.turn_lifecycle =
            pontia_agent_control::client_contract::TurnLifecycleBehavior::ClientManagedInteractive;
        spec
    });
    let mut clients = pontia_agent_control::clients::ClientRegistry::default();
    clients.register(pontia_agent_control::clients::ClientRegistration {
        quota: None,
        auth: None,
        configuration: None,
        interactions: None,
        service: None,
        instructions: None,
        events: None,
        session: None,
        prepare_on_input: false,
        spec,
        data: None,
    });
    clients
}
