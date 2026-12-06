use pontia_agent_control::{
    EventIngestService, PontiaEvent, PontiaEventSource, PontiaEventType, ReportedFact,
};
use pontia_core::{Error, Result, domain::EventType};
use serde_json::{Value, json};

pub(crate) async fn runtime_event(
    events: &EventIngestService,
    session: &str,
    runtime: &str,
    kind: PontiaEventType,
    extra: Value,
) -> Result<()> {
    let mut data = extra;
    data["runtime_id"] = json!(runtime);
    data["role"] = json!("acp");
    events
        .ingest_pontia_event(PontiaEvent::new(
            session,
            None,
            PontiaEventSource::RuntimeManager,
            "acp",
            kind,
            data,
        ))
        .await?;
    Ok(())
}

pub(crate) async fn fact(
    events: &EventIngestService,
    session: &str,
    runtime: &str,
    turn: Option<&str>,
    kind: EventType,
    key: String,
    data: Value,
) -> Result<pontia_agent_control::EventIngestResult> {
    let mut data = data;
    data["runtime_id"] = json!(runtime);
    events
        .report_fact(ReportedFact {
            session_id: session.into(),
            turn_id: turn.map(str::to_owned),
            report_key: Some(key),
            fact_type: kind,
            data,
        })
        .await
        .map_err(|error| match error {
            pontia_agent_control::EventReportError::InvalidFact(message) => Error::Domain(message),
            pontia_agent_control::EventReportError::Ingestion(error) => error,
        })
}
