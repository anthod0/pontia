use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;

use crate::{error::Error, time::utc_now};

use super::TurnTopology;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventSource {
    ExternalApi,
    RuntimeManager,
    AgentAdapter,
    AgentClient,
    SystemMonitor,
}

impl std::fmt::Display for EventSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ExternalApi => "external_api",
            Self::RuntimeManager => "runtime_manager",
            Self::AgentAdapter => "agent_adapter",
            Self::AgentClient => "agent_client",
            Self::SystemMonitor => "system_monitor",
        })
    }
}

impl std::str::FromStr for EventSource {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "external_api" => Ok(Self::ExternalApi),
            "runtime_manager" => Ok(Self::RuntimeManager),
            "agent_adapter" => Ok(Self::AgentAdapter),
            "agent_client" => Ok(Self::AgentClient),
            "system_monitor" => Ok(Self::SystemMonitor),
            _ => Err(Error::Domain(format!("unknown event source: {value}"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EventType {
    #[serde(rename = "session.created")]
    SessionCreated,
    #[serde(rename = "session.starting")]
    SessionStarting,
    #[serde(rename = "session.resuming")]
    SessionResuming,
    #[serde(rename = "session.started")]
    SessionStarted,
    #[serde(rename = "session.ready")]
    SessionReady,
    #[serde(rename = "session.exit_requested")]
    SessionExitRequested,
    #[serde(rename = "session.exited")]
    SessionExited,
    #[serde(rename = "session.error")]
    SessionError,
    #[serde(rename = "session.title_updated")]
    SessionTitleUpdated,
    #[serde(rename = "session.context_usage_updated")]
    SessionContextUsageUpdated,
    #[serde(rename = "session.compaction_started")]
    SessionCompactionStarted,
    #[serde(rename = "session.compaction_completed")]
    SessionCompactionCompleted,
    #[serde(rename = "session.compaction_failed")]
    SessionCompactionFailed,
    #[serde(rename = "session.model_updated")]
    SessionModelUpdated,
    #[serde(rename = "session.reasoning_effort_updated")]
    SessionReasoningEffortUpdated,
    #[serde(rename = "interaction.blocked")]
    InteractionBlocked,
    #[serde(rename = "interaction.unblocked")]
    InteractionUnblocked,
    #[serde(rename = "runtime.starting")]
    RuntimeStarting,
    #[serde(rename = "runtime.ready")]
    RuntimeReady,
    #[serde(rename = "runtime.exited")]
    RuntimeExited,
    #[serde(rename = "turn.timeline_boundary_recovered")]
    TurnTimelineBoundaryRecovered,
    #[serde(rename = "turn.topology_recovered")]
    TurnTopologyRecovered,
    #[serde(rename = "turn.created")]
    TurnCreated,
    #[serde(rename = "turn.queued")]
    TurnQueued,
    #[serde(rename = "turn.started")]
    TurnStarted,
    #[serde(rename = "turn.output")]
    TurnOutput,
    #[serde(rename = "turn.completed")]
    TurnCompleted,
    #[serde(rename = "turn.failed")]
    TurnFailed,
    #[serde(rename = "turn.dispatch_failed")]
    TurnDispatchFailed,
    #[serde(rename = "turn.interrupt_requested")]
    TurnInterruptRequested,
    #[serde(rename = "turn.interrupted")]
    TurnInterrupted,
    #[serde(rename = "inbox.message_queued")]
    InboxMessageQueued,
    #[serde(rename = "inbox.message_dispatched")]
    InboxMessageDispatched,
    #[serde(rename = "inbox.message_cancelled")]
    InboxMessageCancelled,
    #[serde(rename = "inbox.message_superseded")]
    InboxMessageSuperseded,
    #[serde(rename = "inbox.message_failed")]
    InboxMessageFailed,
    #[serde(rename = "inbox.message_delivery_unknown")]
    InboxMessageDeliveryUnknown,
    #[serde(rename = "inbox.message_dismissed")]
    InboxMessageDismissed,
}

impl EventType {
    pub const INTERACTION_PROJECTION_EVENTS: &'static [Self] = &[
        Self::InteractionBlocked,
        Self::InteractionUnblocked,
        Self::SessionCreated,
        Self::SessionStarting,
        Self::SessionStarted,
        Self::SessionResuming,
        Self::SessionReady,
        Self::SessionExited,
        Self::SessionError,
        Self::TurnStarted,
        Self::TurnCompleted,
        Self::TurnFailed,
        Self::TurnInterrupted,
        Self::TurnDispatchFailed,
    ];

    pub fn is_interaction_event(self) -> bool {
        matches!(self, Self::InteractionBlocked | Self::InteractionUnblocked)
    }

    pub fn is_compaction_event(self) -> bool {
        matches!(
            self,
            Self::SessionCompactionStarted
                | Self::SessionCompactionCompleted
                | Self::SessionCompactionFailed
        )
    }

    pub fn is_turn_event(self) -> bool {
        matches!(
            self,
            Self::TurnTopologyRecovered
                | Self::TurnTimelineBoundaryRecovered
                | Self::TurnCreated
                | Self::TurnQueued
                | Self::TurnStarted
                | Self::TurnOutput
                | Self::TurnCompleted
                | Self::TurnFailed
                | Self::TurnDispatchFailed
                | Self::TurnInterruptRequested
                | Self::TurnInterrupted
        )
    }

    pub fn is_runtime_event(self) -> bool {
        matches!(
            self,
            Self::RuntimeStarting | Self::RuntimeReady | Self::RuntimeExited
        )
    }

    pub fn requires_turn_id(self) -> bool {
        self.is_turn_event()
    }

    pub fn is_client_reportable(self) -> bool {
        matches!(
            self,
            Self::InteractionBlocked
                | Self::InteractionUnblocked
                | Self::SessionReady
                | Self::SessionExited
                | Self::SessionTitleUpdated
                | Self::SessionCompactionStarted
                | Self::SessionCompactionCompleted
                | Self::SessionCompactionFailed
                | Self::SessionContextUsageUpdated
                | Self::SessionModelUpdated
                | Self::SessionReasoningEffortUpdated
                | Self::TurnStarted
                | Self::TurnOutput
                | Self::TurnCompleted
                | Self::TurnFailed
                | Self::TurnInterrupted
        )
    }
}

impl std::fmt::Display for EventType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::SessionCreated => "session.created",
            Self::SessionStarting => "session.starting",
            Self::SessionResuming => "session.resuming",
            Self::SessionStarted => "session.started",
            Self::SessionReady => "session.ready",
            Self::SessionExitRequested => "session.exit_requested",
            Self::SessionExited => "session.exited",
            Self::SessionError => "session.error",
            Self::SessionTitleUpdated => "session.title_updated",
            Self::SessionModelUpdated => "session.model_updated",
            Self::SessionReasoningEffortUpdated => "session.reasoning_effort_updated",
            Self::SessionCompactionStarted => "session.compaction_started",
            Self::SessionCompactionCompleted => "session.compaction_completed",
            Self::SessionCompactionFailed => "session.compaction_failed",
            Self::SessionContextUsageUpdated => "session.context_usage_updated",
            Self::InteractionBlocked => "interaction.blocked",
            Self::InteractionUnblocked => "interaction.unblocked",
            Self::RuntimeStarting => "runtime.starting",
            Self::RuntimeReady => "runtime.ready",
            Self::RuntimeExited => "runtime.exited",
            Self::TurnTopologyRecovered => "turn.topology_recovered",
            Self::TurnTimelineBoundaryRecovered => "turn.timeline_boundary_recovered",
            Self::TurnCreated => "turn.created",
            Self::TurnQueued => "turn.queued",
            Self::TurnStarted => "turn.started",
            Self::TurnOutput => "turn.output",
            Self::TurnCompleted => "turn.completed",
            Self::TurnFailed => "turn.failed",
            Self::TurnDispatchFailed => "turn.dispatch_failed",
            Self::TurnInterruptRequested => "turn.interrupt_requested",
            Self::TurnInterrupted => "turn.interrupted",
            Self::InboxMessageQueued => "inbox.message_queued",
            Self::InboxMessageDispatched => "inbox.message_dispatched",
            Self::InboxMessageCancelled => "inbox.message_cancelled",
            Self::InboxMessageSuperseded => "inbox.message_superseded",
            Self::InboxMessageFailed => "inbox.message_failed",
            Self::InboxMessageDeliveryUnknown => "inbox.message_delivery_unknown",
            Self::InboxMessageDismissed => "inbox.message_dismissed",
        })
    }
}

impl std::str::FromStr for EventType {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "session.created" => Ok(Self::SessionCreated),
            "session.starting" => Ok(Self::SessionStarting),
            "session.resuming" => Ok(Self::SessionResuming),
            "session.started" => Ok(Self::SessionStarted),
            "session.ready" => Ok(Self::SessionReady),
            "session.exit_requested" => Ok(Self::SessionExitRequested),
            "session.exited" => Ok(Self::SessionExited),
            "session.error" => Ok(Self::SessionError),
            "session.title_updated" => Ok(Self::SessionTitleUpdated),
            "session.model_updated" => Ok(Self::SessionModelUpdated),
            "session.reasoning_effort_updated" => Ok(Self::SessionReasoningEffortUpdated),
            "session.compaction_started" => Ok(Self::SessionCompactionStarted),
            "session.compaction_completed" => Ok(Self::SessionCompactionCompleted),
            "session.compaction_failed" => Ok(Self::SessionCompactionFailed),
            "session.context_usage_updated" => Ok(Self::SessionContextUsageUpdated),
            "interaction.blocked" => Ok(Self::InteractionBlocked),
            "interaction.unblocked" => Ok(Self::InteractionUnblocked),
            "runtime.starting" => Ok(Self::RuntimeStarting),
            "runtime.ready" => Ok(Self::RuntimeReady),
            "runtime.exited" => Ok(Self::RuntimeExited),
            "turn.topology_recovered" => Ok(Self::TurnTopologyRecovered),
            "turn.timeline_boundary_recovered" => Ok(Self::TurnTimelineBoundaryRecovered),
            "turn.created" => Ok(Self::TurnCreated),
            "turn.queued" => Ok(Self::TurnQueued),
            "turn.started" => Ok(Self::TurnStarted),
            "turn.output" => Ok(Self::TurnOutput),
            "turn.completed" => Ok(Self::TurnCompleted),
            "turn.failed" => Ok(Self::TurnFailed),
            "turn.dispatch_failed" => Ok(Self::TurnDispatchFailed),
            "turn.interrupt_requested" => Ok(Self::TurnInterruptRequested),
            "turn.interrupted" => Ok(Self::TurnInterrupted),
            "inbox.message_queued" => Ok(Self::InboxMessageQueued),
            "inbox.message_dispatched" => Ok(Self::InboxMessageDispatched),
            "inbox.message_cancelled" => Ok(Self::InboxMessageCancelled),
            "inbox.message_superseded" => Ok(Self::InboxMessageSuperseded),
            "inbox.message_failed" => Ok(Self::InboxMessageFailed),
            "inbox.message_delivery_unknown" => Ok(Self::InboxMessageDeliveryUnknown),
            "inbox.message_dismissed" => Ok(Self::InboxMessageDismissed),
            _ => Err(Error::Domain(format!("unknown event type: {value}"))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportedEvent {
    pub event_id: String,
    pub session_id: String,
    pub turn_id: Option<String>,
    pub report_key: Option<String>,
    pub source: EventSource,
    pub client_type: String,
    pub event_type: EventType,
    pub occurred_at: OffsetDateTime,
    pub payload: Value,
}

impl ReportedEvent {
    pub fn new(
        event_id: String,
        session_id: String,
        turn_id: Option<String>,
        source: EventSource,
        client_type: String,
        event_type: EventType,
        payload: Value,
    ) -> Self {
        Self {
            event_id,
            session_id,
            turn_id,
            report_key: None,
            source,
            client_type,
            event_type,
            occurred_at: utc_now(),
            payload,
        }
    }

    pub fn with_report_key(mut self, report_key: Option<String>) -> Self {
        self.report_key = report_key;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "position", rename_all = "snake_case")]
pub enum TimelineBoundary {
    Head { cursor: String },
    Tail { cursor: String },
}

impl TimelineBoundary {
    pub fn head(cursor: impl Into<String>) -> Self {
        Self::Head {
            cursor: cursor.into(),
        }
    }

    pub fn tail(cursor: impl Into<String>) -> Self {
        Self::Tail {
            cursor: cursor.into(),
        }
    }

    pub fn cursor(&self) -> &str {
        match self {
            Self::Head { cursor } | Self::Tail { cursor } => cursor,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DomainEvent {
    pub event_id: String,
    pub session_id: String,
    pub turn_id: Option<String>,
    pub report_key: Option<String>,
    pub source: EventSource,
    pub client_type: String,
    pub event_type: EventType,
    pub occurred_at: OffsetDateTime,
    pub payload: Value,
    pub timeline_boundary: Option<TimelineBoundary>,
    pub topology: Option<TurnTopology>,
}

impl DomainEvent {
    pub fn validate_runtime_shape(&self) -> crate::error::Result<()> {
        if self.event_type.is_runtime_event() {
            if self.turn_id.is_some() {
                return Err(Error::Domain(format!(
                    "event {} cannot carry turn_id",
                    self.event_type
                )));
            }
            for field in ["runtime_id", "role"] {
                if self
                    .payload
                    .get(field)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .is_none_or(str::is_empty)
                {
                    return Err(Error::Domain(format!(
                        "event {} requires payload.{field}",
                        self.event_type
                    )));
                }
            }
        }
        Ok(())
    }

    pub fn new(
        event_id: String,
        session_id: String,
        turn_id: Option<String>,
        source: EventSource,
        client_type: String,
        event_type: EventType,
        payload: Value,
    ) -> Self {
        Self {
            event_id,
            session_id,
            turn_id,
            report_key: None,
            source,
            client_type,
            event_type,
            occurred_at: utc_now(),
            payload,
            timeline_boundary: None,
            topology: None,
        }
    }

    pub fn with_timeline_boundary(mut self, boundary: TimelineBoundary) -> Self {
        self.timeline_boundary = Some(boundary);
        self
    }

    pub fn with_topology(mut self, topology: TurnTopology) -> Self {
        self.topology = Some(topology);
        self
    }
}

impl From<ReportedEvent> for DomainEvent {
    fn from(event: ReportedEvent) -> Self {
        Self {
            event_id: event.event_id,
            session_id: event.session_id,
            turn_id: event.turn_id,
            report_key: event.report_key,
            source: event.source,
            client_type: event.client_type,
            event_type: event.event_type,
            occurred_at: event.occurred_at,
            payload: event.payload,
            timeline_boundary: None,
            topology: None,
        }
    }
}
