use crate::{ids, instructions, shared::PendingInput, shared::Shared};
use pontia_agent_control::{
    ClientControlStore, EventIngestService,
    client_contract::{
        AgentClientCapabilities, ClientExitMode, ClientExitOutcome, ClientOperation, ClientSession,
        ClientSessionDetails, DeliveryError, DeliveryOperation, InputPayload,
        SessionCapabilityState,
    },
    control::InputReceipt,
    runtime::ControlTarget,
};
use pontia_core::{Error, Result, SessionMode, domain::EventType};
use pontia_runtime::RuntimeStartRequest;
use reqwest::StatusCode;
use serde_json::json;
use std::{path::Path, sync::Arc};

pub struct OpenCodeSession {
    shared: Arc<Shared>,
}

impl OpenCodeSession {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self { shared }
    }

    async fn binding(
        &self,
        store: &ClientControlStore,
        session: &str,
    ) -> Result<pontia_agent_control::AgentBinding> {
        store
            .bindings()
            .binding_for_session(session)
            .await?
            .filter(|binding| binding.client_type == "opencode")
            .ok_or_else(|| Error::Unavailable("OpenCode Session has no native binding".into()))
    }

    async fn replay_environment(
        &self,
        store: &ClientControlStore,
        session: &str,
        native: &str,
        client: &crate::api::Client,
    ) -> Result<()> {
        let metadata = store
            .queries()
            .session_metadata(session)
            .await?
            .unwrap_or_default();
        if metadata["opencode_origin"] == "pontia" {
            let mut environment: std::collections::BTreeMap<String, String> =
                std::env::vars().collect();
            environment.extend(store.queries().runtime_environment(session).await?);
            client.set_environment(native, &environment).await?;
        }
        Ok(())
    }

    async fn deliver_input(
        &self,
        events: EventIngestService,
        target: &ControlTarget,
        payload: &InputPayload,
        turn: Option<&str>,
        starts_turn: bool,
    ) -> std::result::Result<InputReceipt, DeliveryError> {
        events
            .store()
            .validate_target(target)
            .await
            .map_err(DeliveryError::from)?;
        let binding = self
            .binding(&events.store(), &target.session_id)
            .await
            .map_err(DeliveryError::from)?;
        let manager = self.shared.manager().map_err(DeliveryError::from)?;
        let service = manager.ensure().await.map_err(DeliveryError::from)?;
        let message = ids::message();
        if starts_turn {
            self.shared.pending.lock().await.insert(
                (binding.client_session_key.clone(), message.clone()),
                PendingInput {
                    text: payload.text.clone(),
                },
            );
        }
        let body = json!({
            "id":message,
            "text":payload.text,
            "metadata":{"pontia_turn_input":turn},
            "delivery":"steer",
            "resume":true,
        });
        let first = service
            .client
            .prompt(&binding.client_session_key, body.clone())
            .await;
        let result = if first.as_ref().is_err_and(|error| error.timed_out) {
            service
                .client
                .prompt(&binding.client_session_key, body)
                .await
        } else {
            first
        };
        if let Err(error) = result {
            if starts_turn && !error.timed_out {
                self.shared
                    .pending
                    .lock()
                    .await
                    .remove(&(binding.client_session_key, message));
            }
            return Err(map_delivery_error(error));
        }
        Ok(InputReceipt {
            turn_pending: false,
            native_turn_id: None,
            runtime_id: None,
        })
    }
}

impl ClientSession for OpenCodeSession {
    fn provision<'a>(
        &'a self,
        events: EventIngestService,
        root: &'a Path,
        request: RuntimeStartRequest,
    ) -> ClientOperation<'a, Option<pontia_runtime::RuntimeStartResult>> {
        Box::pin(async move {
            let workspace = request
                .workspace
                .as_deref()
                .ok_or_else(|| Error::Domain("OpenCode requires a Workspace".into()))?;
            if !Path::new(workspace).is_absolute() {
                return Err(Error::Domain("OpenCode Workspace must be absolute".into()));
            }
            events.store().require_active_workspace(workspace).await?;
            let native = ids::session();
            let _operation = self.shared.lock_session(&native).await;
            let service = self.shared.manager_at(Some(root))?.ensure().await?;
            let selected_model = request.model.clone();
            let selected_effort = request.reasoning_effort.clone();
            let mut body = json!({
                "id":native,
                "location":{"directory":workspace},
                "metadata":{"pontia_session_id":request.session_id},
            });
            match request.mode {
                SessionMode::Default => {}
                SessionMode::Yolo => {
                    body["permissions"] = json!([{"action":"*","resource":"*","effect":"allow"}]);
                }
                SessionMode::Restricted => {
                    body["permissions"] = json!([
                        {"action":"*","resource":"*","effect":"deny"},
                        {"action":"read","resource":"*","effect":"allow"},
                        {"action":"grep","resource":"*","effect":"allow"},
                        {"action":"glob","resource":"*","effect":"allow"},
                        {"action":"shell","resource":"*","effect":"allow"},
                    ]);
                }
            }
            if let Some(model) = request.model.as_deref() {
                let (provider, id) = model.split_once('/').ok_or_else(|| {
                    Error::Domain("OpenCode model must use provider/model format".into())
                })?;
                let mut selected = json!({"providerID":provider,"id":id});
                if let Some(variant) = request.reasoning_effort.as_deref() {
                    selected["variant"] = json!(variant);
                }
                body["model"] = selected;
            }
            let first = service.client.create_session(body.clone()).await;
            let created = if first.as_ref().is_err_and(|error| error.timed_out) {
                service.client.create_session(body).await
            } else {
                first
            }
            .map_err(|error| Error::Unavailable(error.to_string()))?;
            if created["id"] != native {
                return Err(Error::StateConflict(
                    "OpenCode returned a different Session identity".into(),
                ));
            }
            let mut environment: std::collections::BTreeMap<String, String> =
                std::env::vars().collect();
            environment.extend(request.environment);
            service
                .client
                .set_environment(&native, &environment)
                .await?;
            if let Some(binding) = events
                .store()
                .instructions()
                .session_instructions(&request.session_id)
                .await?
            {
                let binding: instructions::Binding = serde_json::from_value(binding)?;
                if let Some(prompt) = binding.system_prompt {
                    service
                        .client
                        .set_instructions(&native, json!(prompt))
                        .await?;
                }
            }
            events
                .store()
                .metadata()
                .patch_keys(
                    &request.session_id,
                    &[
                        ("opencode_origin", json!("pontia")),
                        ("opencode_server_instance", json!(service.instance_id)),
                    ],
                )
                .await?;
            events
                .report_client_fact(
                    &request.session_id,
                    None,
                    EventType::SessionReady,
                    json!({
                        "client_session_key":native,
                        "launch_cwd":workspace,
                        "binding_metadata":{"server_instance":service.instance_id},
                    }),
                )
                .await?;
            if let Some(model) = selected_model {
                events
                    .report_client_fact(
                        &request.session_id,
                        None,
                        EventType::SessionModelUpdated,
                        json!({"model":model}),
                    )
                    .await?;
                events
                    .report_client_fact(
                        &request.session_id,
                        None,
                        EventType::SessionReasoningEffortUpdated,
                        json!({"reasoning_effort":selected_effort}),
                    )
                    .await?;
            }
            self.shared.health.set_healthy();
            Ok(None)
        })
    }

    fn start_turn<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
        payload: &'a InputPayload,
        turn: Option<&'a str>,
    ) -> DeliveryOperation<'a, InputReceipt> {
        Box::pin(self.deliver_input(events, target, payload, turn, true))
    }

    fn steer<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
        payload: &'a InputPayload,
    ) -> DeliveryOperation<'a, InputReceipt> {
        Box::pin(self.deliver_input(events, target, payload, None, false))
    }

    fn interrupt<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
    ) -> DeliveryOperation<'a> {
        Box::pin(async move {
            events
                .store()
                .validate_target(target)
                .await
                .map_err(DeliveryError::from)?;
            let binding = self
                .binding(&events.store(), &target.session_id)
                .await
                .map_err(DeliveryError::from)?;
            let service = self
                .shared
                .manager()
                .map_err(DeliveryError::from)?
                .ensure()
                .await
                .map_err(DeliveryError::from)?;
            match service.client.interrupt(&binding.client_session_key).await {
                Ok(true) => Ok(()),
                Ok(false) => Err(DeliveryError::StateChanged(
                    "OpenCode execution ended before interrupt".into(),
                )),
                Err(error) => Err(map_delivery_error(error)),
            }
        })
    }

    fn exit<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
        mode: ClientExitMode,
    ) -> ClientOperation<'a, ClientExitOutcome> {
        Box::pin(async move {
            events.store().validate_target(target).await?;
            let binding = self.binding(&events.store(), &target.session_id).await?;
            let _operation = self.shared.lock_session(&binding.client_session_key).await;
            let service = self.shared.manager()?.ensure().await?;
            let active = service.client.active_sessions().await?;
            if active.contains_key(&binding.client_session_key) {
                if mode == ClientExitMode::IfIdle {
                    return Ok(ClientExitOutcome::Busy);
                }
                match service.client.interrupt(&binding.client_session_key).await {
                    Ok(_) => {}
                    Err(error) if error.status == Some(StatusCode::NOT_FOUND) => {}
                    Err(error) => return Err(Error::Unavailable(error.to_string())),
                }
            }
            crate::interactions::expire_pontia_session(&self.shared, &target.session_id).await?;
            Ok(ClientExitOutcome::Confirmed {
                reason: "pontia_unsubscribed".into(),
            })
        })
    }

    fn resume<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let binding = self.binding(&events.store(), &target.session_id).await?;
            let _operation = self.shared.lock_session(&binding.client_session_key).await;
            let service = self.shared.manager()?.ensure().await?;
            let native = service
                .client
                .session(&binding.client_session_key)
                .await?
                .ok_or_else(|| Error::Unavailable("OpenCode Session was deleted".into()))?;
            self.replay_environment(
                &events.store(),
                &target.session_id,
                &binding.client_session_key,
                &service.client,
            )
            .await?;
            crate::events::catch_up(
                &events,
                &self.shared,
                &service.client,
                &target.session_id,
                &binding.client_session_key,
            )
            .await?;
            events
                .report_client_fact(
                    &target.session_id,
                    None,
                    EventType::SessionReady,
                    json!({
                        "client_session_key":binding.client_session_key,
                        "launch_cwd":native["location"]["directory"],
                        "binding_metadata":{"server_instance":service.instance_id},
                    }),
                )
                .await?;
            Ok(())
        })
    }

    fn validate_resume<'a>(
        &'a self,
        store: ClientControlStore,
        target: &'a ControlTarget,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            self.binding(&store, &target.session_id).await?;
            Ok(())
        })
    }

    fn compact<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
        operation_id: &'a str,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            events.store().validate_target(target).await?;
            let binding = self.binding(&events.store(), &target.session_id).await?;
            let _operation = self.shared.lock_session(&binding.client_session_key).await;
            let service = self.shared.manager()?.ensure().await?;
            self.shared
                .pending_compactions
                .lock()
                .await
                .insert(binding.client_session_key.clone(), operation_id.into());
            if let Err(error) = service.client.compact(&binding.client_session_key).await {
                let mut pending = self.shared.pending_compactions.lock().await;
                if pending
                    .get(&binding.client_session_key)
                    .is_some_and(|current| current == operation_id)
                {
                    pending.remove(&binding.client_session_key);
                }
                return Err(error);
            }
            Ok(())
        })
    }

    fn set_reasoning_effort<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
        reasoning_effort: &'a str,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            events.store().validate_target(target).await?;
            let binding = self.binding(&events.store(), &target.session_id).await?;
            let _operation = self.shared.lock_session(&binding.client_session_key).await;
            let service = self.shared.manager()?.ensure().await?;
            let metadata = events
                .store()
                .queries()
                .session_metadata(&target.session_id)
                .await?
                .unwrap_or_default();
            let model = match metadata["model"].as_str() {
                Some(model) => model.to_owned(),
                None => {
                    let native = service
                        .client
                        .session(&binding.client_session_key)
                        .await?
                        .ok_or_else(|| Error::Unavailable("OpenCode Session was deleted".into()))?;
                    crate::models::model_ref(&native["model"]).ok_or_else(|| {
                        Error::StateConflict("OpenCode Session has no selected model".into())
                    })?
                }
            };
            let (provider, id) = model
                .split_once('/')
                .ok_or_else(|| Error::StateConflict("OpenCode Session model is invalid".into()))?;
            service
                .client
                .set_model(
                    &binding.client_session_key,
                    json!({"providerID":provider,"id":id,"variant":reasoning_effort}),
                )
                .await
        })
    }

    fn available<'a>(
        &'a self,
        store: ClientControlStore,
        session: &'a str,
    ) -> ClientOperation<'a, bool> {
        Box::pin(async move {
            Ok(self.shared.health.available()
                && store
                    .bindings()
                    .binding_for_session(session)
                    .await?
                    .is_some())
        })
    }

    fn capability_state<'a>(
        &'a self,
        store: ClientControlStore,
        session: &'a str,
        implementation: &'a AgentClientCapabilities,
    ) -> ClientOperation<'a, SessionCapabilityState> {
        Box::pin(async move {
            let mut state = SessionCapabilityState::from(implementation.clone());
            if !self.available(store, session).await? {
                disable_unavailable_controls(&mut state);
            }
            Ok(state)
        })
    }

    fn details<'a>(
        &'a self,
        store: ClientControlStore,
        session: &'a str,
    ) -> ClientOperation<'a, ClientSessionDetails> {
        Box::pin(async move {
            let binding = store.bindings().binding_for_session(session).await?;
            let native = binding
                .as_ref()
                .map(|binding| binding.client_session_key.clone());
            let usage = match native.as_deref() {
                Some(native) => self.shared.usage.lock().await.get(native).cloned(),
                None => None,
            };
            Ok(ClientSessionDetails {
                data: json!({
                    "session_id":native,
                    "unavailable_reason":self.shared.health.unavailable_reason(),
                    "usage":usage,
                }),
            })
        })
    }
}

fn disable_unavailable_controls(state: &mut SessionCapabilityState) {
    state.available.accept_task = false;
    state.available.manual_compaction = false;
    state.available.reasoning_effort_control = false;
}

fn map_delivery_error(error: crate::api::ApiError) -> DeliveryError {
    match error.status {
        Some(StatusCode::NOT_FOUND) => DeliveryError::Rejected(error.message),
        Some(StatusCode::CONFLICT) => DeliveryError::StateChanged(error.message),
        _ if error.timed_out => DeliveryError::Uncertain(error.message),
        _ => DeliveryError::Offline(error.message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_service_disables_connected_controls() {
        let mut state = SessionCapabilityState::from(crate::CAPABILITIES.clone());
        disable_unavailable_controls(&mut state);
        assert!(!state.available.accept_task);
        assert!(!state.available.reasoning_effort_control);
        assert!(!state.available.manual_compaction);
    }
}
