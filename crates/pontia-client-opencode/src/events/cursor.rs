use pontia_agent_control::EventIngestService;
use pontia_core::Result;
use serde_json::json;

pub(super) async fn advance_cursor(
    events: &EventIngestService,
    session: &str,
    seq: u64,
) -> Result<()> {
    events
        .store()
        .metadata()
        .update_key(session, "opencode_log_seq", |previous| {
            Ok(json!(
                previous
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0)
                    .max(seq)
            ))
        })
        .await
}
