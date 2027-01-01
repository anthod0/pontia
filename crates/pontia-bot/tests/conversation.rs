#[path = "conversation/peer.rs"]
mod peer;
use pontia_agent_control::client_contract::ModelContext;
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

use pontia_agent_control::{
    AgentControl, EventIngestService, ReportedFact, UpsertAgentProfileRequest,
    agent_clients::AgentClientService,
    client_contract::{
        AgentInput, ClientConfiguration, ClientExitMode, ClientExitOutcome, ClientInteractions,
        ClientLaunchRequest, ClientOperation, ClientSession, ClientSessionDetails,
        DeliveryOperation, GenericTestClient, InputPayload, test_registration,
    },
    clients::ClientRegistry,
    control::InputReceipt,
    interactions::InteractionResponse,
    runtime::ControlTarget,
};
use pontia_bot::{
    conversation::{
        ConversationService, ConversationUpdate, Reply, ReplyRequest, ReplyThread, WorkStatus,
    },
    identity::BotIdentity,
    messages::MessageStatus,
    records::BotConfiguration,
};
use pontia_core::{
    Error, Result,
    client_capabilities::AgentClientCapabilities,
    domain::{EventType, ReportedEvent},
};
use pontia_runtime::{GenericRuntimeManager, RuntimeStartRequest, RuntimeStartResult};
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use serde_json::{Value, json};

const MODEL: &str = "test/model";
const CAPABILITIES: AgentClientCapabilities = AgentClientCapabilities {
    steer: true,
    ..pontia_agent_control::client_contract::TEST_SPEC.capabilities
};

#[derive(Default)]
struct Client {
    inputs: Mutex<Vec<AgentInput>>,
    notification_attempts: Mutex<Vec<tokio::time::Instant>>,
    steer: Mutex<Option<bool>>,
    interrupts: Mutex<Vec<String>>,
    reject_tasks: Mutex<bool>,
    blocked: Mutex<Option<String>>,
    unavailable: Mutex<std::collections::HashSet<String>>,
    all_unavailable: Mutex<bool>,
    launch_gate: Mutex<
        Option<(
            tokio::sync::oneshot::Sender<()>,
            std::sync::mpsc::Receiver<()>,
        )>,
    >,
    environments: Mutex<HashMap<String, BTreeMap<String, String>>>,
    reject_bot_mode: Mutex<bool>,
    reject_memory: Mutex<bool>,
    launch_directories: Mutex<std::collections::HashMap<String, String>>,
    fail_next_launch: Mutex<bool>,
    launched_efforts: Mutex<std::collections::HashMap<String, Option<String>>>,
    launched_models: Mutex<std::collections::HashMap<String, Option<String>>>,
    session_modes: Mutex<std::collections::HashMap<String, pontia_core::SessionMode>>,
    interaction_responses: Mutex<Vec<(String, String, String)>>,
    fail_interaction_response: Mutex<bool>,
    fail_next_exit: Mutex<bool>,
    exit_unavailable: Mutex<std::collections::HashSet<String>>,
    exit_gate: Mutex<
        Option<(
            tokio::sync::oneshot::Sender<()>,
            std::sync::mpsc::Receiver<()>,
        )>,
    >,
}

impl ClientConfiguration for Client {
    fn supports_mode(&self, key: &str, mode: pontia_core::SessionMode) -> bool {
        match key {
            "default" if mode == pontia_core::SessionMode::Bot => {
                !*self.reject_bot_mode.lock().unwrap()
            }
            "default" => {
                mode != pontia_core::SessionMode::Memory || !*self.reject_memory.lock().unwrap()
            }
            "default-only" => mode == pontia_core::SessionMode::Default,
            _ => false,
        }
    }

    fn supports_startup_reasoning_effort(&self) -> bool {
        true
    }
    fn list_models<'a>(
        &'a self,
        _: &'a Value,
        _: ModelContext<'a>,
    ) -> ClientOperation<'a, pontia_agent_control::agent_clients::AgentClientModels> {
        Box::pin(async {
            Ok(pontia_agent_control::agent_clients::AgentClientModels {
                models: [MODEL, "previous/model"]
                    .map(|id| pontia_agent_control::sessions::SessionModel {
                        id: id.into(),
                        name: id.into(),
                        description: String::new(),
                        default_reasoning_effort: None,
                        reasoning_efforts: ["low", "high"]
                            .map(|id| pontia_agent_control::sessions::ReasoningEffortOption {
                                id: id.into(),
                                name: id.into(),
                                description: String::new(),
                            })
                            .into(),
                    })
                    .into(),
                default_model: Some(MODEL.into()),
            })
        })
    }
    fn supports_startup_model(&self) -> bool {
        true
    }
    fn keys(&self) -> Vec<String> {
        vec!["default".into(), "default-only".into()]
    }
    fn presentation(&self, key: &str, _: &Value) -> (String, String) {
        let profile_id = if key == "default" { "pi" } else { key };
        (key.into(), profile_id.into())
    }
    fn key(&self, _: &Value) -> Result<String> {
        Ok("default".into())
    }
    fn resolve(&self, _: &str) -> Result<Value> {
        Ok(json!({}))
    }
}

impl Client {
    fn launch(&self, request: ClientLaunchRequest<'_>) -> Result<RuntimeStartResult> {
        self.launched_efforts.lock().unwrap().insert(
            request.runtime.session_id.clone(),
            request.runtime.reasoning_effort.clone(),
        );
        self.launched_models.lock().unwrap().insert(
            request.runtime.session_id.clone(),
            request.runtime.model.clone(),
        );
        self.session_modes
            .lock()
            .unwrap()
            .insert(request.runtime.session_id.clone(), request.runtime.mode);
        self.launch_directories.lock().unwrap().insert(
            request.runtime.session_id.clone(),
            request.runtime.workspace.clone().unwrap(),
        );
        if std::mem::take(&mut *self.fail_next_launch.lock().unwrap()) {
            return Err(Error::Unavailable("injected launch failure".into()));
        }
        let gate = self.launch_gate.lock().unwrap().take();
        if let Some((entered, release)) = gate {
            entered.send(()).unwrap();
            release.recv().unwrap();
        }
        if request
            .runtime
            .model
            .as_deref()
            .is_some_and(|model| model != MODEL)
        {
            return Err(Error::Unavailable("model unavailable".into()));
        }
        self.environments.lock().unwrap().insert(
            request.runtime.session_id.clone(),
            request.runtime.environment.clone(),
        );
        GenericRuntimeManager.start_in_process(request.root, request.runtime, CAPABILITIES, 0)
    }
}

impl ClientSession for Client {
    fn provision<'a>(
        &'a self,
        _events: EventIngestService,
        root: &'a Path,
        request: RuntimeStartRequest,
    ) -> ClientOperation<'a, Option<RuntimeStartResult>> {
        Box::pin(async move {
            self.launch(ClientLaunchRequest {
                root,
                runtime: request,
                restart_count: 0,
                native_session_key: None,
                native_session_file: None,
            })
            .map(Some)
        })
    }
    fn resume_with_runtime<'a>(
        &'a self,
        _events: EventIngestService,
        _target: &'a ControlTarget,
        request: ClientLaunchRequest<'a>,
    ) -> ClientOperation<'a, Option<RuntimeStartResult>> {
        Box::pin(async move { self.launch(request).map(Some) })
    }
    fn start_turn<'a>(
        &'a self,
        _events: EventIngestService,
        target: &'a ControlTarget,
        payload: &'a InputPayload,
        _turn: Option<&'a str>,
    ) -> DeliveryOperation<'a, InputReceipt> {
        Box::pin(async move {
            self.submit(AgentInput {
                session_id: target.session_id.clone(),
                dispatch_id: pontia_core::ids::new_dispatch_id().to_string(),
                input: payload.text.clone(),
            })
            .map_err(|error| match error {
                Error::Domain(message) => pontia_agent_control::DeliveryError::Rejected(message),
                error => pontia_agent_control::DeliveryError::from(error),
            })?;
            Ok(InputReceipt {
                turn_pending: false,
                native_turn_id: None,
                runtime_id: target.runtime_id.clone(),
            })
        })
    }
    fn interrupt<'a>(
        &'a self,
        _events: EventIngestService,
        target: &'a ControlTarget,
    ) -> DeliveryOperation<'a> {
        Box::pin(async move {
            self.interrupts
                .lock()
                .unwrap()
                .push(target.session_id.clone());
            Ok(())
        })
    }
    fn steer<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
        payload: &'a InputPayload,
    ) -> DeliveryOperation<'a, InputReceipt> {
        self.start_turn(events, target, payload, None)
    }
    fn exit<'a>(
        &'a self,
        events: EventIngestService,
        target: &'a ControlTarget,
        _mode: ClientExitMode,
    ) -> ClientOperation<'a, ClientExitOutcome> {
        Box::pin(async move {
            if let Some((entered, release)) = self.exit_gate.lock().unwrap().take() {
                entered.send(()).unwrap();
                release.recv().unwrap();
            }
            if std::mem::take(&mut *self.fail_next_exit.lock().unwrap()) {
                return Err(Error::Unavailable("injected exit failure".into()));
            }
            if self
                .exit_unavailable
                .lock()
                .unwrap()
                .contains(&target.session_id)
            {
                let runtime = events
                    .store()
                    .queries()
                    .session_runtime(target.instance()?)
                    .await?;
                if runtime.is_some_and(|runtime| runtime.state == "exited") {
                    return Ok(ClientExitOutcome::Confirmed {
                        reason: "runtime_exited".into(),
                    });
                }
                return Err(Error::Unavailable("control peer unavailable".into()));
            }
            GenericRuntimeManager.terminate_session(target.instance()?)?;
            Ok(ClientExitOutcome::Requested)
        })
    }
    fn available<'a>(
        &'a self,
        _store: pontia_agent_control::ClientControlStore,
        _session: &'a str,
    ) -> ClientOperation<'a, bool> {
        Box::pin(async { Ok(true) })
    }
    fn capability_state<'a>(
        &'a self,
        _: pontia_agent_control::ClientControlStore,
        _session: &'a str,
        _implementation: &'a AgentClientCapabilities,
    ) -> ClientOperation<'a, pontia_agent_control::client_contract::SessionCapabilityState> {
        Box::pin(async move { Ok(self.capabilities().into()) })
    }
    fn ready(&self, session: &str, instance: &str) -> Option<ReportedEvent> {
        Some(GenericTestClient::ready_event(session, instance))
    }
    fn details<'a>(
        &'a self,
        _store: pontia_agent_control::ClientControlStore,
        _session: &'a str,
    ) -> ClientOperation<'a, ClientSessionDetails> {
        Box::pin(async { Ok(ClientSessionDetails { data: json!({}) }) })
    }
}

impl pontia_agent_control::client_contract::ClientInstructions for Client {
    fn inject_standalone_session_instructions(&self) -> bool {
        true
    }
    fn bind(
        &self,
        input: &pontia_agent_control::client_contract::InstructionsBindingInput<'_>,
    ) -> Result<Value> {
        Ok(json!({"system": input.system_prompt}))
    }
}

impl ClientInteractions for Client {
    fn resolve<'a>(
        &'a self,
        events: EventIngestService,
        session: &'a str,
        interaction: &'a str,
        response: &'a InteractionResponse,
    ) -> ClientOperation<'a, ()> {
        let option = response.choice_option_key().unwrap();
        self.interaction_responses.lock().unwrap().push((
            session.to_owned(),
            interaction.to_owned(),
            option.to_owned(),
        ));
        let fail = *self.fail_interaction_response.lock().unwrap();
        Box::pin(async move {
            if fail {
                return Err(Error::ControlUnknown(
                    "interaction channel unavailable".into(),
                ));
            }
            events
                .report_client_fact(
                    session,
                    None,
                    EventType::InteractionUnblocked,
                    json!({"interaction_id": interaction}),
                )
                .await?;
            Ok(())
        })
    }
}

impl Client {
    fn capabilities(&self) -> AgentClientCapabilities {
        AgentClientCapabilities {
            accept_task: !*self.reject_tasks.lock().unwrap(),
            interrupt: true,
            steer: self.steer.lock().unwrap().unwrap_or(CAPABILITIES.steer),
            ..CAPABILITIES
        }
    }
    fn submit(&self, input: AgentInput) -> Result<()> {
        let mut inputs = self.inputs.lock().unwrap();
        let first = !inputs.iter().any(|previous| previous.input == input.input);
        let failure = if self.blocked.lock().unwrap().as_deref() == Some(&input.session_id) {
            Err(Error::ControlUnknown("connection lost".into()))
        } else if *self.all_unavailable.lock().unwrap()
            || self.unavailable.lock().unwrap().contains(&input.session_id)
        {
            Err(Error::Unavailable("session history is corrupted".into()))
        } else {
            match input.input.lines().last() {
                Some("reject once") if first => Err(Error::Domain("rejected".into())),
                Some("uncertain once") if first => {
                    Err(Error::ControlUnknown("acknowledgement lost".into()))
                }
                _ => Ok(()),
            }
        };
        if input
            .input
            .starts_with("<source type=\"system_notification\"")
        {
            self.notification_attempts
                .lock()
                .unwrap()
                .push(tokio::time::Instant::now());
        }
        inputs.push(input);
        failure
    }
}

fn bot_configuration(name: &str, model: &str) -> BotConfiguration {
    BotConfiguration {
        name: name.into(),
        description: None,
        avatar_shape: None,
        avatar_color: None,
        client_type: "generic".into(),
        client_key: "default".into(),
        model: model.into(),
        reasoning_effort: None,
    }
}

async fn report(
    ingest: &EventIngestService,
    session: &str,
    runtime: &str,
    turn: &str,
    fact_type: EventType,
) {
    ingest
        .report_fact(ReportedFact {
            session_id: session.into(),
            turn_id: Some(turn.into()),
            report_key: None,
            fact_type,
            data: json!({"runtime_id": runtime}),
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn bot_inputs_and_replies_use_the_owned_session_and_visible_chat() {
    let (_root, _pool, client, control, service) = fixture().await;

    let a = service
        .records()
        .create(bot_configuration("A", "missing/model"))
        .await
        .unwrap();
    let a = &a.bot_id;
    let failed = service.send(a, "historical failure").await.unwrap().message;
    assert_eq!(failed.status, MessageStatus::Failed);
    service
        .records()
        .update(a, bot_configuration("A", MODEL))
        .await
        .unwrap();
    let b = service
        .records()
        .create(bot_configuration("B", MODEL))
        .await
        .unwrap();
    let b = &b.bot_id;
    let wake = service.send(a, "wake A").await.unwrap().message;
    assert_eq!(wake.status, MessageStatus::Normal);
    service.send(b, "wake B").await.unwrap();
    let a_session = service
        .records()
        .get(a)
        .await
        .unwrap()
        .current_session_id
        .unwrap();
    let b_session = service
        .records()
        .get(b)
        .await
        .unwrap()
        .current_session_id
        .unwrap();
    assert_ne!(a_session, b_session);
    let workspaces = control.queries().list_workspaces().await.unwrap();
    assert!(workspaces.is_empty());
    assert!(!_root.path().join("Pontia").exists());

    let turns = control.queries().list_turns(&a_session).await.unwrap();
    assert_eq!(turns.len(), 1);
    let turn = &turns[0].turn_id;
    let snapshot = control
        .queries()
        .session_snapshot(&a_session)
        .await
        .unwrap()
        .unwrap();
    let runtime = &snapshot.runtimes[0].runtime_id;
    let ingest = control.event_ingest_service();
    report(&ingest, &a_session, runtime, turn, EventType::TurnStarted).await;
    for content in ["reject once", "uncertain once"] {
        let failed = service.send(a, content).await.unwrap().message;
        assert_eq!(failed.status, MessageStatus::Failed);
        assert!(!failed.no_reply && failed.failure.is_some());
        assert!(service.retry(b, &failed.id).await.is_err());
        let retried = service.retry(a, &failed.id).await.unwrap().message;
        assert_eq!(retried.id, failed.id);
        assert_eq!(retried.status, MessageStatus::Normal);
        assert!(retried.failure.is_none());
    }
    assert_eq!(
        control
            .queries()
            .list_turns(&a_session)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(
        !control
            .queries()
            .session_snapshot(&a_session)
            .await
            .unwrap()
            .unwrap()
            .has_unsettled_input
    );

    report(&ingest, &a_session, runtime, turn, EventType::TurnFailed).await;
    service
        .register_failures()
        .await
        .unwrap()
        .catch_up()
        .await
        .unwrap();
    let chat = service.chat(a).await.unwrap();
    assert!(chat.messages.iter().all(|m| !m.no_reply));
    assert!(
        chat.notices
            .iter()
            .any(|n| n.kind == "bot.generation_failed")
    );
    let notice = chat
        .notices
        .iter()
        .find(|n| n.kind == "turn.failed")
        .unwrap();
    assert_eq!(notice.turn_id.as_deref(), Some(turn.as_str()));
    assert_eq!(
        chat.messages
            .iter()
            .find(|message| message.id == wake.id)
            .unwrap()
            .status,
        MessageStatus::Normal
    );
    service.send(a, "wake after failure").await.unwrap();
    assert_eq!(
        control
            .queries()
            .list_turns(&a_session)
            .await
            .unwrap()
            .len(),
        2
    );

    let reply = |session: &str, text: &str| ReplyRequest {
        session_id: session.into(),
        input: Reply {
            topic_summary: None,
            todo: false,
            resolve_todos: vec![],
            thread: ReplyThread::None,
            attach_user_messages: vec![],
            message: text.into(),
        },
    };
    assert!(service.resolve(&a_session).await.is_ok());
    {
        let environments = client.environments.lock().unwrap();
        assert_ne!(
            environments[&a_session]["PONTIA_SESSION_TOKEN"],
            environments[&b_session]["PONTIA_SESSION_TOKEN"]
        );
    }
    assert!(
        service
            .send_to_user(reply("foreign", "must not show"))
            .await
            .is_err()
    );
    let mut updates = service.subscribe(a);
    service
        .send_to_user(reply(&a_session, "Complete\nreply"))
        .await
        .unwrap();
    assert!(matches!(
        updates.recv().await.unwrap(),
        ConversationUpdate::Typing
    ));
    assert!(matches!(
        updates.recv().await.unwrap(),
        ConversationUpdate::Message { message } if message.content == "Complete\nreply"
    ));
    let chat = service.chat(a).await.unwrap();
    assert_eq!(chat.messages.last().unwrap().content, "Complete\nreply");

    let restarted = test_conversation(control.clone()).await;
    assert_eq!(restarted.chat(a).await.unwrap().status, WorkStatus::Idle);
    service
        .send_to_user(reply(&a_session, "Done"))
        .await
        .unwrap();
    assert_eq!(service.chat(a).await.unwrap().status, WorkStatus::Idle);
    assert_eq!(service.chat(b).await.unwrap().messages.len(), 1);

    let a_handoff = instructions(&control, &a_session).await;
    let b_handoff = instructions(&control, &b_session).await;
    assert!(a_handoff.contains("historical failure"));
    assert!(!a_handoff.contains("wake A"));
    assert!(!b_handoff.contains("historical failure"));
    let delivered = client.inputs.lock().unwrap().len();
    let recovered = test_conversation(control).await;
    let chat = recovered.chat(a).await.unwrap();
    assert_eq!(chat.messages[0].status, MessageStatus::Failed);
    assert_eq!(client.inputs.lock().unwrap().len(), delivered);
    let inputs = client.inputs.lock().unwrap();
    assert_eq!(
        inputs[0].input,
        format!(
            "<source type=\"user\" message_id=\"{}\" />\n\nwake A",
            wake.id
        )
    );
    assert_eq!(inputs[0].session_id, a_session);
    assert_eq!(inputs[1].session_id, b_session);
    assert!(
        inputs
            .iter()
            .all(|input| !input.input.contains("historical failure"))
    );
}

#[tokio::test]
async fn failed_messages_show_processing_only_after_a_successful_retry() {
    let (_root, _pool, _client, _control, service) = fixture().await;
    let bot = service
        .records()
        .create(bot_configuration("Bot", "missing/model"))
        .await
        .unwrap();
    let failed = service.send(&bot.bot_id, "hello").await.unwrap().message;
    assert_eq!(failed.status, MessageStatus::Failed);
    assert!(service.chat(&bot.bot_id).await.unwrap().status != WorkStatus::Processing);

    service
        .records()
        .update(&bot.bot_id, bot_configuration("Bot", MODEL))
        .await
        .unwrap();
    service.retry(&bot.bot_id, &failed.id).await.unwrap();
    assert!(service.chat(&bot.bot_id).await.unwrap().status == WorkStatus::Processing);
}

#[tokio::test]
async fn unavailable_session_is_replaced_and_the_input_redelivered() {
    let (_root, _pool, client, control, service) = fixture().await;
    let bot = service
        .records()
        .create(bot_configuration("Bot", MODEL))
        .await
        .unwrap();
    let id = bot.bot_id;
    let current = || async { service.records().get(&id).await.unwrap().current_session_id };
    let terminated = |session: String| {
        let control = control.clone();
        async move {
            control
                .queries()
                .session_snapshot(&session)
                .await
                .unwrap()
                .unwrap()
                .runtimes
                .iter()
                .all(|runtime| !GenericRuntimeManager.is_alive(&runtime.runtime_id))
        }
    };
    service.send(&id, "wake").await.unwrap();
    let broken = current().await.unwrap();
    client.unavailable.lock().unwrap().insert(broken.clone());

    let sent = service.send(&id, "after corruption").await.unwrap().message;
    assert_eq!(sent.status, MessageStatus::Normal);
    let replacement = current().await.unwrap();
    assert_ne!(replacement, broken);
    assert!(terminated(broken).await);
    let last = client.inputs.lock().unwrap().last().unwrap().clone();
    assert_eq!(last.session_id, replacement);
    assert!(last.input.ends_with("after corruption"));

    client
        .unavailable
        .lock()
        .unwrap()
        .insert(replacement.clone());
    finish(&control, &replacement, EventType::TurnCompleted).await;
    service
        .deliver_input(&id, "<source type=\"system_notification\" />\n\nRecovered")
        .await
        .unwrap();
    let notified = current().await.unwrap();
    assert_ne!(notified, replacement);
    assert!(terminated(replacement).await);
    let last = client.inputs.lock().unwrap().last().unwrap().clone();
    assert_eq!(last.session_id, notified);
    assert!(last.input.ends_with("Recovered"));
}

#[tokio::test]
async fn unavailable_replacement_session_fails_the_input_without_another_rebuild() {
    let (_root, _pool, client, _control, service) = fixture().await;
    let bot = service
        .records()
        .create(bot_configuration("Bot", MODEL))
        .await
        .unwrap();
    let id = bot.bot_id;
    service.send(&id, "wake").await.unwrap();
    *client.all_unavailable.lock().unwrap() = true;
    let launches = client.session_modes.lock().unwrap().len();

    let failed = service.send(&id, "still broken").await.unwrap().message;
    assert_eq!(failed.status, MessageStatus::Failed);
    assert_eq!(client.session_modes.lock().unwrap().len(), launches + 1);
}

#[tokio::test]
async fn unsupported_input_keeps_the_current_bot_session() {
    let (_root, _pool, client, control, service) = fixture().await;
    let (id, session) = bot(&service).await;
    finish(&control, &session, EventType::TurnCompleted).await;
    *client.reject_tasks.lock().unwrap() = true;
    let launches = client.session_modes.lock().unwrap().len();

    let failed = service
        .send(&id, "unsupported input")
        .await
        .unwrap()
        .message;
    assert_eq!(failed.status, MessageStatus::Failed);
    assert_eq!(client.session_modes.lock().unwrap().len(), launches);
    assert_eq!(
        service.records().get(&id).await.unwrap().current_session_id,
        Some(session)
    );
}

#[tokio::test]
async fn memory_support_alone_cannot_start_a_bot_session() {
    let (_root, _pool, client, _control, service) = fixture().await;
    *client.reject_bot_mode.lock().unwrap() = true;
    assert!(client.supports_mode("default", pontia_core::SessionMode::Memory));
    assert!(!service.supports_bot_client("generic", "default"));
    let bot = service
        .records()
        .create(bot_configuration("Bot", MODEL))
        .await
        .unwrap();
    let failed = service.send(&bot.bot_id, "wake").await.unwrap().message;
    assert_eq!(failed.status, MessageStatus::Failed);
    assert!(client.session_modes.lock().unwrap().is_empty());
}

#[tokio::test]
async fn unavailable_client_keeps_the_current_session() {
    let (_root, _pool, client, _control, service) = fixture().await;
    let bot = service
        .records()
        .create(bot_configuration("Bot", MODEL))
        .await
        .unwrap();
    let id = bot.bot_id;
    service.send(&id, "wake").await.unwrap();
    let session = service.records().get(&id).await.unwrap().current_session_id;
    *client.all_unavailable.lock().unwrap() = true;
    *client.reject_bot_mode.lock().unwrap() = true;
    let launches = client.session_modes.lock().unwrap().len();

    let failed = service.send(&id, "client removed").await.unwrap().message;
    assert_eq!(failed.status, MessageStatus::Failed);
    assert_eq!(client.session_modes.lock().unwrap().len(), launches);
    assert_eq!(
        service.records().get(&id).await.unwrap().current_session_id,
        session
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn processing_shows_until_the_bot_answers_or_its_turn_ends() {
    let (_root, _pool, client, control, service) = fixture().await;
    let bot = service
        .records()
        .create(bot_configuration("Bot", MODEL))
        .await
        .unwrap();
    let id = bot.bot_id.clone();
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, released) = std::sync::mpsc::channel();
    *client.launch_gate.lock().unwrap() = Some((entered, released));
    let sender = service.clone();
    let target = id.clone();
    let sending = tokio::spawn(async move { sender.send(&target, "first").await.unwrap() });
    waiting.await.unwrap();
    assert!(service.chat(&id).await.unwrap().status == WorkStatus::Processing);
    release.send(()).unwrap();
    sending.await.unwrap();
    assert!(service.chat(&id).await.unwrap().status == WorkStatus::Processing);

    let session = service
        .records()
        .get(&id)
        .await
        .unwrap()
        .current_session_id
        .unwrap();
    let reply = |text: &str| ReplyRequest {
        session_id: session.clone(),
        input: Reply {
            topic_summary: None,
            todo: false,
            resolve_todos: vec![],
            thread: ReplyThread::None,
            attach_user_messages: vec![],
            message: text.into(),
        },
    };
    service.send_to_user(reply("Hi")).await.unwrap();
    assert!(service.chat(&id).await.unwrap().status != WorkStatus::Processing);

    service.send(&id, "second").await.unwrap();
    assert!(service.chat(&id).await.unwrap().status == WorkStatus::Processing);
    service.send_to_user(reply("On it")).await.unwrap();
    assert!(service.chat(&id).await.unwrap().status != WorkStatus::Processing);
    service.send(&id, "third").await.unwrap();
    let chat = service.chat(&id).await.unwrap();
    assert!(chat.status == WorkStatus::Processing);

    service.send_to_user(reply("Still checking")).await.unwrap();
    assert!(service.chat(&id).await.unwrap().status != WorkStatus::Processing);

    service.send_to_user(reply("Done")).await.unwrap();
    service.send(&id, "fourth").await.unwrap();
    assert!(service.chat(&id).await.unwrap().status == WorkStatus::Processing);
    finish(&control, &session, EventType::TurnCompleted).await;
    assert!(service.chat(&id).await.unwrap().status != WorkStatus::Processing);
}

#[tokio::test]
async fn busy_bot_without_steering_queues_follow_up_input() {
    let (_root, _pool, client, control, service) = fixture().await;
    let bot = service
        .records()
        .create(bot_configuration("Bot", MODEL))
        .await
        .unwrap();
    service.send(&bot.bot_id, "first").await.unwrap();
    *client.steer.lock().unwrap() = Some(false);

    let delivery = service
        .deliver_input(&bot.bot_id, "follow up")
        .await
        .unwrap();
    assert_eq!(serde_json::to_value(delivery).unwrap(), "queued");
    assert_eq!(client.inputs.lock().unwrap().len(), 1);
    let session = service
        .records()
        .get(&bot.bot_id)
        .await
        .unwrap()
        .current_session_id
        .unwrap();
    let messages = control
        .inbox_commands()
        .list_messages(&session)
        .await
        .unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(
        service.chat(&bot.bot_id).await.unwrap().status,
        WorkStatus::Processing
    );
}

async fn instructions(control: &AgentControl, session: &str) -> String {
    pontia_agent_control::SessionInstructionsService::new(control.db())
        .session_instructions(session)
        .await
        .unwrap()
        .unwrap()["system"]
        .as_str()
        .unwrap()
        .to_owned()
}

struct ExitReporter(tokio::task::JoinHandle<()>);
impl Drop for ExitReporter {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn report_exits(control: &AgentControl) -> ExitReporter {
    let control = control.clone();
    ExitReporter(tokio::spawn(async move {
        loop {
            for session in control.queries().list_owned_sessions("bot").await.unwrap() {
                let snapshot = control
                    .queries()
                    .session_snapshot(&session)
                    .await
                    .unwrap()
                    .unwrap();
                if snapshot.state != "exited" {
                    for runtime in &snapshot.runtimes {
                        if !GenericRuntimeManager.is_alive(&runtime.runtime_id) {
                            control
                                .event_ingest_service()
                                .report_client_fact(
                                    &session,
                                    Some(&runtime.runtime_id),
                                    EventType::SessionExited,
                                    json!({"reason":"test runtime exited"}),
                                )
                                .await
                                .unwrap();
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }))
}

const BOT_CLIENT: pontia_agent_control::client_contract::AgentClientSpec =
    pontia_agent_control::client_contract::AgentClientSpec {
        capabilities: CAPABILITIES,
        ..pontia_agent_control::client_contract::TEST_SPEC
    };

type Fixture = (
    tempfile::TempDir,
    sqlx::SqlitePool,
    Arc<Client>,
    AgentControl,
    ConversationService,
);

async fn test_workflows(control: &AgentControl) -> pontia_workflow::WorkflowState {
    static WORKFLOWS: LazyLock<Mutex<HashMap<PathBuf, pontia_workflow::WorkflowState>>> =
        LazyLock::new(Mutex::default);
    let home = control.pontia_home().to_owned();
    let cached_workflows = { WORKFLOWS.lock().unwrap().get(&home).cloned() };
    match cached_workflows {
        Some(workflows) => workflows,
        None => {
            let workflows = pontia_workflow::WorkflowState::new(control.db(), control)
                .await
                .unwrap();
            WORKFLOWS
                .lock()
                .unwrap()
                .insert(home.clone(), workflows.clone());
            workflows
        }
    }
}

async fn test_conversation(control: AgentControl) -> ConversationService {
    let home = control.pontia_home().to_owned();
    let roots = vec![pontia_config::WorkspaceRootConfig {
        root_id: "projects".into(),
        label: "My projects".into(),
        path: home.join("projects").display().to_string(),
    }];
    let workflows = pontia_workflow::WorkflowQueryService::new(test_workflows(&control).await);
    ConversationService::new(control, roots).with_workflows(workflows)
}

async fn fixture() -> Fixture {
    fixture_with_client(&BOT_CLIENT).await
}

async fn fixture_with_client(
    spec: &'static pontia_agent_control::client_contract::AgentClientSpec,
) -> Fixture {
    fixture_with_clients(&[spec]).await
}

async fn fixture_with_clients(
    specs: &[&'static pontia_agent_control::client_contract::AgentClientSpec],
) -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite(&format!(
        "sqlite://{}",
        root.path().join("state.db").display()
    ))
    .await
    .unwrap();
    run_migrations(&pool).await.unwrap();
    let client = Arc::new(Client::default());
    let mut registry = ClientRegistry::default();
    for spec in specs {
        let mut registration = test_registration();
        registration.spec = spec;
        registration.configuration = Some(client.clone());
        registration.interactions = Some(client.clone());
        registration.session = Some(client.clone());
        registration.instructions = Some(client.clone());
        registry.register(registration);
    }
    for spec in specs {
        AgentClientService::new(pool.clone(), registry.clone())
            .save(spec.client_type, "default", true)
            .await
            .unwrap();
    }
    let control = AgentControl::builder(pool.clone(), root.path().to_owned())
        .managed_private_root(root.path().join("bot"))
        .managed_private_root(root.path().join("workspace"))
        .clients(registry)
        .build();
    let service = test_conversation(control.clone()).await;

    (root, pool, client, control, service)
}

use pontia_bot::helpers::{
    CreateHelper, HelperCommand, HelperLocation, HelperRequest, HelperService,
};

async fn bot(service: &ConversationService) -> (String, String) {
    let bot = service
        .records()
        .create(bot_configuration("Bot", MODEL))
        .await
        .unwrap();
    service.send(&bot.bot_id, "start").await.unwrap();
    let session = service
        .records()
        .get(&bot.bot_id)
        .await
        .unwrap()
        .current_session_id
        .unwrap();
    (bot.bot_id, session)
}

async fn helper(service: &HelperService, session: &str) -> String {
    let result = service
        .execute(HelperRequest {
            session_id: session.into(),
            command: HelperCommand::Create(CreateHelper {
                location: HelperLocation::Temporary("2026-11-20_task".into()),
                profile_id: "pi".into(),
                title: "Assigned work".into(),
                description: "assigned work".into(),
                message: "first assignment".into(),
            }),
        })
        .await
        .unwrap();
    assert_eq!(result["delivery"]["status"], "accepted");
    result["session_id"].as_str().unwrap().into()
}

async fn finish(control: &AgentControl, session: &str, event: EventType) {
    let snapshot = control
        .queries()
        .session_snapshot(session)
        .await
        .unwrap()
        .unwrap();
    let turn = control
        .queries()
        .list_turns(session)
        .await
        .unwrap()
        .last()
        .unwrap()
        .turn_id
        .clone();
    report(
        &control.event_ingest_service(),
        session,
        &snapshot.runtimes[0].runtime_id,
        &turn,
        EventType::TurnStarted,
    )
    .await;
    report(
        &control.event_ingest_service(),
        session,
        &snapshot.runtimes[0].runtime_id,
        &turn,
        event,
    )
    .await;
}

async fn report_compaction(
    control: &AgentControl,
    session: &str,
    terminal: EventType,
    terminal_payload: Value,
) {
    finish(control, session, EventType::TurnCompleted).await;
    let runtime = control
        .queries()
        .session_snapshot(session)
        .await
        .unwrap()
        .unwrap()
        .runtimes[0]
        .runtime_id
        .clone();
    let ingest = control.event_ingest_service();
    ingest
        .report_client_fact(
            session,
            Some(&runtime),
            EventType::SessionCompactionStarted,
            json!({"operation_id":"compact-operation", "trigger":"manual"}),
        )
        .await
        .unwrap();
    ingest
        .report_client_fact(session, Some(&runtime), terminal, terminal_payload)
        .await
        .unwrap();
}

async fn wait_for_exit(control: &AgentControl, session: &str) {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if control
                .queries()
                .get_session(session)
                .await
                .unwrap()
                .unwrap()
                .state
                == "exited"
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn helpers_are_isolated_reusable_and_reply_to_the_current_bot() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (a, a_session) = bot(&conversation).await;
    let (b, b_session) = bot(&conversation).await;
    let first = helper(&helpers, &a_session).await;
    let second = helper(&helpers, &a_session).await;
    assert_ne!(first, second);
    assert_eq!(helpers.list(&a).await.unwrap().len(), 2);
    assert!(helpers.list(&b).await.unwrap().is_empty());
    assert_eq!(
        conversation.resolve(&first).await.unwrap().role,
        pontia_bot::identity::BotRole::Helper
    );
    for caller in [&b_session, &second] {
        assert!(
            helpers
                .execute(HelperRequest {
                    session_id: caller.clone(),
                    command: HelperCommand::Send {
                        session_id: first.clone(),
                        message: "forbidden".into(),
                    }
                })
                .await
                .is_err()
        );
    }
    assert!(
        helpers
            .execute(HelperRequest {
                session_id: a_session.clone(),
                command: HelperCommand::Reply {
                    message: "forbidden".into()
                }
            })
            .await
            .is_err()
    );
    finish(&control, &first, EventType::TurnCompleted).await;
    assert_eq!(
        helpers
            .list(&a)
            .await
            .unwrap()
            .iter()
            .find(|session| session.session_id == first)
            .unwrap()
            .state,
        "idle"
    );
    let response = helpers
        .execute(HelperRequest {
            session_id: a_session.clone(),
            command: HelperCommand::Send {
                session_id: first.clone(),
                message: "second assignment".into(),
            },
        })
        .await
        .unwrap();
    assert_eq!(response["delivery"]["status"], "accepted");
    assert_eq!(control.queries().list_turns(&first).await.unwrap().len(), 2);
    finish(&control, &a_session, EventType::TurnCompleted).await;
    conversation
        .send(&a, "user input while helpers work")
        .await
        .unwrap();
    finish(&control, &a_session, EventType::TurnCompleted).await;
    helpers
        .execute(HelperRequest {
            session_id: first.clone(),
            command: HelperCommand::Reply {
                message: "report wakes idle Bot".into(),
            },
        })
        .await
        .unwrap();
    assert_eq!(
        control
            .queries()
            .list_turns(&a_session)
            .await
            .unwrap()
            .len(),
        3
    );
    control
        .session_commands()
        .terminate_session(&a_session)
        .await
        .unwrap();
    control
        .event_ingest_service()
        .report_client_fact(
            &a_session,
            Some(
                &control
                    .queries()
                    .session_snapshot(&a_session)
                    .await
                    .unwrap()
                    .unwrap()
                    .runtimes[0]
                    .runtime_id,
            ),
            EventType::SessionExited,
            json!({"reason":"test client exit"}),
        )
        .await
        .unwrap();
    helpers
        .execute(HelperRequest {
            session_id: second.clone(),
            command: HelperCommand::Reply {
                message: "new generation report".into(),
            },
        })
        .await
        .unwrap();
    let current = conversation
        .records()
        .get(&a)
        .await
        .unwrap()
        .current_session_id
        .unwrap();
    assert_ne!(current, a_session);
    {
        let inputs = client.inputs.lock().unwrap();
        let latest = inputs.last().unwrap();
        assert_eq!(latest.session_id, current);
        assert!(latest.input.contains(&second));
        assert!(latest.input.contains("new generation report"));
        assert!(inputs.iter().any(|input| input.session_id == first
            && input.input == "<source type=\"bot\" />\n\nsecond assignment"));
    }
    let handoff = instructions(&control, &current).await;
    assert!(handoff.contains(&first));
    assert!(handoff.contains(&second));
    assert!(!handoff.contains("report wakes idle Bot"));
    assert!(!handoff.contains("new generation report"));
    helpers
        .execute(HelperRequest {
            session_id: current,
            command: HelperCommand::Close {
                session_id: first.clone(),
            },
        })
        .await
        .unwrap();
    let runtime = control
        .queries()
        .session_snapshot(&first)
        .await
        .unwrap()
        .unwrap()
        .runtimes[0]
        .runtime_id
        .clone();
    assert!(
        !GenericRuntimeManager.is_alive(&runtime),
        "close must release the actual runtime before an exit observation"
    );
    control
        .event_ingest_service()
        .report_client_fact(
            &first,
            Some(
                &control
                    .queries()
                    .session_snapshot(&first)
                    .await
                    .unwrap()
                    .unwrap()
                    .runtimes[0]
                    .runtime_id,
            ),
            EventType::SessionExited,
            json!({"reason":"test client exit"}),
        )
        .await
        .unwrap();
    assert_eq!(helpers.list(&a).await.unwrap().len(), 1);
    let closed = control
        .queries()
        .get_session(&first)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(closed.state, "exited");
    assert!(
        !closed
            .runtimes
            .iter()
            .any(|runtime| runtime.state == "running")
    );
    assert_eq!(control.queries().list_turns(&first).await.unwrap().len(), 2);
}

#[tokio::test]
async fn helper_remains_addressable_when_first_delivery_fails_or_is_unknown() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let (bot_id, session) = bot(&conversation).await;
    let helpers = HelperService::new(control, conversation);
    for (task, status) in [("reject once", "failed"), ("uncertain once", "unknown")] {
        let response = helpers
            .execute(HelperRequest {
                session_id: session.clone(),
                command: HelperCommand::Create(CreateHelper {
                    location: HelperLocation::Temporary("2026-11-20_task".into()),
                    profile_id: "pi".into(),
                    title: "Assigned work".into(),
                    description: task.into(),
                    message: task.into(),
                }),
            })
            .await
            .unwrap();
        assert_eq!(response["delivery"]["status"], status);
        let id = response["session_id"].as_str().unwrap();
        assert!(
            helpers
                .list(&bot_id)
                .await
                .unwrap()
                .iter()
                .any(|helper| helper.session_id == id)
        );
        let inputs = client.inputs.lock().unwrap();
        let mut delivered = inputs.iter().filter(|input| input.session_id == id);
        let input = &delivered.next().unwrap().input;
        assert!(input.starts_with("<source type=\"bot\" />\n\n"));
        assert!(input.ends_with(&format!("\n\n{task}")));
        assert!(delivered.next().is_none());
    }
}

#[tokio::test]
async fn helper_instructions_are_truncated_and_persisted_after_successful_delivery() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control, conversation.clone());
    let (_bot_id, session) = bot(&conversation).await;
    let initial_summary = "始".repeat(500);
    let initial_message = format!(" \n{initial_summary}！\n");
    let response = helpers
        .execute(HelperRequest {
            session_id: session.clone(),
            command: HelperCommand::Create(CreateHelper {
                location: HelperLocation::Temporary("2026-11-30_instruction-summary".into()),
                profile_id: "pi".into(),
                title: "Assigned work".into(),
                description: "assigned work".into(),
                message: initial_message,
            }),
        })
        .await
        .unwrap();
    let helper = response["session_id"].as_str().unwrap();
    let stored: (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT initial_instruction_summary, last_instruction_summary, last_instruction_at
         FROM bot_helpers WHERE session_id = ?",
    )
    .bind(helper)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored, (initial_summary, None, None));

    let last_summary = "续".repeat(500);
    let result = helpers
        .execute(HelperRequest {
            session_id: session.clone(),
            command: HelperCommand::Send {
                session_id: helper.into(),
                message: format!("\n{last_summary}！ "),
            },
        })
        .await
        .unwrap();
    assert_eq!(result["delivery"]["status"], "accepted");
    let stored: (String, String) = sqlx::query_as(
        "SELECT last_instruction_summary, last_instruction_at
         FROM bot_helpers WHERE session_id = ?",
    )
    .bind(helper)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(stored.0, last_summary);
    time::OffsetDateTime::parse(&stored.1, &time::format_description::well_known::Rfc3339).unwrap();

    let result = helpers
        .execute(HelperRequest {
            session_id: session,
            command: HelperCommand::Send {
                session_id: helper.into(),
                message: "reject once".into(),
            },
        })
        .await
        .unwrap();
    assert_eq!(result["delivery"]["status"], "failed");
    let unchanged: (String, String) = sqlx::query_as(
        "SELECT last_instruction_summary, last_instruction_at
         FROM bot_helpers WHERE session_id = ?",
    )
    .bind(helper)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(unchanged, stored);
}

#[tokio::test]
async fn helper_delivery_results_are_not_retried_and_failed_reports_survive_restart() {
    let (root, pool, client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (bot_id, session) = bot(&conversation).await;
    let helper = helper(&helpers, &session).await;
    finish(&control, &session, EventType::TurnCompleted).await;
    let summary_limit = "好".repeat(500);
    let long_reply = format!("{summary_limit}！");
    for (message, expected, expected_summary) in [
        (long_reply.as_str(), "accepted", summary_limit.as_str()),
        ("reject once", "failed", "reject once"),
        ("uncertain once", "unknown", "uncertain once"),
    ] {
        for (caller, command) in [
            (
                session.clone(),
                HelperCommand::Send {
                    session_id: helper.clone(),
                    message: message.into(),
                },
            ),
            (
                helper.clone(),
                HelperCommand::Reply {
                    message: message.into(),
                },
            ),
        ] {
            let expected_input = if caller == session {
                format!("<source type=\"bot\" />\n\n{message}")
            } else {
                format!("<source type=\"helper\" session_id=\"{helper}\" />\n\n{message}")
            };
            let before = client.inputs.lock().unwrap().len();
            let result = helpers
                .execute(HelperRequest {
                    session_id: caller,
                    command,
                })
                .await
                .unwrap();
            assert_eq!(result["delivery"]["status"], expected);
            let inputs = client.inputs.lock().unwrap();
            assert_eq!(inputs.len(), before + 1);
            assert_eq!(inputs.last().unwrap().input, expected_input);
        }
        if expected == "accepted" {
            finish(&control, &session, EventType::TurnCompleted).await;
        }
        let (summary, at): (String, String) = sqlx::query_as(
            "SELECT last_reply_summary, last_reply_at FROM bot_helpers WHERE session_id = ?",
        )
        .bind(&helper)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(summary, expected_summary);
        let at = time::OffsetDateTime::parse(&at, &time::format_description::well_known::Rfc3339)
            .unwrap();
        assert_eq!(at.offset(), time::UtcOffset::UTC);
    }
    finish(&control, &session, EventType::TurnCompleted).await;
    *client.blocked.lock().unwrap() = Some(session.clone());
    helpers
        .notification_delivery()
        .deliver_pending()
        .await
        .unwrap();
    let pending: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM bot_notifications WHERE delivered = 0")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(pending, 2);
    let original_count = client
        .inputs
        .lock()
        .unwrap()
        .iter()
        .filter(|input| input.input.starts_with("<source type=\"helper\""))
        .count();
    let reopened = connect_sqlite(&format!(
        "sqlite://{}",
        root.path().join("state.db").display()
    ))
    .await
    .unwrap();
    let recovered_control = AgentControl::builder(reopened, root.path().to_path_buf())
        .managed_private_root(root.path().join("bot"))
        .managed_private_root(root.path().join("workspace"))
        .clients(control.clients())
        .build();
    let recovered = HelperService::new(
        recovered_control.clone(),
        test_conversation(recovered_control).await,
    );
    *client.blocked.lock().unwrap() = None;
    let mut delivery = recovered.notification_delivery();
    delivery.deliver_pending().await.unwrap();
    finish(&control, &session, EventType::TurnCompleted).await;
    control
        .inbox_commands()
        .drain_inbox(&session)
        .await
        .unwrap();
    let pending: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM bot_notifications WHERE delivered = 0")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(pending, 0);
    let delivered = client.inputs.lock().unwrap().len();
    delivery.deliver_pending().await.unwrap();
    assert_eq!(client.inputs.lock().unwrap().len(), delivered);
    {
        let inputs = client.inputs.lock().unwrap();
        assert_eq!(
            inputs
                .iter()
                .filter(|input| input.input.starts_with("<source type=\"helper\""))
                .count(),
            original_count
        );
        for (status, reason) in [("failed", "rejected"), ("unknown", "acknowledgement lost")] {
            assert!(inputs.iter().any(|input| {
                input.session_id == session
                    && input
                        .input
                        .starts_with("<source type=\"system_notification\"")
                    && input.input.contains(&helper)
                    && input.input.contains(status)
                    && input.input.contains(reason)
            }));
        }
    }
    assert_eq!(conversation.chat(&bot_id).await.unwrap().messages.len(), 1);
}

async fn helper_cursor(pool: &sqlx::SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT cursor_position FROM event_subscriptions WHERE subscriber_id = 'bot.helper_notifications'")
        .fetch_one(pool).await.unwrap()
}

async fn report_exit(control: &AgentControl, session: &str, reason: &str) {
    let runtime = control
        .queries()
        .session_snapshot(session)
        .await
        .unwrap()
        .unwrap()
        .runtimes[0]
        .runtime_id
        .clone();
    control
        .event_ingest_service()
        .report_client_fact(
            session,
            Some(&runtime),
            EventType::SessionExited,
            json!({"reason":reason}),
        )
        .await
        .unwrap();
}

async fn helper_event_time(pool: &sqlx::SqlitePool, session: &str, kind: &str) -> String {
    sqlx::query_scalar("SELECT occurred_at FROM events WHERE session_id = ? AND event_type = ?")
        .bind(session)
        .bind(kind)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn helper_notifications(pool: &sqlx::SqlitePool, session: &str) -> Vec<String> {
    sqlx::query_scalar("SELECT content FROM bot_notifications WHERE source_session_id = ?")
        .bind(session)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn helper_subscription_filters_application_and_event_type() {
    let (_root, pool, _, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, session) = bot(&conversation).await;
    let foreign = helper(&helpers, &session).await;
    let owned = helper(&helpers, &session).await;
    sqlx::query("UPDATE sessions SET application_id = 'workflow' WHERE session_id = ?")
        .bind(&foreign)
        .execute(&pool)
        .await
        .unwrap();
    finish(&control, &foreign, EventType::TurnFailed).await;
    finish(&control, &owned, EventType::TurnCompleted).await;
    let snapshot = control
        .queries()
        .session_snapshot(&owned)
        .await
        .unwrap()
        .unwrap();
    control
        .event_ingest_service()
        .ingest_pontia_event(pontia_agent_control::PontiaEvent::new(
            &owned,
            None,
            pontia_agent_control::PontiaEventSource::RuntimeManager,
            "generic",
            pontia_agent_control::PontiaEventType::SessionError,
            json!({"reason":"test failure", "runtime_id":snapshot.runtimes[0].runtime_id}),
        ))
        .await
        .unwrap();
    sqlx::query("INSERT INTO events(event_id,session_id,event_type,source,client_type,payload,occurred_at)
        VALUES('helper-dispatch',?,'turn.dispatch_failed','pontia','generic',?,strftime('%Y-%m-%dT%H:%M:%fZ','now'))")
        .bind(&owned)
        .bind(json!({"failure":{"category":"protocol","summary":"Dispatch rejected","code":"rpc_error"}}).to_string())
        .execute(&pool).await.unwrap();
    let events = helpers.register_events().await.unwrap();
    events.catch_up().await.unwrap();
    let notices: Vec<(String, String)> =
        sqlx::query_as("SELECT source_session_id, content FROM bot_notifications")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(notices.len(), 3);
    assert!(notices.iter().all(|(session, _)| session == &owned));
    for (kind, title, details) in [
        ("turn.completed", "Helper turn completed (idle).", ""),
        (
            "session.error",
            "Helper failure observed.",
            "\nSummary: test failure\nCode: test failure",
        ),
        (
            "turn.dispatch_failed",
            "Helper failure observed.",
            "\nSummary: Dispatch rejected\nCode: rpc_error",
        ),
    ] {
        let time = helper_event_time(&pool, &owned, kind).await;
        let expected = format!("{title}\nEvent: {kind}\nOccurred at: {time}{details}");
        assert!(
            notices.iter().any(|(_, content)| content == &expected),
            "{notices:?}"
        );
    }
    conversation
        .register_failures()
        .await
        .unwrap()
        .catch_up()
        .await
        .unwrap();
    assert!(
        conversation
            .chat(&conversation.require_bot(&session).await.unwrap().bot_id)
            .await
            .unwrap()
            .notices
            .is_empty()
    );
    assert_eq!(
        helper_cursor(&pool).await,
        control.events().current_head_position().await.unwrap()
    );
}

#[tokio::test]
async fn helper_turn_completion_notifies_main_once_across_event_replay() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, main) = bot(&conversation).await;
    let worker = helper(&helpers, &main).await;
    let events = helpers.register_events().await.unwrap();
    finish(&control, &main, EventType::TurnCompleted).await;
    finish(&control, &worker, EventType::TurnCompleted).await;
    events.catch_up().await.unwrap();
    let mut delivery = helpers.notification_delivery();
    delivery.deliver_pending().await.unwrap();
    let count = {
        let inputs = client.inputs.lock().unwrap();
        let notice = inputs.last().unwrap();
        assert_eq!(notice.session_id, main);
        assert!(notice.input.starts_with(&format!(
            "<source type=\"system_notification\" helper_session_id=\"{worker}\" />"
        )));
        assert!(notice.input.contains("idle"));
        inputs.len()
    };

    sqlx::query("UPDATE event_subscriptions SET cursor_position = 0 WHERE subscriber_id = 'bot.helper_notifications'")
        .execute(&pool).await.unwrap();
    events.catch_up().await.unwrap();
    delivery.deliver_pending().await.unwrap();
    assert_eq!(helper_notifications(&pool, &worker).await.len(), 1);
    assert_eq!(client.inputs.lock().unwrap().len(), count);
}

#[tokio::test]
async fn bot_closed_helper_completion_and_exit_do_not_notify_its_bot() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, bot_session) = bot(&conversation).await;
    let helper = helper(&helpers, &bot_session).await;
    let events = helpers.register_events().await.unwrap();
    events.catch_up().await.unwrap();

    helpers
        .execute(HelperRequest {
            session_id: bot_session,
            command: HelperCommand::Close {
                session_id: helper.clone(),
            },
        })
        .await
        .unwrap();
    let request = control
        .queries()
        .latest_event(&helper, EventType::SessionExitRequested)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(request["origin"], "application");
    assert_eq!(request["application_id"], "bot");
    finish(&control, &helper, EventType::TurnCompleted).await;
    report_exit(&control, &helper, "management_exit").await;
    events.catch_up().await.unwrap();

    let completed: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM events WHERE session_id = ? AND event_type = 'turn.completed'",
    )
    .bind(&helper)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(completed, 1);
    assert!(helper_notifications(&pool, &helper).await.is_empty());
}

const INTERRUPT_CLIENT: pontia_agent_control::client_contract::AgentClientSpec =
    pontia_agent_control::client_contract::AgentClientSpec {
        capabilities: AgentClientCapabilities {
            interrupt: true,
            ..CAPABILITIES
        },
        ..BOT_CLIENT
    };

#[tokio::test]
async fn helper_interrupt_requests_and_observed_interruptions_notify_independently() {
    use pontia_agent_control::CommandOrigin;

    let (_root, pool, _, control, conversation) = fixture_with_client(&INTERRUPT_CLIENT).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, main) = bot(&conversation).await;
    let events = helpers.register_events().await.unwrap();
    for (origin, expected_requests) in [
        (CommandOrigin::ExternalApi, 1),
        (CommandOrigin::System, 0),
        (CommandOrigin::application("workflow"), 0),
    ] {
        let worker = helper(&helpers, &main).await;
        control
            .turn_commands()
            .with_origin(origin)
            .interrupt_current_turn(&worker)
            .await
            .unwrap();
        events.catch_up().await.unwrap();
        assert_eq!(
            helper_notifications(&pool, &worker).await.len(),
            expected_requests
        );

        finish(&control, &worker, EventType::TurnInterrupted).await;
        events.catch_up().await.unwrap();
        assert_eq!(
            helper_notifications(&pool, &worker).await.len(),
            expected_requests + 1
        );
    }
}

#[tokio::test]
async fn bot_closed_helper_interrupt_request_and_interruption_do_not_notify() {
    let (_root, pool, _, control, conversation) = fixture_with_client(&INTERRUPT_CLIENT).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, main) = bot(&conversation).await;
    let worker = helper(&helpers, &main).await;
    let events = helpers.register_events().await.unwrap();
    helpers
        .execute(HelperRequest {
            session_id: main,
            command: HelperCommand::Close {
                session_id: worker.clone(),
            },
        })
        .await
        .unwrap();
    control
        .turn_commands()
        .with_origin(pontia_agent_control::CommandOrigin::ExternalApi)
        .interrupt_current_turn(&worker)
        .await
        .unwrap();
    finish(&control, &worker, EventType::TurnInterrupted).await;
    events.catch_up().await.unwrap();
    assert!(helper_notifications(&pool, &worker).await.is_empty());
}

#[tokio::test]
async fn only_external_exit_requests_notify_before_helper_exit() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, bot_session) = bot(&conversation).await;
    let events = helpers.register_events().await.unwrap();
    for origin in [
        pontia_agent_control::CommandOrigin::System,
        pontia_agent_control::CommandOrigin::ExternalApi,
    ] {
        let external = matches!(origin, pontia_agent_control::CommandOrigin::ExternalApi);
        let id = helper(&helpers, &bot_session).await;
        let session = control
            .session_commands()
            .with_origin(origin)
            .terminate_session(&id)
            .await
            .unwrap();
        assert_ne!(session.state, "exited");
        events.catch_up().await.unwrap();
        let notices = helper_notifications(&pool, &id).await;
        assert_eq!(notices.len(), usize::from(external));
    }
}

#[tokio::test]
async fn externally_exited_helper_notifies_its_bot() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, bot_session) = bot(&conversation).await;
    let helper = helper(&helpers, &bot_session).await;
    let events = helpers.register_events().await.unwrap();
    events.catch_up().await.unwrap();
    report_exit(&control, &helper, "client_exit").await;
    events.catch_up().await.unwrap();

    let notices = helper_notifications(&pool, &helper).await;
    assert_eq!(notices.len(), 1);
    let time = helper_event_time(&pool, &helper, "session.exited").await;
    assert_eq!(
        notices[0],
        format!(
            "Helper session exited.\nEvent: session.exited\nOccurred at: {time}\nReason: client_exit"
        )
    );
}

#[tokio::test]
async fn external_exit_before_bot_close_still_notifies_its_bot() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, bot_session) = bot(&conversation).await;
    let helper = helper(&helpers, &bot_session).await;
    report_exit(&control, &helper, "client_exit").await;

    helpers
        .execute(HelperRequest {
            session_id: bot_session,
            command: HelperCommand::Close {
                session_id: helper.clone(),
            },
        })
        .await
        .unwrap();
    let events = helpers.register_events().await.unwrap();
    events.catch_up().await.unwrap();

    let notices = helper_notifications(&pool, &helper).await;
    assert_eq!(notices.len(), 1);
    assert!(notices[0].contains("session.exited"));
}

#[tokio::test]
async fn external_exit_after_failed_bot_close_still_notifies_its_bot() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, bot_session) = bot(&conversation).await;
    let helper = helper(&helpers, &bot_session).await;
    *client.fail_next_exit.lock().unwrap() = true;

    let close = helpers
        .execute(HelperRequest {
            session_id: bot_session,
            command: HelperCommand::Close {
                session_id: helper.clone(),
            },
        })
        .await;
    assert!(close.is_err());
    report_exit(&control, &helper, "client_exit").await;
    let events = helpers.register_events().await.unwrap();
    events.catch_up().await.unwrap();

    let notices = helper_notifications(&pool, &helper).await;
    assert_eq!(notices.len(), 1);
    assert!(notices[0].contains("session.exited"));
}

#[tokio::test]
async fn completed_helper_compaction_notifies_its_bot() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, bot_session) = bot(&conversation).await;
    let helper = helper(&helpers, &bot_session).await;
    finish(&control, &bot_session, EventType::TurnCompleted).await;
    report_compaction(
        &control,
        &helper,
        EventType::SessionCompactionCompleted,
        json!({
            "operation_id":"compact-operation",
            "trigger":"manual",
            "native_compaction_id":"native-compact",
            "tokens_before":1200,
            "tokens_after":300
        }),
    )
    .await;

    let events = helpers.register_events().await.unwrap();
    events.catch_up().await.unwrap();
    helpers
        .notification_delivery()
        .deliver_pending()
        .await
        .unwrap();

    finish(&control, &bot_session, EventType::TurnCompleted).await;
    control
        .inbox_commands()
        .drain_inbox(&bot_session)
        .await
        .unwrap();
    let time = helper_event_time(&pool, &helper, "session.compaction_completed").await;
    let inputs = client.inputs.lock().unwrap();
    let delivered = inputs
        .iter()
        .find(|input| input.input.contains("Event: session.compaction_completed"))
        .unwrap();
    assert_eq!(delivered.session_id, bot_session);
    assert_eq!(
        delivered.input,
        format!(
            "<source type=\"system_notification\" helper_session_id=\"{helper}\" />\n\nHelper compaction completed.\nEvent: session.compaction_completed\nOccurred at: {time}\nTrigger: manual\nTokens: 1200 -> 300"
        )
    );
}

#[tokio::test]
async fn failed_helper_compaction_notifies_its_bot_with_the_error() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, bot_session) = bot(&conversation).await;
    let helper = helper(&helpers, &bot_session).await;
    finish(&control, &bot_session, EventType::TurnCompleted).await;
    report_compaction(
        &control,
        &helper,
        EventType::SessionCompactionFailed,
        json!({
            "operation_id":"compact-operation",
            "trigger":"manual",
            "aborted":false,
            "error_message":"native compactor failed"
        }),
    )
    .await;

    let events = helpers.register_events().await.unwrap();
    events.catch_up().await.unwrap();
    helpers
        .notification_delivery()
        .deliver_pending()
        .await
        .unwrap();

    finish(&control, &bot_session, EventType::TurnCompleted).await;
    control
        .inbox_commands()
        .drain_inbox(&bot_session)
        .await
        .unwrap();
    let time = helper_event_time(&pool, &helper, "session.compaction_failed").await;
    let inputs = client.inputs.lock().unwrap();
    let delivered = inputs
        .iter()
        .find(|input| input.input.contains("Event: session.compaction_failed"))
        .unwrap();
    assert_eq!(delivered.session_id, bot_session);
    assert_eq!(
        delivered.input,
        format!(
            "<source type=\"system_notification\" helper_session_id=\"{helper}\" />\n\nHelper compaction failed.\nEvent: session.compaction_failed\nOccurred at: {time}\nTrigger: manual\nAborted: false\nError: native compactor failed"
        )
    );
}

#[tokio::test]
async fn non_helper_compaction_does_not_notify_a_bot() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, bot_session) = bot(&conversation).await;
    report_compaction(
        &control,
        &bot_session,
        EventType::SessionCompactionCompleted,
        json!({"operation_id":"compact-operation", "trigger":"manual"}),
    )
    .await;

    let events = helpers.register_events().await.unwrap();
    events.catch_up().await.unwrap();

    let notifications: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_notifications")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(notifications, 0);
}

#[tokio::test]
async fn reliable_helper_failures_are_durable_and_event_replay_does_not_duplicate_notices() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, session) = bot(&conversation).await;
    let helper = helper(&helpers, &session).await;
    let events = helpers.register_events().await.unwrap();
    events.catch_up().await.unwrap();
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_notifications")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(before, 0);
    finish(&control, &session, EventType::TurnCompleted).await;
    *client.blocked.lock().unwrap() = Some(session.clone());
    finish(&control, &helper, EventType::TurnFailed).await;
    let snapshot = control
        .queries()
        .session_snapshot(&helper)
        .await
        .unwrap()
        .unwrap();
    let turns = control.queries().list_turns(&helper).await.unwrap();
    report(
        &control.event_ingest_service(),
        &helper,
        &snapshot.runtimes[0].runtime_id,
        &turns.last().unwrap().turn_id,
        EventType::TurnFailed,
    )
    .await;
    events.catch_up().await.unwrap();
    assert_eq!(
        helper_cursor(&pool).await,
        control.events().current_head_position().await.unwrap()
    );
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM bot_notifications WHERE delivered = 0")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
    sqlx::query("UPDATE event_subscriptions SET cursor_position = 0 WHERE subscriber_id = 'bot.helper_notifications'")
        .execute(&pool)
        .await
        .unwrap();
    let mut delivery = helpers.notification_delivery();
    *client.blocked.lock().unwrap() = None;
    events.catch_up().await.unwrap();
    delivery.deliver_pending().await.unwrap();
    let contents: Vec<String> = sqlx::query_scalar("SELECT content FROM bot_notifications")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(contents.len(), 1);
    let content = &contents[0];
    let time = helper_event_time(&pool, &helper, "turn.failed").await;
    assert_eq!(
        content.as_str(),
        format!(
            "Helper failure observed.\nEvent: turn.failed\nOccurred at: {time}\nSummary: Turn failed"
        )
    );
    {
        let inputs = client.inputs.lock().unwrap();
        assert_eq!(
            inputs.last().unwrap().input,
            format!(
                "<source type=\"system_notification\" helper_session_id=\"{helper}\" />\n\n{content}"
            )
        );
    }
    for _ in 0..2 {
        control
            .event_ingest_service()
            .report_client_fact(
                &helper,
                Some(&snapshot.runtimes[0].runtime_id),
                EventType::SessionExited,
                json!({"reason":"quit"}),
            )
            .await
            .unwrap();
        events.catch_up().await.unwrap();
        delivery.deliver_pending().await.unwrap();
    }
    let notices: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM bot_notifications WHERE source_session_id=? AND delivered=1",
    )
    .bind(&helper)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(notices, 2);
}

#[tokio::test]
async fn failed_notification_delivery_waits_for_backoff_instead_of_retrying_immediately() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, session) = bot(&conversation).await;
    let helper = helper(&helpers, &session).await;
    finish(&control, &session, EventType::TurnCompleted).await;
    *client.blocked.lock().unwrap() = Some(session.clone());
    finish(&control, &helper, EventType::TurnFailed).await;
    let snapshot = control
        .queries()
        .session_snapshot(&helper)
        .await
        .unwrap()
        .unwrap();
    let turns = control.queries().list_turns(&helper).await.unwrap();
    report(
        &control.event_ingest_service(),
        &helper,
        &snapshot.runtimes[0].runtime_id,
        &turns.last().unwrap().turn_id,
        EventType::TurnFailed,
    )
    .await;
    let events = helpers.register_events().await.unwrap();
    let (stop, shutdown) = tokio::sync::watch::channel(false);
    let delivery = tokio::spawn(helpers.notification_delivery().run(shutdown.clone()));
    let subscription = tokio::spawn(async move { events.run(shutdown).await });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while client.notification_attempts.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    control
        .event_ingest_service()
        .report_client_fact(
            &helper,
            Some(&snapshot.runtimes[0].runtime_id),
            EventType::SessionExited,
            json!({"reason":"quit"}),
        )
        .await
        .unwrap();
    let head = control.events().current_head_position().await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while helper_cursor(&pool).await < head {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let pending = || {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM bot_notifications WHERE delivered = 0")
            .fetch_one(&pool)
    };
    assert_eq!(pending().await.unwrap(), 2);
    *client.blocked.lock().unwrap() = None;
    tokio::time::timeout(std::time::Duration::from_secs(15), async {
        while pending().await.unwrap() != 0 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    // Each failed attempt held both queued notifications until the retry deadline.
    // The first successful notice starts a Turn and the second stays in the Inbox.
    assert_eq!(
        control
            .inbox_commands()
            .list_messages(&session)
            .await
            .unwrap()
            .len(),
        1
    );
    let attempts = client.notification_attempts.lock().unwrap().clone();
    assert!(attempts.len() >= 2);
    for pair in attempts.windows(2) {
        assert!(pair[1] - pair[0] >= std::time::Duration::from_secs(2));
    }
    stop.send(true).unwrap();
    subscription.await.unwrap().unwrap();
    delivery.await.unwrap();
}

#[path = "conversation/system_notices.rs"]
mod system_notices;

fn profile(id: &str, model: &str, system_prompt: Option<&str>) -> UpsertAgentProfileRequest {
    UpsertAgentProfileRequest {
        use_yolo: false,
        profile_id: id.into(),
        name: id.into(),
        description: None,
        client_type: Some("generic".into()),
        client_key: Some("default".into()),
        model: Some(model.into()),
        reasoning_effort: None,
        system_prompt: system_prompt.map(Into::into),
    }
}

async fn create_helper(
    service: &HelperService,
    session: &str,
    profile_id: &str,
) -> std::result::Result<Value, pontia_bot::helpers::HelperError> {
    service
        .execute(HelperRequest {
            session_id: session.into(),
            command: HelperCommand::Create(CreateHelper {
                location: HelperLocation::Temporary("2026-11-20_task".into()),
                profile_id: profile_id.into(),
                title: "Assigned work".into(),
                description: "assigned work".into(),
                message: "task".into(),
            }),
        })
        .await
}

fn launched_model(client: &Client, session: &str) -> Option<String> {
    client.launched_models.lock().unwrap()[session].clone()
}

const HELPER_INSTRUCTIONS: &str = include_str!("../src/helpers/instructions.md");

#[test]
fn helper_create_request_requires_a_profile_id() {
    let request = json!({
        "session_id": "bot-session",
        "command": {"action": "create", "input": {
            "temporary": "task",
            "title": "Task",
            "description": "Task",
            "message": "Start"
        }}
    });

    assert!(serde_json::from_value::<HelperRequest>(request).is_err());
}

#[tokio::test]
async fn built_in_profile_helper_uses_yolo_and_the_client_default_model() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let (_, session) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation);

    let response = create_helper(&helpers, &session, "pi").await.unwrap();
    let helper = response["session_id"].as_str().unwrap();

    assert_eq!(launched_model(&client, helper), None);
    assert_eq!(
        client.session_modes.lock().unwrap()[helper],
        pontia_core::SessionMode::Yolo
    );
    assert_eq!(
        control
            .queries()
            .get_session(helper)
            .await
            .unwrap()
            .unwrap()
            .model,
        None
    );
}

#[tokio::test]
async fn helper_uses_yolo_when_a_custom_profile_overrides_a_builtin_id() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let (_, session) = bot(&conversation).await;
    control
        .agent_profiles()
        .create(profile("pi", MODEL, None), None)
        .await
        .unwrap();
    let helpers = HelperService::new(control, conversation);

    let response = create_helper(&helpers, &session, "pi").await.unwrap();
    let helper = response["session_id"].as_str().unwrap();

    assert_eq!(
        client.session_modes.lock().unwrap()[helper],
        pontia_core::SessionMode::Yolo
    );
}

#[tokio::test]
async fn helper_uses_yolo_even_when_disabled_in_the_custom_profile() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let (_, session) = bot(&conversation).await;
    control
        .agent_profiles()
        .create(profile("reviewer", MODEL, None), None)
        .await
        .unwrap();
    let helpers = HelperService::new(control, conversation);

    let response = create_helper(&helpers, &session, "reviewer").await.unwrap();
    let helper = response["session_id"].as_str().unwrap();

    assert_eq!(
        client.session_modes.lock().unwrap()[helper],
        pontia_core::SessionMode::Yolo
    );
}

#[tokio::test]
async fn bot_and_profile_efforts_must_be_offered_by_the_selected_model() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    let invalid = BotConfiguration {
        reasoning_effort: Some("missing".into()),
        ..bot_configuration("Bot", MODEL)
    };
    assert!(matches!(
        conversation.records().update(&id, invalid).await,
        Err(Error::Domain(_))
    ));
    assert!(
        conversation
            .records()
            .get(&id)
            .await
            .unwrap()
            .reasoning_effort
            .is_none()
    );
    let profiles = control.agent_profiles();
    profiles
        .create(profile("reviewer", MODEL, None), None)
        .await
        .unwrap();
    let update = |fields: Value| {
        let mut input = fields;
        input["profile_id"] = json!("reviewer");
        serde_json::from_value(
            json!({"session_id":session, "command":{"action":"update","input":input}}),
        )
        .unwrap()
    };
    assert!(matches!(
        conversation
            .profile_command(update(json!({"reasoning_effort":"missing"})))
            .await,
        Err(Error::Domain(_))
    ));
    for (fields, effort) in [
        (json!({"reasoning_effort":"high"}), Some("high")),
        (json!({"name":"Reviewer"}), Some("high")),
        (json!({"clear_reasoning_effort":true}), None),
    ] {
        conversation.profile_command(update(fields)).await.unwrap();
        assert_eq!(
            profiles
                .resolve_launch("reviewer")
                .await
                .unwrap()
                .reasoning_effort
                .as_deref(),
            effort
        );
    }
}

#[tokio::test]
async fn profile_commands_preserve_yolo_until_explicitly_disabled() {
    let (_root, _pool, _client, _control, service) = fixture().await;
    let (_, session) = bot(&service).await;
    let command =
        |command| serde_json::from_value(json!({"session_id":session,"command":command})).unwrap();
    let create = json!({"action":"create","input":{"profile_id":"writer","name":"Writer","description":"Write notes","client":{"client_type":"generic","client_key":"default"},"model":MODEL,"use_yolo":true}});
    assert_eq!(
        service.profile_command(command(create)).await.unwrap()["profile"]["use_yolo"],
        true
    );
    for (fields, expected) in [
        (json!({"name":"Editor"}), true),
        (json!({"use_yolo":false}), false),
    ] {
        let mut input = fields;
        input["profile_id"] = json!("writer");
        service
            .profile_command(command(json!({"action":"update","input":input})))
            .await
            .unwrap();
        let show = service
            .profile_command(command(
                json!({"action":"show","input":{"profile_id":"writer"}}),
            ))
            .await
            .unwrap();
        assert_eq!(show["profile"]["use_yolo"], expected);
        let list = service
            .profile_command(command(json!({"action":"list"})))
            .await
            .unwrap();
        let writer = list["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|profile| profile["profile_id"] == "writer")
            .unwrap();
        assert_eq!(writer["use_yolo"], expected);
    }
}

#[tokio::test]
async fn profile_commands_list_and_show_built_in_profiles() {
    let (_root, _pool, _client, _control, service) = fixture().await;
    let (_, session) = bot(&service).await;
    let command =
        |command| serde_json::from_value(json!({"session_id":session,"command":command})).unwrap();

    let list = service
        .profile_command(command(json!({"action":"list"})))
        .await
        .unwrap();
    let profile = list["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|profile| profile["profile_id"] == "pi")
        .unwrap();
    assert_eq!(profile["builtin"], true);
    assert_eq!(profile["model"], Value::Null);
    assert_eq!(profile["updated_at"], Value::Null);

    let show = service
        .profile_command(command(
            json!({"action":"show","input":{"profile_id":"pi"}}),
        ))
        .await
        .unwrap();
    assert_eq!(show["profile"]["profile_id"], "pi");
    assert_eq!(show["profile"]["builtin"], true);
    assert_eq!(show["profile"]["model"], Value::Null);
}

#[tokio::test]
async fn profile_commands_reject_updates_and_deletes_of_built_in_profiles() {
    let (_root, _pool, _client, control, service) = fixture().await;
    let (_, session) = bot(&service).await;
    let command =
        |command| serde_json::from_value(json!({"session_id":session,"command":command})).unwrap();

    let update = service
        .profile_command(command(json!({
            "action":"update",
            "input":{"profile_id":"pi","name":"Custom Pi"}
        })))
        .await
        .unwrap_err();
    assert!(matches!(update, Error::Domain(_)));

    let delete = service
        .profile_command(command(
            json!({"action":"delete","input":{"profile_id":"pi"}}),
        ))
        .await
        .unwrap_err();
    assert!(matches!(delete, Error::Domain(_)));
    assert!(control.agent_profiles().list().await.unwrap().is_empty());
    assert!(
        control
            .agent_profiles()
            .resolve("pi")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn profile_helper_uses_the_profile_launch_config_and_keeps_its_instruction_snapshot() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let profiles = control.agent_profiles();
    profiles
        .create(
            UpsertAgentProfileRequest {
                reasoning_effort: Some("high".into()),
                use_yolo: true,
                ..profile("specialist", MODEL, Some("Review only"))
            },
            None,
        )
        .await
        .unwrap();
    let mut changed = bot_configuration("changed", "missing/model");
    changed.client_key = "unconfigured".into();
    conversation.records().update(&id, changed).await.unwrap();
    let response = create_helper(&helpers, &session, "specialist")
        .await
        .unwrap();
    let target = response["session_id"].as_str().unwrap();
    assert_eq!(
        client.session_modes.lock().unwrap()[target],
        pontia_core::SessionMode::Yolo
    );
    assert_eq!(launched_model(&client, target), Some(MODEL.into()));
    assert_eq!(
        client.launched_efforts.lock().unwrap()[target].as_deref(),
        Some("high")
    );
    let binding = instructions(&control, target).await;
    let bot_prompt = instructions(&control, &session).await;
    let standalone = pontia_agent_control::standalone_session_instructions(control.pontia_home());
    let notice = pontia_agent_control::device_secrets_instruction(control.pontia_home());
    for prompt in [&binding, &bot_prompt] {
        assert!(!prompt.contains(&standalone));
        assert_eq!(prompt.matches(&notice).count(), 1);
    }
    assert_eq!(binding.matches("Review only").count(), 1);
    assert_eq!(binding.matches(HELPER_INSTRUCTIONS).count(), 1);
    profiles
        .update(
            "specialist",
            profile("specialist", MODEL, Some("Edited")),
            None,
        )
        .await
        .unwrap();
    assert_eq!(instructions(&control, target).await, binding);
}

#[path = "conversation/retrieval.rs"]
mod retrieval;

#[path = "conversation/dreaming.rs"]
mod dreaming;

#[path = "conversation/deletion.rs"]
mod deletion;

#[path = "conversation/generation.rs"]
mod generation;

#[path = "conversation/workspaces.rs"]
mod workspaces;

const NO_STEER_CLIENT: pontia_agent_control::client_contract::AgentClientSpec =
    pontia_agent_control::client_contract::AgentClientSpec {
        client_type: "no-steer",
        capabilities: AgentClientCapabilities {
            steer: false,
            ..CAPABILITIES
        },
        ..BOT_CLIENT
    };

async fn restart_bot(
    control: &AgentControl,
    conversation: &ConversationService,
    bot: &str,
) -> String {
    let current = conversation
        .records()
        .get(bot)
        .await
        .unwrap()
        .current_session_id
        .unwrap();
    let runtime = control
        .queries()
        .session_snapshot(&current)
        .await
        .unwrap()
        .unwrap()
        .runtimes[0]
        .runtime_id
        .clone();
    control
        .session_commands()
        .terminate_session(&current)
        .await
        .unwrap();
    control
        .event_ingest_service()
        .report_client_fact(
            &current,
            Some(&runtime),
            EventType::SessionExited,
            json!({"reason":"test client exited"}),
        )
        .await
        .unwrap();
    conversation.send(bot, "continue").await.unwrap();
    let next = conversation
        .records()
        .get(bot)
        .await
        .unwrap()
        .current_session_id
        .unwrap();
    assert_ne!(next, current);
    next
}

fn listed_profiles(handoff: &str) -> Vec<&str> {
    handoff
        .split("## Agent Presets\n")
        .nth(1)
        .unwrap()
        .split("## Helpers\n")
        .next()
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("- `"))
        .map(|line| line.strip_suffix('`').unwrap())
        .collect()
}

#[tokio::test]
async fn bot_handoff_lists_only_profiles_that_can_start_a_helper_at_each_launch() {
    let (_root, pool, _client, control, conversation) =
        fixture_with_clients(&[&BOT_CLIENT, &NO_STEER_CLIENT]).await;
    let (id, session) = bot(&conversation).await;
    assert!(listed_profiles(&instructions(&control, &session).await).is_empty());
    let profiles = control.agent_profiles();
    profiles
        .create(profile("reviewer", MODEL, Some("Review only")), None)
        .await
        .unwrap();
    profiles
        .create(profile("writer", MODEL, None), None)
        .await
        .unwrap();
    let mut no_steer = profile("no-steer", MODEL, None);
    no_steer.client_type = Some("no-steer".into());
    profiles.create(no_steer, None).await.unwrap();
    profiles
        .create(
            UpsertAgentProfileRequest {
                client_type: None,
                client_key: None,
                model: None,
                ..profile("no-defaults", MODEL, Some("Prompt only"))
            },
            None,
        )
        .await
        .unwrap();
    AgentClientService::new(control.db(), control.clients())
        .save("generic", "default-only", true)
        .await
        .unwrap();
    let mut no_yolo = profile("no-yolo", MODEL, None);
    no_yolo.client_key = Some("default-only".into());
    profiles.create(no_yolo, None).await.unwrap();
    let session = restart_bot(&control, &conversation, &id).await;
    let handoff = instructions(&control, &session).await;
    assert_eq!(listed_profiles(&handoff), ["reviewer", "writer"]);
    let list = conversation
        .profile_command(
            serde_json::from_value(json!({
                "session_id":session,"command":{"action":"list"}
            }))
            .unwrap(),
        )
        .await
        .unwrap();
    let summaries = list["profiles"].as_array().unwrap();
    assert_eq!(summaries.len(), 6);
    for summary in summaries {
        let id = summary["profile_id"].as_str().unwrap();
        assert_eq!(
            summary["available"],
            listed_profiles(&handoff).contains(&id)
        );
        assert_eq!(
            summary["unavailable_reason"].is_string(),
            !listed_profiles(&handoff).contains(&id)
        );
    }
    assert!(!handoff.contains("Review only"));

    let helpers = HelperService::new(control.clone(), conversation.clone());
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(matches!(
        create_helper(&helpers, &session, "no-yolo").await,
        Err(pontia_bot::helpers::HelperError::Control(
            Error::Unsupported(_)
        ))
    ));
    assert!(matches!(
        create_helper(&helpers, &session, "no-steer").await,
        Err(pontia_bot::helpers::HelperError::Control(
            Error::Unsupported(_)
        ))
    ));
    assert!(matches!(
        create_helper(&helpers, &session, "no-defaults").await,
        Err(pontia_bot::helpers::HelperError::Control(Error::Domain(_)))
    ));
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, before);
    let writer = create_helper(&helpers, &session, "writer").await.unwrap();
    assert_eq!(
        instructions(&control, writer["session_id"].as_str().unwrap()).await,
        format!(
            "{HELPER_INSTRUCTIONS}\n{}",
            pontia_agent_control::device_secrets_instruction(control.pontia_home())
        )
    );

    profiles.delete("writer", None).await.unwrap();
    profiles
        .create(profile("auditor", MODEL, None), None)
        .await
        .unwrap();
    assert_eq!(
        listed_profiles(&instructions(&control, &session).await),
        ["reviewer", "writer"]
    );
    let session = restart_bot(&control, &conversation, &id).await;
    assert_eq!(
        listed_profiles(&instructions(&control, &session).await),
        ["auditor", "reviewer"]
    );
}

#[tokio::test]
async fn profile_selected_from_a_handoff_launches_with_its_current_configuration() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let profiles = control.agent_profiles();
    profiles
        .create(profile("specialist", "previous/model", None), None)
        .await
        .unwrap();
    let (_, session) = bot(&conversation).await;
    assert_eq!(
        listed_profiles(&instructions(&control, &session).await),
        ["pi", "specialist"]
    );
    profiles
        .update(
            "specialist",
            profile("specialist", MODEL, Some("Specialist prompt")),
            None,
        )
        .await
        .unwrap();
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let response = create_helper(&helpers, &session, "specialist")
        .await
        .unwrap();
    let helper = response["session_id"].as_str().unwrap();
    assert_eq!(launched_model(&client, helper), Some(MODEL.into()));
    assert_eq!(
        instructions(&control, helper)
            .await
            .matches("Specialist prompt")
            .count(),
        1
    );
    profiles.delete("specialist", None).await.unwrap();
    profiles
        .create(profile("disabled", MODEL, None), None)
        .await
        .unwrap();
    AgentClientService::new(control.db(), control.clients())
        .save("generic", "default", false)
        .await
        .unwrap();
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(matches!(
        create_helper(&helpers, &session, "specialist").await,
        Err(pontia_bot::helpers::HelperError::Control(Error::NotFound(
            _
        )))
    ));
    assert!(matches!(
        create_helper(&helpers, &session, "disabled").await,
        Err(pontia_bot::helpers::HelperError::Control(Error::Conflict {
            code: "client_disabled",
            ..
        }))
    ));
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, before);
}

#[tokio::test]
async fn helper_rejects_missing_and_deleted_profiles_before_creating_a_session() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let (_, session) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation);
    let profiles = control.agent_profiles();
    profiles
        .create(profile("deleted", MODEL, None), None)
        .await
        .unwrap();
    profiles.delete("deleted", None).await.unwrap();
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    for profile_id in ["missing", "deleted"] {
        assert!(matches!(
            create_helper(&helpers, &session, profile_id).await,
            Err(pontia_bot::helpers::HelperError::Control(Error::NotFound(
                _
            )))
        ));
    }
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after, before);
}

#[path = "conversation/status.rs"]
mod status;

#[path = "conversation/compaction.rs"]
mod compaction;

#[path = "conversation/threads.rs"]
mod threads;

#[path = "conversation/quotes.rs"]
mod quotes;

#[path = "conversation/todos.rs"]
mod todos;

#[path = "conversation/topics.rs"]
mod topics;

#[path = "conversation/transfer.rs"]
mod transfer;

#[tokio::test]
async fn replacement_only_exposes_the_final_dispatch_failure() {
    let (_root, pool, client, control, service) = fixture().await;
    let (id, old) = bot(&service).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    client.unavailable.lock().unwrap().insert(old.clone());
    service.send(&id, "recover").await.unwrap();
    let subscription = service.register_failures().await.unwrap();
    subscription.catch_up().await.unwrap();
    assert!(service.chat(&id).await.unwrap().notices.is_empty());
    let current = service
        .records()
        .get(&id)
        .await
        .unwrap()
        .current_session_id
        .unwrap();
    assert_ne!(current, old);
    finish(&control, &current, EventType::TurnCompleted).await;
    *client.all_unavailable.lock().unwrap() = true;
    let failed = service.send(&id, "fail twice").await.unwrap().message;
    assert_eq!(failed.status, MessageStatus::Failed);
    subscription.catch_up().await.unwrap();
    let chat = service.chat(&id).await.unwrap();
    assert_eq!(chat.notices.len(), 1);
    assert_eq!(
        chat.notices[0].session_id,
        service.records().get(&id).await.unwrap().current_session_id
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM events WHERE event_type='turn.dispatch_failed'"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        3
    );
}
