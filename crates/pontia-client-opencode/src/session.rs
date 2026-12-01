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
                body["model"] =
                    json!({"providerID":provider,"id":id,"variant":request.reasoning_effort});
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
                state.available.accept_task = false;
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
            Ok(ClientSessionDetails {
                data: json!({
                    "opencode": {
                        "session_id":binding.map(|binding| binding.client_session_key),
                        "unavailable_reason":self.shared.health.unavailable_reason(),
                    },
                }),
            })
        })
    }
}

fn map_delivery_error(error: crate::api::ApiError) -> DeliveryError {
    match error.status {
        Some(StatusCode::NOT_FOUND) => DeliveryError::Rejected(error.message),
        Some(StatusCode::CONFLICT) => DeliveryError::StateChanged(error.message),
        _ if error.timed_out => DeliveryError::Uncertain(error.message),
        _ => DeliveryError::Offline(error.message),
    }
}
