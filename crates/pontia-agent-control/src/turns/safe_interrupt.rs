use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use pontia_core::{
    Result,
    domain::{DomainEvent, EventType},
};
use tokio::{
    sync::{
        Notify,
        broadcast::{self, error::RecvError},
    },
    time::{Instant, sleep_until},
};

use super::{InterruptMode, TurnCommandService};
use crate::{
    AgentEventBroker, LiveOutputItem, LiveOutputService, LiveOutputStreamEvent,
    LiveOutputSubscription, LiveOutputUpdate, LiveToolPhase, LiveToolStatus,
    client_contract::raw_transcripts::ManagedToolUseInput, context::ShutdownSignal,
    queries::SessionControlState,
};

const DEBOUNCE: Duration = Duration::from_millis(250);

#[derive(Clone)]
pub(crate) struct SafeInterruptCoordinator {
    output: LiveOutputService,
    events: AgentEventBroker,
    shutdown: ShutdownSignal,
    pending: Arc<Mutex<HashMap<String, Arc<PendingSafeInterrupt>>>>,
    timeout: Duration,
}

struct PendingSafeInterrupt {
    session_id: String,
    turn_id: String,
    deadline: Instant,
    cancelled: Notify,
}

fn running_tool(item: &LiveOutputItem) -> bool {
    let LiveOutputItem::ToolCall {
        status:
            Some(LiveToolStatus {
                phase: LiveToolPhase::Running,
                ..
            }),
        managed_tool_use,
        ..
    } = item
    else {
        return false;
    };
    !managed_tool_use
        .as_ref()
        .is_some_and(|tool| matches!(tool.input, ManagedToolUseInput::Plan { .. }))
}

impl SafeInterruptCoordinator {
    pub(crate) fn new(
        output: LiveOutputService,
        events: AgentEventBroker,
        shutdown: ShutdownSignal,
    ) -> Self {
        Self {
            output,
            events,
            shutdown,
            pending: Default::default(),
            timeout: Duration::from_secs(30),
        }
    }

    pub(super) fn cancel(&self, session_id: &str) {
        if let Some(old) = self.pending.lock().unwrap().remove(session_id) {
            old.cancelled.notify_one();
        }
    }

    // Called under the Session actor lock. Subscribe before checking the snapshot
    // so even a tool that ends before the task is scheduled wakes the waiter.
    pub(super) fn defer(
        &self,
        service: &TurnCommandService,
        session: &SessionControlState,
        turn_id: &str,
    ) -> bool {
        let id = &session.session_id;
        if session.state == "waiting_for_interaction" || !session.capabilities.stream_output {
            self.cancel(id);
            return false;
        }
        if self
            .pending
            .lock()
            .unwrap()
            .get(id)
            .is_some_and(|p| p.turn_id == turn_id)
        {
            return true;
        }
        self.cancel(id);
        let events = self.events.subscribe();
        let mut shutdown = self.shutdown.subscribe();
        let output = self.output.subscribe_session(id);
        if !output
            .initial_snapshot
            .as_ref()
            .is_some_and(|s| s.identity.turn_id == turn_id && s.items.iter().any(running_tool))
        {
            return false;
        }
        let request = Arc::new(PendingSafeInterrupt {
            session_id: id.clone(),
            turn_id: turn_id.into(),
            deadline: Instant::now() + self.timeout,
            cancelled: Notify::new(),
        });
        self.pending
            .lock()
            .unwrap()
            .insert(id.clone(), request.clone());
        let service = service.clone();
        tokio::spawn(async move {
            let session_id = &request.session_id;
            let turn_id = &request.turn_id;
            tokio::select! {
                biased;
                _ = request.cancelled.notified() => {},
                _ = shutdown.wait_for(|stop| *stop) => {},
                result = request.run(&service, output, events) => {
                    if let Err(error) = result {
                        tracing::warn!(session_id, turn_id, %error, "safe interrupt failed");
                    }
                }
            }
            let mut pending = service.safe.pending.lock().unwrap();
            if pending
                .get(session_id)
                .is_some_and(|p| Arc::ptr_eq(p, &request))
            {
                pending.remove(session_id);
            }
        });
        true
    }
}

impl PendingSafeInterrupt {
    fn terminal(&self, event: &DomainEvent) -> bool {
        event.session_id == self.session_id
            && match event.event_type {
                EventType::SessionExited | EventType::SessionError => true,
                EventType::TurnCompleted
                | EventType::TurnDispatchFailed
                | EventType::TurnFailed
                | EventType::TurnInterrupted => event.turn_id.as_ref() == Some(&self.turn_id),
                _ => false,
            }
    }

    fn busy(&self, service: &TurnCommandService) -> bool {
        service
            .safe
            .output
            .snapshot(&self.session_id, &self.turn_id)
            .is_some_and(|s| s.items.iter().any(running_tool))
    }

    async fn run(
        &self,
        service: &TurnCommandService,
        mut output: LiveOutputSubscription,
        mut events: broadcast::Receiver<DomainEvent>,
    ) -> Result<()> {
        let session_id = &self.session_id;
        let turn_id = &self.turn_id;
        let actor = service.scheduler.session(session_id);
        let mut debounce = None;
        let mut items = output.initial_snapshot.take().unwrap().items;
        loop {
            let wake = debounce.unwrap_or(self.deadline).min(self.deadline);
            let guard = tokio::select! {
                guard = async {
                    if wake > Instant::now() {
                        sleep_until(wake).await;
                    }
                    actor.lock().await
                } => Some(guard),
                event = events.recv() => match event {
                    Ok(event) if self.terminal(&event) => return Ok(()),
                    Ok(_) => continue,
                    Err(RecvError::Closed) => return Ok(()),
                    Err(RecvError::Lagged(_)) => None,
                },
                event = output.recv() => match event {
                    Ok(event) => {
                        self.observe(event, &mut items, &mut debounce)?;
                        continue;
                    }
                    Err(RecvError::Closed) => return Ok(()),
                    Err(RecvError::Lagged(_)) => None,
                }
            };
            let Some(_guard) = guard else {
                // Resubscribe atomically with the snapshot so already applied
                // updates in the lagged receiver cannot be replayed twice.
                if !service
                    .queries
                    .active_turn(session_id)
                    .await?
                    .is_some_and(|t| t.turn_id == *turn_id)
                {
                    return Ok(());
                }
                output = service.safe.output.subscribe_session(session_id);
                items = output
                    .initial_snapshot
                    .take()
                    .filter(|s| s.identity.turn_id == *turn_id)
                    .map(|s| s.items)
                    .unwrap_or_default();
                debounce = (!items.iter().any(running_tool)).then(|| Instant::now() + DEBOUNCE);
                continue;
            };
            let position = actor.phase_position();
            let (session, turn, target) = service
                .validate_interrupt(session_id, turn_id, None)
                .await?;
            let mode = if Instant::now() >= self.deadline {
                tracing::warn!(
                    session_id,
                    turn_id,
                    "safe interrupt timed out, forcing interrupt"
                );
                InterruptMode::Force
            } else if self.busy(service) {
                debounce = None;
                continue;
            } else {
                InterruptMode::Safe
            };
            actor.set_phase_if_unchanged(position, crate::inbox::SessionPhase::Interrupting);
            service
                .interrupt_validated(&session, &turn, target, mode)
                .await?;
            return Ok(());
        }
    }

    // Replay tool transitions in order. Reading only the latest snapshot here
    // could miss a short tool that started and ended during the debounce.
    fn observe(
        &self,
        event: LiveOutputStreamEvent,
        items: &mut Vec<LiveOutputItem>,
        debounce: &mut Option<Instant>,
    ) -> Result<()> {
        let identity = match &event {
            LiveOutputStreamEvent::Snapshot { snapshot } => &snapshot.identity,
            LiveOutputStreamEvent::Updates { identity, .. }
            | LiveOutputStreamEvent::Closed { identity, .. } => identity,
        };
        if identity.session_id != self.session_id || identity.turn_id != self.turn_id {
            return Ok(());
        }
        let mut resumed = false;
        match event {
            LiveOutputStreamEvent::Snapshot { snapshot } => *items = snapshot.items,
            LiveOutputStreamEvent::Closed { .. } => items.clear(),
            LiveOutputStreamEvent::Updates { updates, .. } => {
                for update in updates {
                    match update {
                        LiveOutputUpdate::ToolCall { .. }
                        | LiveOutputUpdate::ToolStatusUpdated { .. } => {
                            crate::live_output::apply_update(items, update)?;
                            if items.iter().any(running_tool) {
                                *debounce = None;
                                resumed = false;
                            }
                        }
                        LiveOutputUpdate::AssistantTextDelta { .. }
                        | LiveOutputUpdate::ReasoningDelta { .. } => {
                            resumed = !items.iter().any(running_tool)
                        }
                        _ => {}
                    }
                }
            }
        }
        if items.iter().any(running_tool) {
            *debounce = None;
        } else if resumed {
            *debounce = Some(Instant::now());
        } else {
            debounce.get_or_insert_with(|| Instant::now() + DEBOUNCE);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
