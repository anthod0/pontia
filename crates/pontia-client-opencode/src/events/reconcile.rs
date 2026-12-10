use super::{
    Bus, EVENT_BUFFER, cursor::advance_cursor, dispatch::process_event,
    execution::rehydrate_execution, report_error, sse::pump_sse,
};
use crate::{adoption, api, shared::Shared};
use pontia_agent_control::{EventIngestService, ReportedFact};
use pontia_core::{
    Error, Result,
    domain::{EventType, FailureCategory, FailureInfo},
};
use serde_json::json;
use std::sync::Arc;
use tokio::sync::mpsc;

impl Bus {
    pub(super) async fn reconcile(
        &self,
        service: &crate::service::DiscoveredService,
    ) -> Result<()> {
        let events = self.state.event_ingest_service();
        let active = service.client.active_sessions().await?;
        for native in active.keys() {
            let info = service.client.session(native).await?;
            adoption::adopt(
                &events,
                &self.shared,
                &service.client,
                &service.instance_id,
                native,
                info,
                None,
            )
            .await?;
        }
        for item in self
            .state
            .queries()
            .list_active_shutdown_sessions("opencode")
            .await?
        {
            let Some(binding) = events
                .store()
                .bindings()
                .binding_for_session(&item.session_id)
                .await?
            else {
                continue;
            };
            let metadata = events
                .store()
                .queries()
                .session_metadata(&item.session_id)
                .await?
                .unwrap_or_default();
            let replaced = metadata["opencode_server_instance"]
                .as_str()
                .is_some_and(|previous| previous != service.instance_id);
            crate::session::replay_environment(
                &events.store(),
                &item.session_id,
                &binding.client_session_key,
                &service.client,
                false,
            )
            .await?;
            if active.contains_key(&binding.client_session_key) {
                rehydrate_execution(
                    &events,
                    &self.shared,
                    &item.session_id,
                    &binding.client_session_key,
                )
                .await?;
            }
            catch_up(
                &events,
                &self.shared,
                &service.client,
                &item.session_id,
                &binding.client_session_key,
            )
            .await?;
            if replaced
                && !active.contains_key(&binding.client_session_key)
                && let Some((turn_id, payload)) = events
                    .store()
                    .queries()
                    .active_turn_started_event(&item.session_id)
                    .await?
            {
                events
                    .report_fact(ReportedFact {
                        session_id: item.session_id.clone(),
                        turn_id: Some(turn_id),
                        report_key: Some(format!(
                            "opencode:{}:{}:service-restarted",
                            binding.client_session_key, service.instance_id
                        )),
                        fact_type: EventType::TurnFailed,
                        data: json!({
                            "native_turn_id":payload["native_turn_id"],
                            "failure":FailureInfo {
                                category: FailureCategory::ClientProcess,
                                summary: "OpenCode service restarted during the turn".into(),
                                code: Some("opencode_service_restarted".into()),
                                detail: None,
                                retryable: true,
                            },
                        }),
                    })
                    .await
                    .map_err(report_error)?;
                self.shared
                    .executions
                    .lock()
                    .await
                    .remove(&binding.client_session_key);
            }
            events
                .store()
                .metadata()
                .update_key(&item.session_id, "opencode_server_instance", |_| {
                    Ok(json!(service.instance_id))
                })
                .await?;
        }
        self.shared
            .negative_adoptions
            .lock()
            .await
            .retain(|native, _| active.contains_key(native));
        crate::interactions::reconcile(&events, &self.shared, &service.client).await?;
        Ok(())
    }

    pub(super) async fn discover_newly_matched(
        &self,
        service: &crate::service::DiscoveredService,
        workspace: Option<&str>,
    ) -> Result<()> {
        let candidates: Vec<String> = {
            let mut negative = self.shared.negative_adoptions.lock().await;
            let candidates = negative
                .iter()
                .filter(|(_, reason)| {
                    workspace.is_none_or(|workspace| reason.as_str() == workspace)
                })
                .map(|(native, _)| native.clone())
                .collect::<Vec<_>>();
            for native in &candidates {
                negative.remove(native);
            }
            candidates
        };
        if candidates.is_empty() {
            return Ok(());
        }
        let active = service.client.active_sessions().await?;
        let events = self.state.event_ingest_service();
        for native in candidates {
            if active.contains_key(&native) {
                adoption::adopt(
                    &events,
                    &self.shared,
                    &service.client,
                    &service.instance_id,
                    &native,
                    None,
                    None,
                )
                .await?;
            }
        }
        Ok(())
    }
}

pub async fn catch_up(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    client: &api::Client,
    session: &str,
    native: &str,
) -> Result<()> {
    let metadata = events
        .store()
        .queries()
        .session_metadata(session)
        .await?
        .unwrap_or_default();
    let cursor = metadata["opencode_log_seq"].as_u64().unwrap_or(0);
    let response = client
        .log_stream(native, cursor)
        .await
        .map_err(|error| Error::Unavailable(error.to_string()))?;
    let instance = shared
        .manager()?
        .instance_id()
        .unwrap_or_else(|| "opencode_unknown".into());
    let (sender, mut receiver) = mpsc::channel(EVENT_BUFFER);
    let reader = tokio::spawn(pump_sse(response, sender));
    while let Some(event) = receiver.recv().await {
        if event["type"] == "log.synced" {
            if let Some(seq) = event["seq"].as_u64()
                && let Err(error) = advance_cursor(events, session, seq).await
            {
                reader.abort();
                return Err(error);
            }
            reader.abort();
            return Ok(());
        }
        if let Err(error) = process_event(events, shared, client, &instance, event).await {
            reader.abort();
            return Err(error);
        }
    }
    reader
        .await
        .map_err(|error| Error::Unavailable(error.to_string()))??;
    Err(Error::Unavailable(
        "OpenCode log ended before log.synced".into(),
    ))
}
