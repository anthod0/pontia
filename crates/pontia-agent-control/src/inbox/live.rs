use super::*;
use crate::{
    InputPayload,
    inbox::{SessionActor, SessionPhase},
};

#[derive(Debug, Clone, Copy, Default, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SendMode {
    #[default]
    Immediate,
    Queue,
    Interrupt,
    SafeInterrupt,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SendOutcome {
    Delivered,
    Queued {
        message_id: String,
        #[serde(default, skip_serializing_if = "is_false")]
        interrupting: bool,
    },
}

fn is_false(value: &bool) -> bool {
    !*value
}

enum ImmediateSendError {
    Control(Error),
    Delivery(crate::DeliveryError),
}

impl ImmediateSendError {
    fn into_delivery(self) -> crate::DeliveryError {
        match self {
            Self::Control(Error::Domain(message)) => crate::DeliveryError::StateChanged(message),
            Self::Control(error) => error.into(),
            Self::Delivery(error) => error,
        }
    }
}

fn immediate_result<T>(
    result: crate::control::ControlResult<T>,
) -> std::result::Result<T, ImmediateSendError> {
    match result {
        crate::control::ControlResult::Accepted(value)
        | crate::control::ControlResult::Sent(value) => Ok(value),
        crate::control::ControlResult::Rejected(error) => Err(ImmediateSendError::Control(error)),
        crate::control::ControlResult::Unknown(message) => Err(ImmediateSendError::Delivery(
            crate::DeliveryError::Uncertain(message),
        )),
        crate::control::ControlResult::Unsupported(message) => Err(ImmediateSendError::Delivery(
            crate::DeliveryError::Unsupported(message),
        )),
    }
}

impl InboxCommandService {
    pub async fn steer_active(
        &self,
        session_id: &str,
        mut input: InputPayload,
    ) -> std::result::Result<SendOutcome, crate::DeliveryError> {
        use crate::DeliveryError;
        if input.text.trim().is_empty() {
            return Err(DeliveryError::Rejected("input must not be blank".into()));
        }
        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        let inactive =
            || DeliveryError::StateChanged(format!("session {session_id} is not executing a turn"));
        let session = self
            .queries
            .get_session_control(session_id)
            .await?
            .filter(|s| matches!(s.state.as_str(), "busy" | "waiting_for_interaction"))
            .ok_or_else(inactive)?;
        let turn = SqliteTurnRepository::new(self.pool.clone())
            .active_turn(session_id)
            .await?
            .ok_or_else(inactive)?;
        if session.capabilities.steer {
            let result = self
                .turns
                .submit_steer(session_id, input.clone(), &turn.turn_id, None)
                .await
                .map_err(DeliveryError::from)
                .and_then(|(_, result)| result.into_delivery_result());
            match result {
                Ok(_) => return Ok(SendOutcome::Delivered),
                Err(DeliveryError::Unsupported(_)) => {}
                Err(error) => return Err(error),
            }
        }
        let message_id = new_message_id().to_string();
        // Track the accepted dispatch even when the client reports its Turn later.
        if let Some(metadata) = input.metadata.as_object_mut() {
            metadata
                .entry("correlation_id")
                .or_insert_with(|| json!(message_id));
        }
        self.queue_input_locked(&message_id, session_id, &input)
            .await?;
        self.notify_available(session_id);
        Ok(SendOutcome::Queued {
            message_id,
            interrupting: false,
        })
    }

    pub async fn has_unsettled_input_after(
        &self,
        session_id: &str,
        terminal_event_id: &str,
    ) -> Result<bool> {
        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        if self
            .queries
            .session_snapshot(session_id)
            .await?
            .is_some_and(|snapshot| snapshot.has_unsettled_input)
        {
            return Ok(true);
        }
        // The Inbox row is removed on acceptance. A terminal fact covers the
        // dispatch only when it is newer than the pre-dispatch event position.
        Ok(sqlx::query_scalar("SELECT EXISTS(
            SELECT 1 FROM events WHERE session_id=? AND event_type='inbox.message_dispatched'
              AND payload ->> '$.after_position' >= (SELECT position FROM domain_event_positions WHERE event_id=?)
        )").bind(session_id).bind(terminal_event_id).fetch_one(&self.pool).await?)
    }

    pub async fn send(
        &self,
        session_id: &str,
        input: InputPayload,
        mode: SendMode,
    ) -> std::result::Result<SendOutcome, crate::DeliveryError> {
        if input.text.trim().is_empty() {
            return Err(crate::DeliveryError::StateChanged(
                "input must not be blank".into(),
            ));
        }
        let actor = self.scheduler.session(session_id);
        let _guard = actor.lock().await;
        if mode == SendMode::Queue {
            return self
                .queue_or_deliver_locked(session_id, input, &actor, InboxPriority::Normal)
                .await;
        }
        let session = self
            .queries
            .get_session_control(session_id)
            .await
            .map_err(crate::DeliveryError::from)?
            .ok_or_else(|| {
                crate::DeliveryError::StateChanged(format!("session {session_id} not found"))
            })?;
        let busy = matches!(session.state.as_str(), "busy" | "waiting_for_interaction");
        if matches!(mode, SendMode::Interrupt | SendMode::SafeInterrupt) {
            if !busy
                && SqliteTurnRepository::new(self.pool.clone())
                    .active_turn(session_id)
                    .await?
                    .is_none()
            {
                return self
                    .send_idle_after_interrupt_locked(session_id, input, &actor, mode)
                    .await;
            }
            if mode == SendMode::Interrupt || session.capabilities.interrupt {
                return self
                    .interrupt_input_locked(session_id, input, &actor, mode)
                    .await;
            }
        }
        // SafeInterrupt falls back to Immediate when the client cannot interrupt.
        if busy && !session.capabilities.steer {
            self.queue_or_deliver_locked(session_id, input, &actor, InboxPriority::Normal)
                .await
        } else {
            match self
                .deliver_immediate_locked(session_id, input.clone(), &actor)
                .await
            {
                Err(ImmediateSendError::Delivery(crate::DeliveryError::Unsupported(_))) if busy => {
                    self.queue_or_deliver_locked(session_id, input, &actor, InboxPriority::Normal)
                        .await
                }
                result => result.map_err(ImmediateSendError::into_delivery),
            }
        }
    }

    async fn deliver_immediate_locked(
        &self,
        session_id: &str,
        input: InputPayload,
        actor: &SessionActor,
    ) -> std::result::Result<SendOutcome, ImmediateSendError> {
        let session = self
            .queries
            .get_session_control(session_id)
            .await
            .map_err(ImmediateSendError::Control)?
            .ok_or_else(|| {
                ImmediateSendError::Delivery(crate::DeliveryError::StateChanged(format!(
                    "session {session_id} not found"
                )))
            })?;
        let active = SqliteTurnRepository::new(self.pool.clone())
            .active_turn(session_id)
            .await
            .map_err(ImmediateSendError::Control)?;
        if let Some(turn) = active {
            actor.set_phase(SessionPhase::Busy);
            if !session.capabilities.steer {
                return Err(ImmediateSendError::Delivery(
                    crate::DeliveryError::Unsupported(format!(
                        "session {session_id} runtime does not support steer"
                    )),
                ));
            }
            let delivery = self
                .turns
                .submit_steer(session_id, input.clone(), &turn.turn_id, None)
                .await
                .map_err(ImmediateSendError::Control)?;
            let delivery = immediate_result(delivery.1);
            match delivery {
                Ok(_) => return Ok(SendOutcome::Delivered),
                Err(ImmediateSendError::Control(Error::StateConflict(_)))
                | Err(ImmediateSendError::Control(Error::Conflict { .. }))
                | Err(ImmediateSendError::Delivery(crate::DeliveryError::StateChanged(_))) => {
                    let current = SqliteTurnRepository::new(self.pool.clone())
                        .active_turn(session_id)
                        .await
                        .map_err(ImmediateSendError::Control)?;
                    let session = self
                        .queries
                        .get_session_control(session_id)
                        .await
                        .map_err(ImmediateSendError::Control)?
                        .ok_or_else(|| {
                            ImmediateSendError::Delivery(crate::DeliveryError::StateChanged(
                                format!("session {session_id} not found"),
                            ))
                        })?;
                    if current.is_some()
                        || !matches!(session.state.as_str(), "idle" | "interrupted")
                    {
                        return Err(ImmediateSendError::Delivery(
                            crate::DeliveryError::StateChanged(
                                "session is no longer ready for immediate delivery".into(),
                            ),
                        ));
                    }
                }
                Err(error) => return Err(error),
            }
        } else if matches!(session.state.as_str(), "busy" | "waiting_for_interaction") {
            actor.set_phase(SessionPhase::Busy);
            return Err(ImmediateSendError::Delivery(
                crate::DeliveryError::StateChanged(format!(
                    "session {session_id} is busy without an active turn"
                )),
            ));
        }

        actor.set_phase(SessionPhase::StartingTurn);
        let delivery = match self
            .turns
            .submit_start_turn(
                session_id,
                input.clone(),
                input.metadata.clone(),
                None,
                None,
            )
            .await
        {
            Ok(delivery) => delivery,
            Err(error) => {
                actor.cancel_start();
                return Err(ImmediateSendError::Control(error));
            }
        };
        let delivery = immediate_result(delivery.1);
        match delivery {
            Ok(_) => {
                actor.finish_start();
                Ok(SendOutcome::Delivered)
            }
            Err(error) => {
                actor.cancel_start();
                Err(error)
            }
        }
    }

    async fn queue_or_deliver_locked(
        &self,
        session_id: &str,
        input: InputPayload,
        actor: &SessionActor,
        priority: InboxPriority,
    ) -> std::result::Result<SendOutcome, crate::DeliveryError> {
        let repository = SqliteInboxRepository::new(self.pool.clone());
        let force_queue = input.force_queue;
        if !input.force_queue
            && !repository
                .has_pending_input(session_id)
                .await
                .map_err(crate::DeliveryError::from)?
        {
            let session = self
                .queries
                .get_session_control(session_id)
                .await
                .map_err(crate::DeliveryError::from)?
                .ok_or_else(|| {
                    crate::DeliveryError::StateChanged(format!("session {session_id} not found"))
                })?;
            let adapter = self
                .clients
                .for_client(&session.client_type)
                .map_err(crate::DeliveryError::from)?;
            let active = SqliteTurnRepository::new(self.pool.clone())
                .active_turn(session_id)
                .await
                .map_err(crate::DeliveryError::from)?;
            let can_start = active.is_none()
                && (matches!(session.state.as_str(), "idle" | "interrupted")
                    || (matches!(session.state.as_str(), "created" | "starting")
                        && adapter.prepares_on_input()));
            if can_start
                && adapter
                    .input_available(session_id)
                    .await
                    .map_err(crate::DeliveryError::from)?
            {
                actor.set_phase(SessionPhase::StartingTurn);
                let (_, result) = match self
                    .turns
                    .submit_start_turn(
                        session_id,
                        input.clone(),
                        input.metadata.clone(),
                        None,
                        None,
                    )
                    .await
                {
                    Ok(delivery) => delivery,
                    Err(error) => {
                        actor.cancel_start();
                        return Err(crate::DeliveryError::from(error));
                    }
                };
                match result.into_delivery_result() {
                    Ok(_) => {
                        actor.finish_start();
                        return Ok(SendOutcome::Delivered);
                    }
                    Err(error @ crate::DeliveryError::Uncertain(_)) => return Err(error),
                    Err(
                        error @ (crate::DeliveryError::Unsupported(_)
                        | crate::DeliveryError::Rejected(_)),
                    ) => {
                        actor.cancel_start();
                        return Err(error);
                    }
                    // Some callers recover an unavailable Session themselves.
                    Err(error @ crate::DeliveryError::Offline(_))
                        if input.metadata["queue_on_unavailable"] == false =>
                    {
                        actor.cancel_start();
                        return Err(error);
                    }
                    Err(
                        crate::DeliveryError::Offline(_) | crate::DeliveryError::StateChanged(_),
                    ) => {
                        actor.cancel_start();
                    }
                }
            }
        }
        let message_id = new_message_id().to_string();
        self.enqueue_locked(&message_id, session_id, &input, priority)
            .await?;
        if force_queue {
            self.drain_inbox_locked(session_id, actor)
                .await
                .map_err(crate::DeliveryError::from)?;
        }
        self.notify_available(session_id);
        if repository
            .get_message(session_id, &message_id)
            .await
            .map_err(crate::DeliveryError::from)?
            .is_some()
        {
            Ok(SendOutcome::Queued {
                message_id,
                interrupting: false,
            })
        } else {
            Ok(SendOutcome::Delivered)
        }
    }

    async fn send_idle_after_interrupt_locked(
        &self,
        session_id: &str,
        input: InputPayload,
        actor: &SessionActor,
        mode: SendMode,
    ) -> std::result::Result<SendOutcome, crate::DeliveryError> {
        if mode == SendMode::SafeInterrupt {
            self.queue_or_deliver_locked(session_id, input, actor, InboxPriority::Normal)
                .await
        } else {
            self.deliver_immediate_locked(session_id, input, actor)
                .await
                .map_err(ImmediateSendError::into_delivery)
        }
    }

    async fn interrupt_input_locked(
        &self,
        session_id: &str,
        input: InputPayload,
        actor: &SessionActor,
        mode: SendMode,
    ) -> std::result::Result<SendOutcome, crate::DeliveryError> {
        let interrupt_mode = if mode == SendMode::SafeInterrupt {
            crate::InterruptMode::Safe
        } else {
            actor.set_phase(SessionPhase::Interrupting);
            crate::InterruptMode::Force
        };
        match self
            .turns
            .interrupt_current_turn_locked(session_id, actor, interrupt_mode)
            .await
        {
            Ok(_) if mode == SendMode::SafeInterrupt => {
                let message_id = new_message_id().to_string();
                self.enqueue_locked(&message_id, session_id, &input, InboxPriority::Interrupt)
                    .await?;
                self.notify_available(session_id);
                Ok(SendOutcome::Queued {
                    message_id,
                    interrupting: true,
                })
            }
            Ok(_) => {
                self.queue_or_deliver_locked(session_id, input, actor, InboxPriority::Interrupt)
                    .await
            }
            Err(error) => match crate::DeliveryError::from(error) {
                crate::DeliveryError::StateChanged(_) => {
                    let active = SqliteTurnRepository::new(self.pool.clone())
                        .active_turn(session_id)
                        .await
                        .map_err(crate::DeliveryError::from)?;
                    let session = self
                        .queries
                        .get_session_control(session_id)
                        .await
                        .map_err(crate::DeliveryError::from)?
                        .ok_or_else(|| {
                            crate::DeliveryError::StateChanged(format!(
                                "session {session_id} not found"
                            ))
                        })?;
                    if active.is_some() || !matches!(session.state.as_str(), "idle" | "interrupted")
                    {
                        return Err(crate::DeliveryError::StateChanged(
                            "session is not idle after interrupt state changed".into(),
                        ));
                    }
                    self.send_idle_after_interrupt_locked(session_id, input, actor, mode)
                        .await
                }
                error => Err(error),
            },
        }
    }
}
