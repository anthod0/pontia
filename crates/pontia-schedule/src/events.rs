use crate::{APPLICATION_ID, RESULTS_SUBSCRIBER_ID, RunReference, ScheduleService};
use pontia_agent_control::{
    DurableSubscription, EventScope, PositionedEvent, SubscriptionConfig, TurnTimelineService,
    TurnTimelineServiceError,
};
use pontia_core::{
    Error, Result,
    delivery::{DeliveryOutcome, TargetDispatcher},
    domain::{EventType, FailureInfo},
};
use std::sync::{Arc, Mutex};

const MAX_RETRIES: u8 = 8;

impl ScheduleService {
    pub async fn register_events(
        &self,
        dispatcher: impl TargetDispatcher,
    ) -> Result<DurableSubscription> {
        let handler = Arc::new(ResultHandler {
            service: self.clone(),
            dispatcher,
            retries: Default::default(),
        });
        let mut config = SubscriptionConfig::new(RESULTS_SUBSCRIBER_ID);
        config.scope = EventScope::Application(APPLICATION_ID.into());
        config.event_types = [
            EventType::SessionExited,
            EventType::SessionError,
            EventType::TurnFailed,
            EventType::TurnDispatchFailed,
        ]
        .map(|e| e.to_string())
        .into();
        self.control
            .events()
            .register_durable(config, move |event| {
                let handler = handler.clone();
                async move { handler.handle(event).await }
            })
            .await
    }
}

struct ResultHandler<D> {
    service: ScheduleService,
    dispatcher: D,
    // DurableSubscription serializes deliveries, so only its current event needs a counter.
    retries: Mutex<(String, u8)>,
}

impl<D: TargetDispatcher> ResultHandler<D> {
    async fn handle(&self, event: PositionedEvent) -> Result<()> {
        let Ok(reference) =
            RunReference::decode(event.application_ref.as_deref().unwrap_or_default())
        else {
            tracing::warn!(event_id=%event.event_id, "Invalid schedule event reference");
            return Ok(());
        };
        let _lock = self.service.runtime.lock(reference.schedule_id()).await;
        let schedule = match self.service.repository.get(reference.schedule_id()).await {
            Err(Error::NotFound(_)) => return Ok(()),
            row => row?,
        };
        let run = self
            .service
            .repository
            .record_run(&reference, &event.session_id)
            .await?;
        if run.session_id.as_deref() != Some(&event.session_id) {
            return Ok(());
        }
        if let Some(failure) = FailureInfo::from_event(
            event.event_type.parse()?,
            &serde_json::from_str(&event.payload)?,
        )? {
            return self
                .deliver(&event, &run.run_id, &schedule, &failure.summary)
                .await;
        }
        let queries = self.service.control.queries();
        if queries
            .session_outcome(&event.session_id)
            .await?
            .is_some_and(|s| s.failure.is_some())
        {
            // The preceding Session failure already delivered its diagnostic.
            return Ok(());
        }
        let turns = queries.list_turns(&event.session_id).await?;
        let Some(last) = turns.last().filter(|turn| turn.state == "completed") else {
            // A normal exit follows the failed Turn that already delivered its diagnostic.
            if turns
                .last()
                .is_some_and(|turn| turn.state == "failed" && turn.failure.is_some())
            {
                return Ok(());
            }
            tracing::info!(run_id=%run.run_id, "Schedule session exited without a completed final turn");
            return self
                .deliver(
                    &event,
                    &run.run_id,
                    &schedule,
                    "Schedule Session exited without a completed final turn.",
                )
                .await;
        };
        let reply = TurnTimelineService::new(self.service.control.event_ingest_service())
            .final_assistant_reply(&event.session_id, &last.turn_id)
            .await;
        use TurnTimelineServiceError as Timeline;
        let reply = match reply {
            Ok(reply) => reply,
            Err(Timeline::Inner(error)) => return Err(error),
            Err(
                error @ (Timeline::Pending(_)
                | Timeline::SourceUnavailable
                | Timeline::TurnUnavailable { .. }
                | Timeline::NativeAssociationUnavailable { .. }),
            ) => {
                return self.retry(
                    &event,
                    &run.run_id,
                    format!("Schedule history unavailable: {error:?}"),
                );
            }
            Err(error) => {
                tracing::warn!(run_id=%run.run_id, ?error, "Cannot read schedule result");
                return Ok(());
            }
        };
        let Some(reply) = reply.as_deref() else {
            tracing::info!(run_id=%run.run_id, session=%event.session_id, turn=%last.turn_id, "Schedule result is empty");
            return Ok(());
        };
        self.deliver(&event, &run.run_id, &schedule, reply).await
    }

    async fn deliver(
        &self,
        event: &PositionedEvent,
        run_id: &str,
        schedule: &crate::ScheduleRow,
        reply: &str,
    ) -> Result<()> {
        let input = format!(
            "Source: Schedule\nSchedule: {}\n\n{reply}",
            schedule.schedule_id
        );
        let target = schedule.delivery_target();
        match self.dispatcher.dispatch(&target, &input).await {
            DeliveryOutcome::Delivered => Ok(()),
            DeliveryOutcome::RetryableFailure => self.retry(
                event,
                run_id,
                format!("Schedule delivery temporarily failed for {target:?}"),
            ),
            outcome @ (DeliveryOutcome::PermanentFailure | DeliveryOutcome::Uncertain) => {
                tracing::warn!(%run_id, ?outcome, ?target, "Schedule result delivery ended");
                Ok(())
            }
        }
    }

    fn retry(&self, event: &PositionedEvent, run_id: &str, reason: String) -> Result<()> {
        let mut retries = self.retries.lock().unwrap();
        if retries.0 != event.event_id {
            *retries = (event.event_id.clone(), 0);
        }
        if retries.1 == MAX_RETRIES {
            tracing::error!(event_id=%event.event_id, %run_id, %reason, "Schedule result retry limit reached");
            return Ok(());
        }
        retries.1 += 1;
        Err(Error::Unavailable(reason))
    }
}
