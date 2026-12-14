use crate::{
    history, ids, instructions,
    shared::{PendingInput, Shared},
};
use pontia_agent_control::{
    ClientControlStore, EventIngestService,
    client_contract::{
        AgentClientCapabilities, ClientExitMode, ClientExitOutcome, ClientOperation, ClientSession,
        ClientSessionDetails, DeliveryError, DeliveryOperation, InputPayload, NativeSessionFork,
        SessionCapabilityState, install_launch_file,
    },
    control::InputReceipt,
    runtime::ControlTarget,
    turns::NativeTurnObservation,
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

// OpenCode V2 matches edit resources by path. A symlink can create a missing
// target within the Location. Cross-directory file and directory symlinks
// are outside the guarantees of this static policy.
fn install_bot_config(store: &ClientControlStore, directory: &Path) -> Result<()> {
    store.require_managed_launch_directory(directory)?;
    install_launch_file(
        directory,
        "opencode.json",
        include_bytes!("../assets/bot/opencode.json"),
    )
}

pub(crate) fn restore_bot_config(
    store: &ClientControlStore,
    bound: Option<&str>,
    location: Option<&str>,
) -> Result<()> {
    let directory = bound
        .filter(|directory| Some(*directory) == location)
        .ok_or_else(|| {
            Error::StateConflict("OpenCode Location differs from the bound Bot directory".into())
        })?;
    install_bot_config(store, Path::new(directory))
}

impl ClientSession for OpenCodeSession {
    fn native_history(
        &self,
        store: ClientControlStore,
        binding: pontia_agent_control::client_contract::raw_transcripts::AgentBindingResolveRequest,
    ) -> Option<Arc<dyn pontia_agent_control::client_contract::native_history::NativeHistory>> {
        Some(Arc::new(history::OpenCodeHistory::new(
            self.shared.clone(),
            store,
            binding,
        )))
    }

    fn fork_session<'a>(
        &'a self,
        events: EventIngestService,
        session: &'a str,
        turn: &'a str,
    ) -> ClientOperation<'a, NativeSessionFork> {
        Box::pin(async move {
            let binding = self.binding(&events.store(), session).await?;
            let service = self.shared.manager()?.ensure().await?;
            let messages = service.client.messages(&binding.client_session_key).await?;
            let turns = events.store().queries().list_turns(session).await?;
            let index = turns
                .iter()
                .position(|candidate| candidate.turn_id == turn)
                .ok_or_else(|| Error::StateConflict("OpenCode fork Turn is unavailable".into()))?;
            let segments = history::turn_segments(&messages);
            if index >= segments.len() {
                return Err(Error::StateConflict(
                    "OpenCode history has no completed boundary for the fork Turn".into(),
                ));
            }
            let before = segments.get(index + 1).map(|(head, _)| (*head).to_owned());
            let result = service
                .client
                .fork_session(&binding.client_session_key, before.as_deref())
                .await;
            let forked = match result {
                Ok(forked) => forked,
                Err(error) => {
                    return Err(if error.timed_out {
                        Error::ControlUnknown(error.to_string())
                    } else {
                        Error::Unavailable(error.to_string())
                    });
                }
            };
            let native = forked["id"]
                .as_str()
                .filter(|native| *native != binding.client_session_key)
                .ok_or_else(|| {
                    Error::ControlUnknown(
                        "OpenCode fork returned an invalid Session identity".into(),
                    )
                })?;
            Ok(NativeSessionFork {
                client_session_key: native.into(),
                receipt: json!({
                    "session":forked,
                    "parent_native":binding.client_session_key,
                    "parent_session":session,
                    "turn_id":turn,
                    "boundary":before,
                }),
            })
        })
    }

    fn adopt_fork<'a>(
        &'a self,
        events: EventIngestService,
        session: &'a str,
        fork: &'a NativeSessionFork,
    ) -> ClientOperation<'a, String> {
        Box::pin(async move {
            let parent_native = fork.receipt["parent_native"].as_str().ok_or_else(|| {
                Error::StateConflict("OpenCode fork receipt has no parent identity".into())
            })?;
            let parent_session = fork.receipt["parent_session"]
                .as_str()
                .filter(|parent| *parent == session)
                .ok_or_else(|| {
                    Error::StateConflict("OpenCode fork receipt has no parent Session".into())
                })?;
            let turn_id = fork.receipt["turn_id"]
                .as_str()
                .ok_or_else(|| Error::StateConflict("OpenCode fork receipt has no Turn".into()))?;
            let boundary = fork.receipt["boundary"].as_str();
            let pontia_created = events
                .store()
                .queries()
                .session_metadata(session)
                .await?
                .is_some_and(|metadata| metadata["opencode_origin"] == "pontia");
            let service = self.shared.manager()?.ensure().await?;
            let adopted = crate::adoption::adopt(
                &events,
                &self.shared,
                &service.client,
                &service.instance_id,
                &fork.client_session_key,
                Some(fork.receipt["session"].clone()),
                Some(crate::adoption::ForkAdoption {
                    parent_native,
                    parent_session,
                    turn_id: Some(turn_id),
                    boundary,
                    pontia_created,
                }),
            )
            .await?
            .ok_or_else(|| Error::Unavailable("OpenCode fork could not be adopted".into()))?;
            let messages = service.client.messages(&fork.client_session_key).await?;
            replay_fork_turns(&events, &adopted, &messages).await?;
            Ok(adopted)
        })
    }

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
            if request.mode == SessionMode::Bot {
                install_bot_config(&events.store(), Path::new(workspace))?;
            } else {
                events.store().require_active_workspace(workspace).await?;
            }
            events
                .store()
                .session_mcp_servers(&request.session_id)
                .await;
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
                SessionMode::Default | SessionMode::Bot => {}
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
            replay_environment(
                &events.store(),
                &request.session_id,
                &native,
                &service.client,
                true,
            )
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
            drop(_operation);
            self.shared.health.wait_available().await?;
            self.shared.observer_wakeup.notify_one();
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
            if events
                .store()
                .queries()
                .session_mode(&target.session_id)
                .await?
                == SessionMode::Bot
            {
                restore_bot_config(
                    &events.store(),
                    Some(&binding.launch_cwd),
                    native["location"]["directory"].as_str(),
                )?;
            }
            events.store().session_mcp_servers(&target.session_id).await;
            replay_environment(
                &events.store(),
                &target.session_id,
                &binding.client_session_key,
                &service.client,
                false,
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

pub(crate) async fn replay_environment(
    store: &ClientControlStore,
    session: &str,
    native: &str,
    client: &crate::api::Client,
    known_pontia_origin: bool,
) -> Result<()> {
    let metadata = store
        .queries()
        .session_metadata(session)
        .await?
        .unwrap_or_default();
    if known_pontia_origin || metadata["opencode_origin"] == "pontia" {
        let runtime = store.queries().runtime_environment(session).await?;
        let environment =
            replay_environment_variables(std::env::vars().collect::<Vec<_>>(), runtime, session);
        client.set_environment(native, &environment).await?;
    }
    Ok(())
}

fn replay_environment_variables(
    inherited: impl IntoIterator<Item = (String, String)>,
    runtime: impl IntoIterator<Item = (String, String)>,
    session: &str,
) -> std::collections::BTreeMap<String, String> {
    let mut environment = inherited
        .into_iter()
        .filter(|(name, _)| !pontia_runtime::SESSION_ENVIRONMENT_VARIABLES.contains(&name.as_str()))
        .collect::<std::collections::BTreeMap<_, _>>();
    environment.extend(runtime);
    environment.insert("PONTIA_SESSION_ID".into(), session.into());
    environment
}

async fn replay_fork_turns(
    events: &EventIngestService,
    session: &str,
    messages: &[serde_json::Value],
) -> Result<()> {
    for (head, tail) in history::turn_segments(messages) {
        let start = messages
            .iter()
            .position(|message| message["id"] == head)
            .ok_or_else(|| Error::Unavailable("OpenCode fork history changed".into()))?;
        let end = messages
            .iter()
            .position(|message| message["id"] == tail)
            .ok_or_else(|| Error::Unavailable("OpenCode fork history changed".into()))?;
        let slice = &messages[start..=end];
        let input_summary = slice[0]["text"].as_str().map(str::to_owned);
        let output_summary = slice
            .iter()
            .rev()
            .find(|message| message["type"] == "assistant")
            .map(|message| {
                message["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|part| part["type"] == "text")
                    .filter_map(|part| part["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .filter(|text| !text.is_empty());
        let idle = &messages[end];
        let terminal = match idle["outcome"].as_str() {
            Some("failed") => EventType::TurnFailed,
            Some("interrupted") => EventType::TurnInterrupted,
            Some("succeeded") => EventType::TurnCompleted,
            _ => return Err(Error::Domain("Invalid OpenCode idle outcome".into())),
        };
        let native_turn_id = format!("history:{head}");
        events
            .native_turns()
            .observe_turn(
                session,
                None,
                NativeTurnObservation {
                    native_turn_id: native_turn_id.clone(),
                    input_summary,
                    output_summary: None,
                    terminal: Ok(None),
                    started_at: slice[0]["time"]["created"].clone(),
                    completed_at: serde_json::Value::Null,
                    failure: None,
                    origin: "opencode".into(),
                },
            )
            .await?;
        if events
            .native_turns()
            .running_turn_id(session, &native_turn_id)
            .await?
            .is_none()
        {
            continue;
        }
        if let Some(output) = output_summary {
            events
                .report_client_fact(
                    session,
                    None,
                    EventType::TurnOutput,
                    json!({"native_turn_id":native_turn_id, "output":{"summary":output}}),
                )
                .await?;
        }
        let failure = (terminal == EventType::TurnFailed).then(|| {
            let error = idle.get("error").or_else(|| {
                slice
                    .iter()
                    .rev()
                    .filter(|message| message["type"] == "assistant")
                    .find_map(|message| message.get("error"))
            });
            crate::failure::failure_info(error.unwrap_or(&serde_json::Value::Null))
        });
        events
            .report_client_fact(
                session,
                None,
                terminal,
                json!({
                    "native_turn_id":native_turn_id,
                    "native_completed_at":idle["time"]["created"],
                    "failure":failure,
                    "observation":"opencode",
                }),
            )
            .await?;
    }
    Ok(())
}

fn disable_unavailable_controls(state: &mut SessionCapabilityState) {
    state.available.accept_task = false;
    state.available.steer = false;
    state.available.interrupt = false;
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
        assert!(!state.available.steer);
        assert!(!state.available.interrupt);
        assert!(!state.available.reasoning_effort_control);
        assert!(!state.available.manual_compaction);
    }
}
