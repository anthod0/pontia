use crate::EventIngestService;
use pontia_core::{
    Error, Result,
    domain::{EventType, FailureInfo},
};
use pontia_storage_sqlite::repositories::native_turn_bindings::SqliteNativeTurnBindingRepository;
use serde_json::{Value, json};
use sqlx::SqlitePool;

#[derive(Clone)]
pub struct NativeTurnService {
    events: EventIngestService,
    pool: SqlitePool,
}

pub struct NativeTurnObservation {
    pub native_turn_id: String,
    pub input_summary: Option<String>,
    pub output_summary: Option<String>,
    pub terminal: Result<Option<EventType>>,
    pub started_at: Value,
    pub completed_at: Value,
    pub failure: Option<FailureInfo>,
    pub origin: String,
}

impl NativeTurnService {
    pub fn new(pool: SqlitePool, events: EventIngestService) -> Self {
        Self { pool, events }
    }

    pub async fn observe_turn(
        &self,
        session: &str,
        runtime_id: Option<&str>,
        turn: NativeTurnObservation,
    ) -> Result<()> {
        crate::runtime::ControlTarget::resolve(
            &self.pool,
            &self.events.clients(),
            session,
            runtime_id,
        )
        .await?;
        let native = &turn.native_turn_id;
        let existing: Option<(String,String)> = sqlx::query_as("SELECT t.turn_id,t.state FROM native_turn_bindings b JOIN turns t ON t.turn_id=b.turn_id WHERE b.session_id=? AND b.client_turn_id=?").bind(session).bind(native).fetch_optional(&self.pool).await?;
        if existing.as_ref().is_some_and(|(_, state)| {
            matches!(state.as_str(), "completed" | "failed" | "interrupted")
        }) {
            return Ok(());
        }
        if existing.is_none() {
            self.events.report_client_fact(session, runtime_id, EventType::TurnStarted, json!({"native_turn_id":native,"input":{"summary":turn.input_summary.as_deref().map(|s| s.chars().take(200).collect::<String>())},"metadata":{"native_turn_id":native,"native_started_at":turn.started_at,"observation":turn.origin}})).await?;
        }
        if let Some(kind) = turn.terminal? {
            if !matches!(
                kind,
                EventType::TurnCompleted | EventType::TurnFailed | EventType::TurnInterrupted
            ) {
                return Err(Error::Domain("Invalid native terminal fact".into()));
            }
            if let Some(text) = turn.output_summary {
                self.events
                    .report_client_fact(
                        session,
                        runtime_id,
                        EventType::TurnOutput,
                        json!({"native_turn_id":native,"output":{"summary":text}}),
                    )
                    .await?;
            }
            self.events.report_client_fact(session, runtime_id, kind, json!({"native_turn_id":native,"native_completed_at":turn.completed_at,"observation":turn.origin,"failure":turn.failure})).await?;
        }
        Ok(())
    }
}

impl NativeTurnService {
    pub async fn client_turn_id(&self, session_id: &str, turn_id: &str) -> Result<Option<String>> {
        crate::ControlQueryService::new(self.pool.clone())
            .client_turn_id(session_id, turn_id)
            .await
    }

    pub async fn turn_id(&self, session_id: &str, client_turn_id: &str) -> Result<Option<String>> {
        SqliteNativeTurnBindingRepository::new(self.pool.clone())
            .turn_id(session_id, client_turn_id)
            .await
    }

    pub async fn is_bound(&self, session_id: &str, client_turn_id: &str) -> Result<bool> {
        SqliteNativeTurnBindingRepository::new(self.pool.clone())
            .exists(session_id, client_turn_id)
            .await
    }

    pub async fn running_turn_id(
        &self,
        session_id: &str,
        client_turn_id: &str,
    ) -> Result<Option<String>> {
        SqliteNativeTurnBindingRepository::new(self.pool.clone())
            .running_turn_id(session_id, client_turn_id)
            .await
    }
}
