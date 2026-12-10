use super::{
    enrichment::{enrich_timeline_boundary, enrich_topology, should_resolve_topology},
    persistence::{insert_event_in_tx, persist_projections_in_tx},
    validation::{ensure_runtime_fence_in_tx, validate_turn_identity_in_tx},
};
use crate::ingestion::projection_rows::{event_from_row, session_from_row, turn_from_row};
use crate::{EventIngestResult, UpsertAgentBindingRequest, clients::ClientRegistry};
use pontia_core::{
    Error, Result,
    domain::{
        DomainEvent, EventType, MAX_TURN_INPUT_SUMMARY_CHARS, ProjectionState, SessionState,
        title_update_applies,
    },
};
use pontia_storage_sqlite::repositories::{
    events::SqliteEventRepository, sessions::SqliteSessionRepository, turns::SqliteTurnRepository,
};
use sqlx::SqlitePool;
use std::collections::HashMap;

pub(super) enum CommitCondition {
    SessionState(SessionState),
    NativeSessionUnbound(Option<String>),
}

pub(super) enum CommitOutcome {
    Skipped,
    Duplicate {
        result: EventIngestResult,
    },
    Committed {
        result: EventIngestResult,
        events: Vec<DomainEvent>,
        max_position: i64,
    },
}

pub(super) struct EventCommitter {
    pool: SqlitePool,
    clients: ClientRegistry,
    scheduler: crate::inbox::InboxScheduler,
}

impl EventCommitter {
    pub(super) fn new(service: &super::EventIngestService) -> Self {
        Self {
            pool: service.db(),
            clients: service.clients.clone(),
            scheduler: service.effects.scheduler.clone(),
        }
    }
    pub(super) async fn commit(
        &self,
        mut event: DomainEvent,
        initial_agent_binding: Option<UpsertAgentBindingRequest>,
        enforce_runtime_fence: bool,
        condition: Option<CommitCondition>,
        interaction: Option<crate::interactions::InteractionWrite<'_>>,
    ) -> Result<CommitOutcome> {
        event.validate_runtime_shape()?;
        normalize_failure(event.event_type, &mut event.payload)?;
        // Launch settings belong to the Session, not its durable or broadcast events.
        let runtime_environment = if event.event_type == EventType::SessionCreated
            && let Some(payload) = event.payload.as_object_mut()
        {
            payload.remove("runtime_environment")
        } else {
            None
        };
        // Bound durable input at the shared ingestion boundary, including
        // Pontia-owned and in-process events that do not pass through HTTP.
        if event.event_type.is_turn_event() {
            for pointer in ["/input/summary", "/input_summary"] {
                if let Some(serde_json::Value::String(summary)) = event.payload.pointer_mut(pointer)
                {
                    *summary = summary.chars().take(MAX_TURN_INPUT_SUMMARY_CHARS).collect();
                }
            }
        }
        let reported_turn_id = event.turn_id.clone();
        if event.event_type == EventType::TurnStarted
            && event.report_key.is_some()
            && event.turn_id.is_none()
        {
            event.turn_id = Some(pontia_core::ids::new_turn_id().to_string());
        }
        if event.event_type.is_turn_event() && event.turn_id.is_none() {
            return Err(Error::Domain(format!(
                "{} must carry turn_id",
                event.event_type
            )));
        }
        if event.report_key.is_none()
            && let Some(existing_version) = self
                .existing_event_state_version(&event.event_id, &event.session_id)
                .await?
        {
            return Ok(CommitOutcome::Duplicate {
                result: EventIngestResult {
                    accepted: true,
                    duplicate: true,
                    event_id: event.event_id,
                    session_id: event.session_id,
                    turn_id: event.turn_id,
                    state_version: existing_version,
                },
            });
        }

        let evidence = if let Some(data) = self.clients.data(&event.client_type) {
            data.take_evidence(&mut event)
        } else {
            crate::clients::NativeEventEvidence {
                entry_anchor: event
                    .payload
                    .get("native_turn_id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
                topology: None,
            }
        };
        enrich_timeline_boundary(&self.pool, &self.clients, &mut event, evidence.entry_anchor)
            .await;
        let topology_evidence = evidence.topology;
        let topology_binding_id = if should_resolve_topology(&self.clients, &event) {
            crate::AgentBindingService::new(self.pool.clone())
                .binding_for_session(&event.session_id)
                .await
                .ok()
                .flatten()
                .map(|binding| binding.id)
        } else {
            None
        };

        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if let (Some(CommitCondition::NativeSessionUnbound(_)), Some(binding)) =
            (&condition, &initial_agent_binding)
        {
            let bound: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM agent_bindings WHERE client_type=? AND client_session_key=?)",
            )
            .bind(&binding.client_type)
            .bind(&binding.client_session_key)
            .fetch_one(&mut *tx)
            .await?;
            if bound {
                return Ok(CommitOutcome::Skipped);
            }
        }
        if event.event_type != EventType::SessionCreated {
            let session_exists =
                SqliteTurnRepository::serialize_session_turn_writes_if_exists_in_tx(
                    &mut tx,
                    &event.session_id,
                )
                .await?;
            if !session_exists && (event.event_type.is_turn_event() || enforce_runtime_fence) {
                SqliteTurnRepository::serialize_session_turn_writes_in_tx(
                    &mut tx,
                    &event.session_id,
                )
                .await?;
            }
        }
        if let Some(write) = interaction {
            write.apply(&mut tx).await?;
        }
        if let Some(result) = duplicate_report(&mut tx, &event, reported_turn_id.as_deref()).await?
        {
            tx.commit().await?;
            return Ok(CommitOutcome::Duplicate { result });
        }
        if enforce_runtime_fence && event.event_type != EventType::SessionCreated {
            let spec = self.clients.spec(&event.client_type);
            ensure_runtime_fence_in_tx(
                &mut tx,
                &event,
                spec.is_some_and(|spec| spec.adapter.native_turn_identity),
                spec.is_some_and(|spec| spec.adapter.runtime_binding.requires_session_runtime()),
                spec.and_then(|spec| spec.adapter.control_runtime_role),
            )
            .await?;
        }
        if sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM events WHERE event_id=?")
            .bind(&event.event_id)
            .fetch_one(&mut *tx)
            .await?
            > 0
        {
            let state_version =
                SqliteEventRepository::session_event_count_in_tx(&mut tx, &event.session_id)
                    .await?;
            tx.commit().await?;
            return Ok(CommitOutcome::Duplicate {
                result: EventIngestResult {
                    accepted: true,
                    duplicate: true,
                    event_id: event.event_id,
                    session_id: event.session_id,
                    turn_id: event.turn_id,
                    state_version,
                },
            });
        }
        if matches!(
            event.event_type,
            EventType::RuntimeExited | EventType::SessionExited | EventType::SessionError
        ) && let Some(fingerprint) = event.payload["process_fingerprint"].as_str()
        {
            let current: Option<String> = sqlx::query_scalar(
                "SELECT process_fingerprint FROM session_runtimes
                 WHERE runtime_id = ? AND session_id = ? AND (? OR state IN ('starting','running'))",
            )
            .bind(event.payload["runtime_id"].as_str())
            .bind(&event.session_id)
            .bind(event.event_type != EventType::SessionError)
            .fetch_optional(&mut *tx)
            .await?
            .flatten();
            if current.as_deref() != Some(fingerprint) {
                return Err(Error::StateConflict(
                    "Process observation has been replaced".into(),
                ));
            }
        }
        if let Some(startup_event_id) = event.payload["startup_event_id"].as_str() {
            let latest: Option<String> = sqlx::query_scalar("SELECT event_id FROM events WHERE session_id=? AND event_type IN ('session.starting','session.resuming') ORDER BY rowid DESC LIMIT 1")
                .bind(&event.session_id).fetch_optional(&mut *tx).await?;
            if latest.as_deref() != Some(startup_event_id) {
                return Ok(CommitOutcome::Skipped);
            }
        }
        validate_turn_identity_in_tx(&mut tx, &event, enforce_runtime_fence).await?;
        let sessions =
            SqliteSessionRepository::load_projection_rows_in_tx(&mut tx, &event.session_id)
                .await?
                .into_iter()
                .map(session_from_row)
                .collect::<Result<Vec<_>>>()?;
        if let Some(CommitCondition::SessionState(expected_state)) = condition
            && !sessions
                .first()
                .is_some_and(|session| session.state == expected_state)
        {
            return Ok(CommitOutcome::Skipped);
        }
        let lifecycle = self.clients.spec(&event.client_type).map_or(
            crate::client_contract::SessionLifecycleBehavior::DEFAULT,
            |spec| spec.adapter.lifecycle,
        );
        if lifecycle.coupled_runtime
            && event.event_type == EventType::SessionReady
            && sessions
                .first()
                .is_some_and(|session| session.state.is_terminal())
        {
            return Err(Error::StateConflict(
                "Terminal runtime-coupled session cannot become ready".into(),
            ));
        }
        if event.event_type == EventType::SessionExited
            && sessions
                .first()
                .is_some_and(|session| session.state == SessionState::Exited)
        {
            let existing: Option<String> = sqlx::query_scalar("SELECT event_id FROM events WHERE session_id=? AND event_type='session.exited' ORDER BY rowid DESC LIMIT 1")
                .bind(&event.session_id).fetch_optional(&mut *tx).await?;
            if let Some(existing) = existing {
                return duplicate_without_effects(&mut tx, event, existing).await;
            }
        }
        if event.event_type == EventType::RuntimeExited {
            let runtime_id = event.payload["runtime_id"]
                .as_str()
                .expect("runtime event shape was validated");
            let role = event.payload["role"]
                .as_str()
                .expect("runtime event shape was validated");
            let already_exited: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM session_runtimes WHERE runtime_id=? AND session_id=? AND role=? AND state='exited')",
            )
            .bind(runtime_id)
            .bind(&event.session_id)
            .bind(role)
            .fetch_one(&mut *tx)
            .await?;
            if already_exited {
                let existing: Option<String> = sqlx::query_scalar(
                    "SELECT event_id FROM events WHERE session_id=? AND event_type='runtime.exited' AND json_extract(payload,'$.runtime_id')=? ORDER BY rowid DESC LIMIT 1",
                )
                .bind(&event.session_id)
                .bind(runtime_id)
                .fetch_optional(&mut *tx)
                .await?;
                if let Some(existing) = existing {
                    return duplicate_without_effects(&mut tx, event, existing).await;
                }
            }
        }
        let turns = SqliteTurnRepository::load_projection_rows_in_tx(&mut tx, &event.session_id)
            .await?
            .into_iter()
            .map(turn_from_row)
            .collect::<Result<Vec<_>>>()?;
        let terminal_turn = turns
            .iter()
            .find(|turn| Some(&turn.turn_id) == event.turn_id.as_ref() && turn.state.is_terminal());
        if event.event_type == EventType::TurnDispatchFailed
            && terminal_turn.is_some()
            && event.payload["message_id"].is_string()
        {
            // The client finished the Turn before its dispatch receipt arrived.
            // Keep that terminal fact and settle the queued input in this transaction.
            event.event_type = EventType::InboxMessageFailed;
        } else if matches!(
            event.event_type,
            EventType::TurnCompleted
                | EventType::TurnFailed
                | EventType::TurnInterrupted
                | EventType::TurnDispatchFailed
        ) && let Some(turn) = terminal_turn
        {
            let existing: String = if let Some(id) = turn
                .metadata
                .pointer("/terminal_provenance/event_id")
                .and_then(serde_json::Value::as_str)
            {
                id.to_owned()
            } else {
                sqlx::query_scalar("SELECT event_id FROM events WHERE session_id=? AND turn_id=? AND event_type IN ('turn.completed','turn.failed','turn.interrupted','turn.dispatch_failed') ORDER BY rowid LIMIT 1")
                    .bind(&event.session_id).bind(&turn.turn_id).fetch_one(&mut *tx).await?
            };
            return duplicate_without_effects(&mut tx, event, existing).await;
        }
        enrich_topology(
            &self.clients,
            &mut event,
            topology_binding_id,
            topology_evidence,
            &turns,
        );
        if event.event_type == EventType::SessionTitleUpdated
            && let Some(session) = sessions.first()
            && !title_update_applies(session, &event)
        {
            let event_id = event.event_id.clone();
            return duplicate_without_effects(&mut tx, event, event_id).await;
        }
        // A Session terminal event can interrupt the active Turn without naming it.
        let active_turn_id = turns
            .iter()
            .find(|turn| turn.state.is_active())
            .map(|turn| turn.turn_id.clone());
        let mut projection = ProjectionState::with_existing(sessions, turns)
            .with_execution_lifetime(lifecycle.execution_lifetime);
        let mut prior_turns: HashMap<_, _> = active_turn_id
            .iter()
            .chain(&event.turn_id)
            .map(|id| (id.clone(), projection.turn(id).cloned()))
            .collect();
        let interaction_history =
            SqliteEventRepository::interaction_history_in_tx(&mut tx, &event.session_id)
                .await?
                .into_iter()
                .map(event_from_row)
                .collect::<Result<Vec<_>>>()?;
        projection.restore_interaction_history(&interaction_history);
        projection.apply(&event)?;
        let runtime_event = self
            .clients
            .get(&event.client_type)
            .and_then(|client| client.events.as_ref())
            .map(|interpreter| interpreter.accompanying_runtime_event(&event))
            .transpose()?
            .flatten();
        if let Some(runtime_event) = &runtime_event {
            if let Some(id) = &runtime_event.turn_id {
                prior_turns
                    .entry(id.clone())
                    .or_insert_with(|| projection.turn(id).cloned());
            }
            projection.apply(runtime_event)?;
        }

        let changed_turns = prior_turns
            .into_iter()
            .filter_map(|(id, before)| {
                projection
                    .turn(&id)
                    .filter(|after| Some(*after) != before.as_ref())
            })
            .collect::<Vec<_>>();
        // A replacement must see any active Turn committed before its check.
        // Adapter callbacks can still commit unrelated facts during restart.
        let actor = changed_turns
            .iter()
            .any(|turn| turn.state.is_active())
            .then(|| self.scheduler.session(&event.session_id));
        let _turn_guard = if let Some(actor) = &actor {
            Some(actor.runtime_replacement.try_read().map_err(|_| {
                Error::StateConflict(format!(
                    "session {} runtime is being replaced",
                    event.session_id
                ))
            })?)
        } else {
            None
        };

        project_runtime_in_tx(&mut tx, &event).await?;
        insert_event_in_tx(&mut tx, &event).await?;

        if let Some(runtime_event) = &runtime_event {
            project_runtime_in_tx(&mut tx, runtime_event).await?;
            insert_event_in_tx(&mut tx, runtime_event).await?;
        }

        let state_version =
            SqliteEventRepository::session_event_count_in_tx(&mut tx, &event.session_id).await?;

        persist_projections_in_tx(&mut tx, &projection, changed_turns, state_version).await?;
        super::persistence::project_failure_in_tx(&mut tx, &event).await?;
        if event.event_type == EventType::SessionCreated {
            let token = match &condition {
                Some(CommitCondition::NativeSessionUnbound(token)) => token.as_deref(),
                _ => None,
            };
            let environment = runtime_environment.unwrap_or_else(|| serde_json::json!({}));
            sqlx::query("UPDATE sessions SET application_id=?, application_ref=?, runtime_environment=json_remove(?, '$.PONTIA_SESSION_TOKEN'), session_token=coalesce(?,session_token) WHERE session_id=?")
                .bind(event.payload.pointer("/ownership/application_id").and_then(serde_json::Value::as_str))
                .bind(event.payload.pointer("/ownership/reference").and_then(serde_json::Value::as_str))
                .bind(environment.to_string()).bind(token)
                .bind(&event.session_id).execute(&mut *tx).await?;
            if let Some(directory) = event.payload["workspace"].as_str() {
                sqlx::query(
                    "UPDATE sessions SET workspace_ref=?, workspace_id=? WHERE session_id=?",
                )
                .bind(directory)
                .bind(event.payload["workspace_id"].as_str())
                .bind(&event.session_id)
                .execute(&mut *tx)
                .await?;
            }
        }

        if let Some(binding) = initial_agent_binding {
            crate::sessions::upsert_agent_binding_in_tx(&mut tx, binding).await?;
        }

        crate::sessions::register_agent_binding_for_ready_event_in_tx(&mut tx, &event).await?;

        let max_position = sqlx::query_scalar("SELECT MAX(position) FROM domain_event_positions")
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;

        let mut events = vec![event.clone()];
        if let Some(runtime_event) = runtime_event {
            events.push(runtime_event);
        }
        Ok(CommitOutcome::Committed {
            max_position,
            events,
            result: EventIngestResult {
                accepted: true,
                duplicate: false,
                event_id: event.event_id,
                session_id: event.session_id,
                turn_id: event.turn_id,
                state_version,
            },
        })
    }

    async fn existing_event_state_version(
        &self,
        event_id: &str,
        session_id: &str,
    ) -> Result<Option<i64>> {
        SqliteEventRepository::new(self.pool.clone())
            .existing_event_state_version(event_id, session_id)
            .await
    }
}

async fn project_runtime_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    event: &DomainEvent,
) -> Result<()> {
    let state = match event.event_type {
        EventType::RuntimeStarting => "starting",
        EventType::RuntimeReady => "running",
        EventType::RuntimeExited => "exited",
        _ => return Ok(()),
    };
    let runtime_id = event.payload["runtime_id"]
        .as_str()
        .expect("runtime event shape was validated");
    let role = event.payload["role"]
        .as_str()
        .expect("runtime event shape was validated");
    if matches!(
        event.event_type,
        EventType::RuntimeStarting | EventType::RuntimeReady
    ) {
        sqlx::query("INSERT INTO session_runtimes(runtime_id, session_id, role, state, created_at) VALUES (?, ?, ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) ON CONFLICT(runtime_id) DO NOTHING")
            .bind(runtime_id)
            .bind(&event.session_id)
            .bind(role)
            .bind(state)
            .execute(&mut **tx)
            .await?;
    }
    if event.event_type == EventType::RuntimeStarting {
        sqlx::query(
            r#"UPDATE session_runtimes
               SET start_command = COALESCE(?, start_command),
                   tmux_socket_path = COALESCE(?, tmux_socket_path),
                   tmux_pane_id = COALESCE(?, tmux_pane_id),
                   process_fingerprint = ?
               WHERE runtime_id = ? AND session_id = ? AND role = ?"#,
        )
        .bind(event.payload["start_command"].as_str())
        .bind(event.payload["tmux_socket_path"].as_str())
        .bind(event.payload["tmux_pane_id"].as_str())
        .bind(event.payload["process_fingerprint"].as_str())
        .bind(runtime_id)
        .bind(&event.session_id)
        .bind(role)
        .execute(&mut **tx)
        .await?;
    }
    let allowed_prior_states = match event.event_type {
        EventType::RuntimeReady => " AND state IN ('starting', 'running')",
        EventType::RuntimeStarting | EventType::RuntimeExited => "",
        _ => unreachable!(),
    };
    let updated = sqlx::query(&format!(
        "UPDATE session_runtimes SET state = ? WHERE runtime_id = ? AND session_id = ? AND role = ?{allowed_prior_states}"
    ))
    .bind(state)
    .bind(runtime_id)
    .bind(&event.session_id)
    .bind(role)
    .execute(&mut **tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(Error::StateConflict(
            "Runtime lifecycle target is missing".into(),
        ));
    }
    Ok(())
}

pub(super) fn normalize_failure(kind: EventType, payload: &mut serde_json::Value) -> Result<()> {
    if let Some(failure) = pontia_core::domain::FailureInfo::from_event(kind, payload)? {
        payload["failure"] = serde_json::to_value(failure)?;
    }
    Ok(())
}

pub(super) async fn duplicate_report(
    connection: &mut sqlx::SqliteConnection,
    event: &DomainEvent,
    reported_turn_id: Option<&str>,
) -> Result<Option<EventIngestResult>> {
    let Some(report_key) = event.report_key.as_deref() else {
        return Ok(None);
    };
    let existing: Option<(String, Option<String>, String, i64)> = sqlx::query_as(
        "SELECT e.event_id, e.turn_id, e.payload,
                (SELECT COUNT(*) FROM events WHERE session_id=e.session_id AND rowid <=
                    COALESCE((SELECT rowid FROM events WHERE rowid=e.rowid+1
                              AND json_extract(payload,'$.session_event_id')=e.event_id
                              AND event_type LIKE 'runtime.%'), e.rowid))
         FROM events e WHERE e.session_id=? AND e.event_type=? AND e.report_key=?",
    )
    .bind(&event.session_id)
    .bind(event.event_type.to_string())
    .bind(report_key)
    .fetch_optional(connection)
    .await?;
    let Some((event_id, turn_id, payload, state_version)) = existing else {
        return Ok(None);
    };
    let mut existing_payload: serde_json::Value = serde_json::from_str(&payload)?;
    normalize_failure(event.event_type, &mut existing_payload)?;
    if existing_payload != event.payload
        || ((event.event_type != EventType::TurnStarted || reported_turn_id.is_some())
            && turn_id.as_deref() != reported_turn_id)
    {
        return Err(Error::StateConflict(format!(
            "report_key {report_key} was already committed with different fact content"
        )));
    }
    Ok(Some(EventIngestResult {
        accepted: true,
        duplicate: true,
        event_id,
        session_id: event.session_id.clone(),
        turn_id,
        state_version,
    }))
}

async fn duplicate_without_effects(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    event: DomainEvent,
    event_id: String,
) -> Result<CommitOutcome> {
    let state_version =
        SqliteEventRepository::session_event_count_in_tx(tx, &event.session_id).await?;
    Ok(CommitOutcome::Duplicate {
        result: EventIngestResult {
            accepted: true,
            duplicate: true,
            event_id,
            session_id: event.session_id,
            turn_id: event.turn_id,
            state_version,
        },
    })
}
