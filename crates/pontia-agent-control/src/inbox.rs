mod live;
pub use live::{SendMode, SendOutcome};
mod scheduling;
pub(crate) use scheduling::{InboxScheduler, SessionActor, SessionPhase};

use pontia_core::{
    error::{Error, Result},
    ids::new_message_id,
};
use pontia_storage_sqlite::models::inbox::InboxMessageRow;
use pontia_storage_sqlite::repositories::{
    inbox::{InboxPriority, SqliteInboxRepository},
    turns::SqliteTurnRepository,
};
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::{
    ControlQueryService, InputPayload, QueuedMessageView, TurnCommandService,
    views::inbox::row_to_view,
};

#[derive(Clone)]
pub struct InboxCommandService {
    pool: SqlitePool,
    queries: ControlQueryService,
    clients: crate::clients::ClientExecutionService,
    turns: TurnCommandService,
    events: crate::AgentEventBroker,
    pub(crate) scheduler: InboxScheduler,
}

impl InboxCommandService {
    pub(crate) fn new(
        pool: SqlitePool,
        queries: ControlQueryService,
        clients: crate::clients::ClientExecutionService,
        turns: TurnCommandService,
        scheduler: InboxScheduler,
        events: crate::AgentEventBroker,
    ) -> Self {
        Self {
            pool,
            queries,
            clients,
            turns,
            scheduler,
            events,
        }
    }

    pub(crate) fn queue_changed(&self, session_id: &str) {
        self.events
            .session_state_changed(session_id, crate::SessionStateScope::Queue);
    }

    /// Atomically enqueue a notification only while its Session can still receive input.
    pub async fn enqueue_if_live(&self, session_id: &str, input: &str) -> Result<bool> {
        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        let inserted = sqlx::query(
            "INSERT INTO inbox_messages (message_id, session_id, input_summary)
             SELECT ?, session_id, ? FROM sessions WHERE session_id=? AND state NOT IN ('exited','error')",
        )
        .bind(new_message_id().to_string())
        .bind(input)
        .bind(session_id)
        .execute(&self.pool)
        .await?
        .rows_affected() == 1;
        if inserted {
            self.queue_changed(session_id);
            self.notify_available(session_id);
        }
        Ok(inserted)
    }

    /// Queue one continuation for the interrupted Turn, including across restarts.
    pub async fn continue_interrupted_turn(&self, session_id: &str, turn_id: &str) -> Result<bool> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let claimed = sqlx::query(
            "UPDATE turns SET continuation_queued=1
             WHERE turn_id=?1 AND session_id=?2 AND state='interrupted' AND continuation_queued=0
               AND EXISTS (SELECT 1 FROM sessions WHERE session_id=?2 AND state='interrupted')
               AND NOT EXISTS (SELECT 1 FROM turns WHERE session_id=?2 AND turn_id>?1)",
        )
        .bind(turn_id)
        .bind(session_id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1;
        if claimed {
            sqlx::query("INSERT INTO inbox_messages(message_id,session_id,input_summary) VALUES (?,?,'continue')")
                .bind(new_message_id().to_string()).bind(session_id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        if claimed {
            self.queue_changed(session_id);
            self.notify_available(session_id);
        }
        Ok(claimed)
    }

    pub(crate) async fn queue_input_locked(
        &self,
        message_id: &str,
        session_id: &str,
        input: &InputPayload,
    ) -> Result<()> {
        self.enqueue_locked(message_id, session_id, input, InboxPriority::Normal)
            .await
    }

    async fn enqueue_locked(
        &self,
        message_id: &str,
        session_id: &str,
        input: &InputPayload,
        priority: InboxPriority,
    ) -> Result<()> {
        let inbox_repository = SqliteInboxRepository::new(self.pool.clone());
        if input.text.trim().is_empty() {
            return Err(Error::Domain("message input must not be blank".to_string()));
        }

        let query = &self.queries;
        query
            .get_session_control(session_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("session {session_id} not found")))?;
        let metadata = serde_json::to_string(&input.metadata)?;

        let inserted = inbox_repository
            .enqueue(
                pontia_storage_sqlite::repositories::inbox::NewInboxMessage {
                    message_id,
                    session_id,
                    input: &input.text,
                    metadata: &metadata,
                    priority,
                },
            )
            .await?;
        if !inserted {
            return Err(Error::StateConflict(
                "message identity already exists".into(),
            ));
        }

        self.queue_changed(session_id);
        Ok(())
    }

    pub async fn list_messages(&self, session_id: &str) -> Result<Vec<QueuedMessageView>> {
        self.queries
            .get_session_control(session_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("session {session_id} not found")))?;
        let rows = SqliteInboxRepository::new(self.pool.clone())
            .list_messages(session_id)
            .await?;
        rows.into_iter().map(row_to_view).collect()
    }

    pub async fn get_message(
        &self,
        session_id: &str,
        message_id: &str,
    ) -> Result<Option<QueuedMessageView>> {
        let row = SqliteInboxRepository::new(self.pool.clone())
            .get_message(session_id, message_id)
            .await?;
        row.map(row_to_view).transpose()
    }

    pub async fn cancel_message(
        &self,
        session_id: &str,
        message_id: &str,
    ) -> Result<QueuedMessageView> {
        let query = &self.queries;
        query
            .get_session_control(session_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("session {session_id} not found")))?;

        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        let message = self
            .get_message(session_id, message_id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("queued message {message_id} not found")))?;
        SqliteInboxRepository::new(self.pool.clone())
            .remove(session_id, message_id)
            .await?;
        self.queue_changed(session_id);
        self.notify_available(session_id);
        Ok(message)
    }

    pub async fn drain_inbox(&self, session_id: &str) -> Result<()> {
        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        self.drain_inbox_locked(session_id, &actor).await
    }

    pub(crate) async fn drain_inbox_locked(
        &self,
        session_id: &str,
        actor: &scheduling::SessionActor,
    ) -> Result<()> {
        let query = &self.queries;
        let Some(session) = query.get_session_control(session_id).await? else {
            return Ok(());
        };
        let adapter = self.clients.for_client(&session.client_type)?;
        let active = SqliteTurnRepository::new(self.pool.clone())
            .active_turn(session_id)
            .await?;
        let inbox_repository = SqliteInboxRepository::new(self.pool.clone());
        let limit = match query.session_mode(session_id).await {
            Ok(pontia_core::SessionMode::Bot) => 16,
            // Sessions without a creation event have no recorded mode.
            Ok(_) | Err(Error::NotFound(_)) => 1,
            Err(error) => return Err(error),
        };
        let mut rows = inbox_repository.next_messages(session_id, limit).await?;
        let Some(row) = rows.first() else {
            return Ok(());
        };
        if !adapter.input_available(session_id).await? {
            return Ok(());
        }
        if matches!(session.state.as_str(), "exited" | "error") {
            return Ok(());
        }
        let prepared_turn_id = active
            .as_ref()
            .filter(|turn| turn.state == "queued")
            .map(|turn| turn.turn_id.as_str());
        if active.is_some() && prepared_turn_id.is_none() {
            return Ok(());
        }
        if actor.phase() != scheduling::SessionPhase::Idle {
            return Ok(());
        }
        if !matches!(session.state.as_str(), "idle" | "interrupted")
            && !(matches!(session.state.as_str(), "created" | "starting")
                && adapter.prepares_on_input())
        {
            return Ok(());
        }
        let mut metadata: Value = serde_json::from_str(&row.metadata)?;
        let input = batch_input(&mut rows, &session.client_type)?;
        let message_ids: Vec<_> = rows.into_iter().map(|row| row.message_id).collect();
        if !metadata.is_object() {
            metadata = json!({});
        }
        actor.set_phase(scheduling::SessionPhase::StartingTurn);
        let delivery = match self
            .turns
            .submit_start_turn(
                session_id,
                input.into(),
                metadata,
                &message_ids,
                prepared_turn_id,
            )
            .await
        {
            Ok((_, result)) => result.into_delivery_result(),
            Err(error) => {
                let error = crate::DeliveryError::from(error);
                if matches!(
                    &error,
                    crate::DeliveryError::Rejected(_)
                        | crate::DeliveryError::Unsupported(_)
                        | crate::DeliveryError::Uncertain(_)
                ) {
                    actor.cancel_start();
                    self.turns
                        .fail_dispatch(
                            session_id,
                            &session.client_type,
                            prepared_turn_id,
                            &message_ids,
                            json!({"failure": {"message": error.to_string()}}),
                        )
                        .await?;
                }
                Err(error)
            }
        };
        match delivery {
            Ok(_) => {
                actor.finish_start();
                inbox_repository
                    .remove_batch(session_id, &message_ids)
                    .await?;
                self.queue_changed(session_id);
                self.notify_available(session_id);
            }
            Err(crate::DeliveryError::Offline(_)) => {
                actor.cancel_start();
            }
            Err(crate::DeliveryError::StateChanged(_)) => {
                actor.cancel_start();
            }
            Err(error) => {
                actor.cancel_start();
                self.notify_available(session_id);
                return Err(error.into());
            }
        }
        Ok(())
    }
}

fn batch_input(rows: &mut Vec<InboxMessageRow>, client_type: &str) -> Result<String> {
    const MAX_BYTES: usize = 48 * 1024;
    const SEPARATOR: &str = "\n\n---\n\n";

    let mut size = 0;
    let mut count = 0;
    for row in rows.iter() {
        size += row.input_summary.len();
        if size > MAX_BYTES {
            break;
        }
        count += 1;
    }
    for n in (2..=count).rev() {
        let input = rows[..n]
            .iter()
            .enumerate()
            .map(|(i, row)| format!("[Message {}/{}]\n\n{}", i + 1, n, row.input_summary))
            .collect::<Vec<_>>()
            .join(SEPARATOR);
        // Leave room for the RPC envelope in Pi's 64 KiB submit frame.
        if input.len() <= MAX_BYTES
            && (client_type != "pi" || serde_json::to_vec(&input)?.len() <= 63 * 1024)
        {
            rows.truncate(n);
            return Ok(input);
        }
    }
    rows.truncate(1);
    Ok(std::mem::take(&mut rows[0].input_summary))
}

#[cfg(test)]
mod tests;
