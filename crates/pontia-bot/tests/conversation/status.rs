use super::*;
use pontia_bot::identity::BotRole;

fn run_generation_worker(
    conversation: &ConversationService,
) -> (
    tokio::sync::watch::Sender<bool>,
    tokio::task::JoinHandle<()>,
) {
    let (shutdown, stopped) = tokio::sync::watch::channel(false);
    let runner = tokio::spawn(conversation.clone().run_generations(stopped));
    (shutdown, runner)
}

async fn wait_for_reply_checks(pool: &sqlx::SqlitePool, expected: i64) {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_reply_checks")
                .fetch_one(pool)
                .await
                .unwrap();
            if count == expected {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

async fn stop_generation_worker(
    shutdown: tokio::sync::watch::Sender<bool>,
    runner: tokio::task::JoinHandle<()>,
) {
    shutdown.send(true).unwrap();
    runner.await.unwrap();
}

struct UnavailableStatusClient;

impl ClientSession for UnavailableStatusClient {
    fn provision<'a>(
        &'a self,
        _: EventIngestService,
        _: &'a Path,
        _: RuntimeStartRequest,
    ) -> ClientOperation<'a, Option<RuntimeStartResult>> {
        unreachable!()
    }
    fn start_turn<'a>(
        &'a self,
        _: EventIngestService,
        _: &'a ControlTarget,
        _: &'a InputPayload,
        _: Option<&'a str>,
    ) -> DeliveryOperation<'a, InputReceipt> {
        unreachable!()
    }
    fn exit<'a>(
        &'a self,
        _: EventIngestService,
        _: &'a ControlTarget,
        _: ClientExitMode,
    ) -> ClientOperation<'a, ClientExitOutcome> {
        unreachable!()
    }
    fn available<'a>(
        &'a self,
        _: pontia_agent_control::ClientControlStore,
        _: &'a str,
    ) -> ClientOperation<'a, bool> {
        unreachable!()
    }
    fn details<'a>(
        &'a self,
        _: pontia_agent_control::ClientControlStore,
        _: &'a str,
    ) -> ClientOperation<'a, ClientSessionDetails> {
        unreachable!()
    }
    fn capability_state<'a>(
        &'a self,
        _: pontia_agent_control::ClientControlStore,
        _: &'a str,
        _: &'a AgentClientCapabilities,
    ) -> ClientOperation<'a, pontia_agent_control::client_contract::SessionCapabilityState> {
        panic!("Work status must not probe a client")
    }
}

#[tokio::test]
async fn chat_and_timeline_keep_helper_status_without_client_probes() {
    let (root, pool, _client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let older = helper(&helpers, &session).await;
    let newer = helper(&helpers, &session).await;
    start(&control, &older).await;
    start(&control, &newer).await;
    answer(&conversation, &session).await;
    sqlx::query(
        "UPDATE sessions SET created_at='2026-01-01',title='Task' WHERE session_id IN (?,?)",
    )
    .bind(&older)
    .bind(&newer)
    .execute(&pool)
    .await
    .unwrap();
    let latest = [&older, &newer].into_iter().max().unwrap();
    sqlx::query("UPDATE sessions SET title='Latest task' WHERE session_id=?")
        .bind(latest)
        .execute(&pool)
        .await
        .unwrap();
    let expected = conversation.chat(&id).await.unwrap().status;
    assert_eq!(
        expected,
        WorkStatus::Working {
            title: "Latest task".into()
        }
    );

    let mut registration = test_registration();
    registration.session = Some(Arc::new(UnavailableStatusClient));
    let mut registry = ClientRegistry::default();
    registry.register(registration);
    let read_control = AgentControl::builder(pool.clone(), root.path().into())
        .clients(registry)
        .build();
    let reader = test_conversation(read_control).await;
    assert_eq!(reader.chat(&id).await.unwrap().status, expected);
    let page = serde_json::to_value(reader.timeline(&id, None, None, 50).await.unwrap()).unwrap();
    assert_eq!(page["status"], serde_json::to_value(expected).unwrap());

    // A missing title on the newest helper keeps the existing Idle result.
    sqlx::query("UPDATE sessions SET title=NULL WHERE session_id=?")
        .bind(latest)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(reader.chat(&id).await.unwrap().status, WorkStatus::Idle);
    sqlx::query("UPDATE sessions SET state='exited' WHERE session_id=?")
        .bind(latest)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        reader.chat(&id).await.unwrap().status,
        WorkStatus::Working {
            title: "Task".into()
        }
    );
}

pub(super) async fn answer(conversation: &ConversationService, session: &str) {
    conversation
        .send_to_user(ReplyRequest {
            session_id: session.into(),
            input: Reply {
                topic_summary: None,
                todo: false,
                resolve_todos: vec![],
                related_to: vec![],
                message: "Received".into(),
            },
        })
        .await
        .unwrap();
}

pub(super) async fn start(control: &AgentControl, session: &str) {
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
}

#[tokio::test]
async fn newest_busy_helper_follows_processing_and_retrieval_and_dreaming_do_not_count() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let older = helper(&helpers, &session).await;
    let newer = helper(&helpers, &session).await;
    start(&control, &older).await;
    start(&control, &newer).await;
    for (helper, title, date) in [
        (&older, "Older task", "2026-01-01T00:00:00Z"),
        (&newer, "Newer task", "2026-01-02T00:00:00Z"),
    ] {
        sqlx::query("UPDATE sessions SET title=?,created_at=? WHERE session_id=?")
            .bind(title)
            .bind(date)
            .bind(helper)
            .execute(&pool)
            .await
            .unwrap();
    }
    let retrieval = helpers
        .execute(HelperRequest {
            session_id: session.clone(),
            command: HelperCommand::Retrieve(pontia_bot::helpers::RetrieveMemories {
                message: "Find memories".into(),
                workspace_id: None,
            }),
        })
        .await
        .unwrap();
    start(&control, retrieval["session_id"].as_str().unwrap()).await;
    // Dreaming has device ownership and is never a Bot helper.
    sqlx::query("INSERT INTO sessions(session_id,client_type,state,title) VALUES ('dreaming','generic','busy','Dreaming')").execute(&pool).await.unwrap();
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Processing
    );
    answer(&conversation, &session).await;
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Working {
            title: "Newer task".into()
        }
    );
    assert_eq!(
        test_conversation(control.clone())
            .await
            .chat(&id)
            .await
            .unwrap()
            .status,
        WorkStatus::Working {
            title: "Newer task".into()
        }
    );
    finish(&control, &newer, EventType::TurnCompleted).await;
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Working {
            title: "Older task".into()
        }
    );
    finish(&control, &older, EventType::TurnCompleted).await;
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Idle
    );
}

#[tokio::test]
async fn helper_replies_and_system_notifications_process_until_answer_or_turn_end() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let worker = helper(&helpers, &session).await;
    finish(&control, &worker, EventType::TurnCompleted).await;
    answer(&conversation, &session).await;
    let mut updates = conversation.subscribe(&id);
    helpers
        .execute(HelperRequest {
            session_id: worker,
            command: HelperCommand::Reply {
                message: "Ready for review".into(),
            },
        })
        .await
        .unwrap();
    assert!(matches!(
        updates.recv().await.unwrap(),
        ConversationUpdate::Changed
    ));
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Processing
    );
    assert_eq!(
        test_conversation(control.clone())
            .await
            .chat(&id)
            .await
            .unwrap()
            .status,
        WorkStatus::Processing
    );
    finish(&control, &session, EventType::TurnCompleted).await;
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Idle
    );
    conversation
        .deliver_input(&id, "Source: System Notification\nWorkspace registered")
        .await
        .unwrap();
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Processing
    );
    answer(&conversation, &session).await;
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Idle
    );
    conversation
        .deliver_input(&id, "Source: System Notification\nAnother notification")
        .await
        .unwrap();
    finish(&control, &session, EventType::TurnFailed).await;
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Idle
    );
}

#[tokio::test]
async fn answered_bot_stays_busy_until_its_own_turn_ends_unless_a_helper_is_working() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    start(&control, &session).await;
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Processing
    );
    answer(&conversation, &session).await;
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Busy
    );
    let page =
        serde_json::to_value(conversation.timeline(&id, None, None, 50).await.unwrap()).unwrap();
    assert_eq!(page["status"], json!({"kind":"busy"}));

    let helpers = HelperService::new(control.clone(), conversation.clone());
    let worker = helper(&helpers, &session).await;
    start(&control, &worker).await;
    sqlx::query("UPDATE sessions SET title='Task' WHERE session_id=?")
        .bind(&worker)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Working {
            title: "Task".into()
        }
    );
    finish(&control, &worker, EventType::TurnCompleted).await;
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Busy
    );

    finish(&control, &session, EventType::TurnCompleted).await;
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Idle
    );
}

#[tokio::test]
async fn active_workflow_nodes_share_working_priority_with_helpers() {
    let (_root, pool, _client, _control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    answer(&conversation, &session).await;
    sqlx::raw_sql(
        "INSERT INTO workflows
             (workflow_id,title,cwd,state,initiator_session_id,target_kind,target_application_id,target_id,updated_at)
         VALUES
             ('workflow','Workflow title','/work','running','origin','application','bot',
              'placeholder','2026-01-01T10:00:00Z');
         INSERT INTO workflow_nodes
             (node_id,workflow_id,node_key,depends_on,step_index,phase,title,instructions,activating)
         VALUES
             ('workflow-node','workflow','build','[]',0,'Build','Build node','Work',1);",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE workflows SET target_id=? WHERE workflow_id='workflow'")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Working {
            title: "Build node".into()
        }
    );

    sqlx::query(
        "INSERT INTO sessions(session_id,client_type,state,title,created_at)
         VALUES ('helper','generic','busy','Helper task','2026-01-01T11:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO bot_helpers(reference,bot_id,session_id) VALUES (?,?,'helper')")
        .bind(BotRole::Helper.new_session_reference(&id))
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Working {
            title: "Helper task".into()
        }
    );

    sqlx::query(
        "INSERT INTO sessions(session_id,client_type,state,created_at)
         VALUES ('workflow-session','generic','idle','2026-01-01T12:00:00Z')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE workflow_nodes SET activating=0,session_id='workflow-session'
         WHERE node_id='workflow-node'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE sessions SET state='busy' WHERE session_id=?")
        .bind(&session)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Working {
            title: "Build node".into()
        }
    );

    conversation
        .deliver_input(&id, "Source: System Notification\nCheck Workflow")
        .await
        .unwrap();
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Processing
    );
}

#[tokio::test]
async fn helper_creation_rejects_missing_or_blank_titles_without_creating_sessions() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let (_, session) = bot(&conversation).await;
    let helpers = HelperService::new(control, conversation);
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut request = json!({"session_id":session,"command":{"action":"create","input":{"temporary":"task","profile_id":"pi","description":"Task","message":"Start"}}});
    assert!(serde_json::from_value::<HelperRequest>(request.clone()).is_err());
    for title in ["", "  "] {
        request["command"]["input"]["title"] = json!(title);
        let error = helpers
            .execute(serde_json::from_value(request.clone()).unwrap())
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            pontia_bot::helpers::HelperError::Control(Error::Domain(_))
        ));
    }
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(before, after);
}

#[tokio::test]
async fn accepted_input_stays_processing_before_the_native_turn_arrives_and_survives_restart() {
    use pontia_agent_control::client_contract::{
        AgentClientAdapter, AgentClientSpec, TurnLifecycleBehavior,
    };
    const NATIVE_TURNS: AgentClientSpec = AgentClientSpec {
        adapter: AgentClientAdapter {
            turn_lifecycle: TurnLifecycleBehavior::ClientManagedInteractive,
            ..BOT_CLIENT.adapter
        },
        ..BOT_CLIENT
    };
    let (_root, _pool, _client, control, conversation) = fixture_with_client(&NATIVE_TURNS).await;
    let (id, session) = bot(&conversation).await;
    assert!(
        !control
            .queries()
            .session_has_active_turn(&session)
            .await
            .unwrap()
    );
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Processing
    );
    let recovered = test_conversation(control.clone()).await;
    assert_eq!(
        recovered.chat(&id).await.unwrap().status,
        WorkStatus::Processing
    );
    let snapshot = control
        .queries()
        .session_snapshot(&session)
        .await
        .unwrap()
        .unwrap();
    control
        .event_ingest_service()
        .report_fact(ReportedFact {
            session_id: session.clone(),
            turn_id: None,
            report_key: Some("delayed-start".into()),
            fact_type: EventType::TurnStarted,
            data: json!({"runtime_id":snapshot.runtimes[0].runtime_id}),
        })
        .await
        .unwrap();
    finish(&control, &session, EventType::TurnCompleted).await;
    assert_eq!(recovered.chat(&id).await.unwrap().status, WorkStatus::Idle);
    recovered
        .deliver_input(&id, "Source: Helper\n\nContinue")
        .await
        .unwrap();
    assert_eq!(
        recovered.chat(&id).await.unwrap().status,
        WorkStatus::Processing
    );
    answer(&recovered, &session).await;
    assert_eq!(recovered.chat(&id).await.unwrap().status, WorkStatus::Idle);
}

#[tokio::test]
async fn unanswered_user_turn_is_recovered_on_worker_start_and_not_duplicated() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    finish(&control, &session, EventType::TurnCompleted).await;
    let _exits = report_exits(&control);
    let reader = test_conversation(control.clone()).await;
    let mut updates = reader.subscribe(&id);
    let (shutdown, runner) = run_generation_worker(&reader);
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !matches!(updates.recv().await.unwrap(), ConversationUpdate::Changed) {}
    })
    .await
    .unwrap();
    stop_generation_worker(shutdown, runner).await;
    let notices = reader.chat(&id).await.unwrap().notices;
    assert_eq!(notices.len(), 1);
    let notice = &notices[0];
    assert_eq!(notice.kind, "bot.no_reply");
    reader.reload(&id).await.unwrap();
    let page = serde_json::to_value(
        reader
            .timeline(&id, None, Some(&notice.id), 1)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(page["entries"][0]["id"], notice.id);
    assert_eq!(page["entries"][0]["reloaded"], true);

    drop(reader);
    let restarted = test_conversation(control).await;
    let (shutdown, runner) = run_generation_worker(&restarted);
    wait_for_reply_checks(&pool, 0).await;
    assert_eq!(restarted.chat(&id).await.unwrap().notices.len(), 1);
    stop_generation_worker(shutdown, runner).await;
}

#[tokio::test]
async fn replied_background_and_failed_turns_do_not_add_no_reply_notices() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    answer(&conversation, &session).await;
    finish(&control, &session, EventType::TurnCompleted).await;
    conversation
        .deliver_input(&id, "Source: Helper\nProgress report")
        .await
        .unwrap();
    finish(&control, &session, EventType::TurnCompleted).await;
    conversation.send(&id, "next").await.unwrap();
    finish(&control, &session, EventType::TurnFailed).await;
    let (shutdown, runner) = run_generation_worker(&conversation);
    wait_for_reply_checks(&pool, 0).await;
    let notices = conversation.chat(&id).await.unwrap().notices;
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, "turn.failed");
    stop_generation_worker(shutdown, runner).await;
}

#[tokio::test]
async fn dispatch_failure_event_drops_reply_check_without_polling() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    *client.steer.lock().unwrap() = Some(false);
    let queued = conversation.send(&id, "reject once").await.unwrap();
    assert!(matches!(
        queued.delivery,
        Some(pontia_bot::BotInputDelivery::Queued)
    ));
    let (shutdown, runner) = run_generation_worker(&conversation);

    finish(&control, &session, EventType::TurnCompleted).await;
    assert!(
        control
            .inbox_commands()
            .drain_inbox(&session)
            .await
            .is_err()
    );

    wait_for_reply_checks(&pool, 0).await;
    stop_generation_worker(shutdown, runner).await;
}

#[tokio::test]
async fn session_exit_event_drops_reply_check_without_polling() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let (_id, session) = bot(&conversation).await;
    let (shutdown, runner) = run_generation_worker(&conversation);

    let snapshot = control
        .queries()
        .session_snapshot(&session)
        .await
        .unwrap()
        .unwrap();
    control
        .event_ingest_service()
        .report_client_fact(
            &session,
            Some(&snapshot.runtimes[0].runtime_id),
            EventType::SessionExited,
            json!({}),
        )
        .await
        .unwrap();

    wait_for_reply_checks(&pool, 0).await;
    stop_generation_worker(shutdown, runner).await;
}

#[tokio::test]
async fn queued_user_check_uses_dispatch_and_terminal_positions_when_replayed() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    *client.steer.lock().unwrap() = Some(false);
    let queued = conversation.send(&id, "second").await.unwrap();
    assert!(matches!(
        queued.delivery,
        Some(pontia_bot::BotInputDelivery::Queued)
    ));
    // This reply belongs to the first Turn, after enqueue but before actual dispatch.
    answer(&conversation, &session).await;
    finish(&control, &session, EventType::TurnCompleted).await;
    let mut updates = conversation.subscribe(&id);
    let (shutdown, runner) = run_generation_worker(&conversation);
    control
        .inbox_commands()
        .drain_inbox(&session)
        .await
        .unwrap();
    finish(&control, &session, EventType::TurnCompleted).await;
    // Even a reply committed before the worker catches up cannot erase the completed notice.
    answer(&conversation, &session).await;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !matches!(updates.recv().await.unwrap(), ConversationUpdate::Changed) {}
    })
    .await
    .unwrap();
    let notices = conversation.chat(&id).await.unwrap().notices;
    assert_eq!(notices.len(), 1);
    let turns = control.queries().list_turns(&session).await.unwrap();
    let second = turns
        .iter()
        .find(|t| {
            t.input
                .summary
                .as_deref()
                .is_some_and(|s| s.contains(&queued.message.id))
        })
        .unwrap();
    let mut events = control.events().tail(
        pontia_agent_control::EventScope::Turn {
            session_id: session,
            turn_id: second.turn_id.clone(),
        },
        0,
        true,
    );
    while let Some(event) = events.next().await.unwrap() {
        if event.event_type == "turn.completed" {
            assert_eq!(notices[0].id, event.event_id);
            stop_generation_worker(shutdown, runner).await;
            return;
        }
    }
    panic!("queued Turn did not finish");
}

#[tokio::test]
async fn steering_user_input_into_background_turn_requires_a_reply_after_steering() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    answer(&conversation, &session).await;
    finish(&control, &session, EventType::TurnCompleted).await;
    conversation
        .deliver_input(&id, "Source: Helper\nProgress")
        .await
        .unwrap();
    answer(&conversation, &session).await;
    conversation.send(&id, "Please follow up").await.unwrap();
    let mut updates = conversation.subscribe(&id);
    let (shutdown, runner) = run_generation_worker(&conversation);
    finish(&control, &session, EventType::TurnCompleted).await;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !matches!(updates.recv().await.unwrap(), ConversationUpdate::Changed) {}
    })
    .await
    .unwrap();
    let notices = conversation.chat(&id).await.unwrap().notices;
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, "bot.no_reply");
    stop_generation_worker(shutdown, runner).await;
}

#[tokio::test]
async fn reload_unanswered_topic_preserves_main_session() {
    use pontia_bot::messages::topics::CreateTopicInput;
    let (_root, pool, _, control, service) = fixture().await;
    let _exits = report_exits(&control);
    let (bot, main) = bot(&service).await;
    let root = service.chat(&bot).await.unwrap().messages.remove(0);
    let topic = service
        .create_topic(
            &bot,
            CreateTopicInput {
                root_message_id: Some(root.id),
                first_message: None,
                title: "Review".into(),
                include_context: false,
            },
        )
        .await
        .unwrap()
        .topic
        .id;
    let message = service
        .send_in_topic(&bot, "Review this", Some(&topic))
        .await
        .unwrap()
        .message
        .id;
    let session: String =
        sqlx::query_scalar("SELECT session_id FROM bot_reply_checks WHERE message_id=?")
            .bind(&message)
            .fetch_one(&pool)
            .await
            .unwrap();
    start(&control, &session).await;
    let message = service
        .send_in_topic(&bot, "Review the latest draft", Some(&topic))
        .await
        .unwrap()
        .message
        .id;
    finish(&control, &session, EventType::TurnCompleted).await;
    let recovered = test_conversation(control).await;
    let mut updates = recovered.subscribe(&bot);
    let (shutdown, runner) = run_generation_worker(&recovered);
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if matches!(updates.recv().await.unwrap(), ConversationUpdate::TopicChanged { topic_id } if topic_id == topic) {
                break;
            }
        }
    }).await.unwrap();
    stop_generation_worker(shutdown, runner).await;
    let details = || recovered.topic_messages_page(&bot, &topic, None, None, 10);
    let notice = details().await.unwrap().no_reply.unwrap();
    assert_eq!(notice.message_id, message);
    assert!(!notice.reloaded);
    recovered.reload_topic(&bot, &topic).await.unwrap();
    assert!(details().await.unwrap().no_reply.unwrap().reloaded);
    let sent = recovered
        .send_in_topic(&bot, "Review the latest draft", Some(&topic))
        .await
        .unwrap();
    assert_ne!(sent.message.id, message);
    assert_eq!(sent.message.topics[0].id, topic);
    assert!(details().await.unwrap().no_reply.is_none());
    let replacement: String =
        sqlx::query_scalar("SELECT session_id FROM bot_reply_checks WHERE message_id=?")
            .bind(sent.message.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_ne!(replacement, session);
    let current: String = sqlx::query_scalar("SELECT current_session_id FROM bots WHERE bot_id=?")
        .bind(&bot)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(current, main);
    assert!(recovered.chat(&bot).await.unwrap().notices.is_empty());
}
