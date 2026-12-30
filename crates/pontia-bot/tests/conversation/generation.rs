use super::*;
use pontia_bot::conversation::GenerationLimits;
use time::{Duration, OffsetDateTime};

async fn session_fact(control: &AgentControl, session: &str, kind: EventType, payload: Value) {
    let snapshot = control
        .queries()
        .session_snapshot(session)
        .await
        .unwrap()
        .unwrap();
    control
        .event_ingest_service()
        .report_client_fact(
            session,
            Some(&snapshot.runtimes[0].runtime_id),
            kind,
            payload,
        )
        .await
        .unwrap();
}

async fn usage(control: &AgentControl, session: &str, used: u64, window: u64) {
    session_fact(
        control,
        session,
        EventType::SessionContextUsageUpdated,
        json!({"context_usage":{"used_tokens":used,"max_tokens":window,"confidence":"estimated"}}),
    )
    .await;
}

async fn exit_runtime(control: &AgentControl, session: &str) {
    let runtime = control
        .queries()
        .session_snapshot(session)
        .await
        .unwrap()
        .unwrap()
        .runtimes[0]
        .runtime_id
        .clone();
    GenericRuntimeManager.terminate_session(&runtime).unwrap();
    control
        .event_ingest_service()
        .ingest_pontia_event(pontia_agent_control::PontiaEvent::new(
            session,
            None,
            pontia_agent_control::PontiaEventSource::RuntimeManager,
            "generic",
            pontia_agent_control::PontiaEventType::RuntimeExited,
            json!({"reason":"test_runtime_exit", "runtime_id":runtime, "role":"generic_control"}),
        ))
        .await
        .unwrap();
}

async fn current(service: &ConversationService, bot: &str) -> Option<String> {
    service.records().get(bot).await.unwrap().current_session_id
}

async fn reconcile(service: &ConversationService) {
    service
        .reconcile_generations(OffsetDateTime::now_utc())
        .await
        .unwrap();
}

async fn wait_for_no_current_session(service: &ConversationService, bot_id: &str) {
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            if current(service, bot_id).await.is_none() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Bot did not rotate after its idle deadline");
}

async fn wait_for_session_state(control: &AgentControl, session_id: &str, expected: &str) {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let state = control
                .queries()
                .get_session(session_id)
                .await
                .unwrap()
                .unwrap()
                .state;
            if state == expected {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn exited_session_is_rebuilt_with_literal_braces_in_bot_reply() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let (id, old) = bot(&conversation).await;
    let body = r#"Render {{name}} with {"data":{"id":1}}"#;
    let reply = conversation
        .send_to_user(ReplyRequest {
            session_id: old.clone(),
            input: Reply {
                topic_summary: None,
                todo: false,
                resolve_todos: vec![],
                thread: ReplyThread::None,
                attach_user_messages: vec![],
                message: body.into(),
            },
        })
        .await
        .unwrap();
    session_fact(&control, &old, EventType::SessionExited, json!({})).await;

    let sent = conversation.send(&id, "continue").await.unwrap();
    assert_eq!(sent.message.status, MessageStatus::Normal);
    let new = current(&conversation, &id).await.unwrap();
    assert_ne!(new, old);
    let snapshot = instructions(&control, &new).await;
    assert!(snapshot.contains(body));
    assert!(snapshot.contains(&reply.message.id));
    assert!(snapshot.contains("Bot (sendToUser)"));
    assert_eq!(
        client.inputs.lock().unwrap().last().unwrap().session_id,
        new
    );
}

#[tokio::test]
async fn completed_compaction_waits_for_idle_and_rotates_once_after_restart() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    usage(&control, &old, 300_000, 1_000_000).await;
    session_fact(
        &control,
        &old,
        EventType::SessionCompactionCompleted,
        json!({"operation_id":"compact","trigger":"threshold"}),
    )
    .await;
    usage(&control, &old, 10_000, 1_000_000).await;
    reconcile(&conversation).await;
    assert_eq!(current(&conversation, &id).await.as_ref(), Some(&old));

    drop(conversation);
    finish(&control, &old, EventType::TurnCompleted).await;
    let recovered = test_conversation(control.clone()).await;
    reconcile(&recovered).await;
    let new = current(&recovered, &id).await.unwrap();
    assert_ne!(new, old);
    reconcile(&recovered).await;
    assert_eq!(current(&recovered, &id).await, Some(new));
}

#[tokio::test]
async fn completion_event_wakes_the_generation_check() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    usage(&control, &old, 100_000, 1_000_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    let mut updates = conversation.subscribe(&id);
    let (shutdown, stopped) = tokio::sync::watch::channel(false);
    let runner = tokio::spawn(conversation.clone().run_generations(stopped));
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        // Wait until startup recovery has checked this Session.
        while !sqlx::query_scalar::<_, bool>(
            "SELECT idle_since IS NOT NULL FROM bots WHERE bot_id = ?",
        )
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap()
        {
            tokio::task::yield_now().await;
        }
        session_fact(
            &control,
            &old,
            EventType::SessionCompactionCompleted,
            json!({"operation_id":"compact","trigger":"threshold"}),
        )
        .await;
        while !matches!(updates.recv().await.unwrap(), ConversationUpdate::Reset) {}
    })
    .await
    .unwrap();
    assert_ne!(current(&conversation, &id).await.unwrap(), old);
    shutdown.send(true).unwrap();
    runner.await.unwrap();
}

#[tokio::test]
async fn context_usage_event_reconciles_only_its_bot() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let (first_bot, first_session) = bot(&conversation).await;
    let (second_bot, second_session) = bot(&conversation).await;
    usage(&control, &first_session, 100_000, 1_000_000).await;
    usage(&control, &second_session, 100_000, 1_000_000).await;
    finish(&control, &first_session, EventType::TurnCompleted).await;
    finish(&control, &second_session, EventType::TurnCompleted).await;
    let (shutdown, stopped) = tokio::sync::watch::channel(false);
    let runner = tokio::spawn(conversation.clone().run_generations(stopped));

    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let initialized: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM bots WHERE bot_id IN (?, ?) AND idle_since IS NOT NULL",
            )
            .bind(&first_bot)
            .bind(&second_bot)
            .fetch_one(&pool)
            .await
            .unwrap();
            if initialized == 2 {
                break;
            }
            tokio::task::yield_now().await;
        }
        sqlx::query("UPDATE bots SET idle_since = NULL WHERE bot_id IN (?, ?)")
            .bind(&first_bot)
            .bind(&second_bot)
            .execute(&pool)
            .await
            .unwrap();

        usage(&control, &first_session, 101_000, 1_000_000).await;
        while !sqlx::query_scalar::<_, bool>(
            "SELECT idle_since IS NOT NULL FROM bots WHERE bot_id = ?",
        )
        .bind(&first_bot)
        .fetch_one(&pool)
        .await
        .unwrap()
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    assert!(
        !sqlx::query_scalar::<_, bool>("SELECT idle_since IS NOT NULL FROM bots WHERE bot_id = ?",)
            .bind(&second_bot)
            .fetch_one(&pool)
            .await
            .unwrap()
    );
    shutdown.send(true).unwrap();
    runner.await.unwrap();
}

#[tokio::test]
async fn expired_idle_rotation_wakes_at_its_deadline() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    usage(&control, &old, 100_000, 1_000_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    conversation
        .reconcile_generations(OffsetDateTime::now_utc() - Duration::minutes(6))
        .await
        .unwrap();
    assert_eq!(
        current(&conversation, &id).await.as_deref(),
        Some(old.as_str())
    );

    let (shutdown, stopped) = tokio::sync::watch::channel(false);
    let runner = tokio::spawn(conversation.clone().run_generations(stopped));
    wait_for_no_current_session(&conversation, &id).await;
    shutdown.send(true).unwrap();
    runner.await.unwrap();
}

#[tokio::test]
async fn helper_compaction_does_not_rotate_its_bot() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, session) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let worker = helper(&helpers, &session).await;
    finish(&control, &session, EventType::TurnCompleted).await;
    session_fact(
        &control,
        &worker,
        EventType::SessionCompactionCompleted,
        json!({"operation_id":"compact","trigger":"threshold"}),
    )
    .await;
    reconcile(&conversation).await;
    assert_eq!(current(&conversation, &id).await, Some(session));
}

#[tokio::test]
async fn falling_usage_and_incomplete_compactions_do_not_rotate() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, session) = bot(&conversation).await;
    usage(&control, &session, 300_000, 1_000_000).await;
    usage(&control, &session, 10_000, 1_000_000).await;
    finish(&control, &session, EventType::TurnCompleted).await;
    reconcile(&conversation).await;
    assert_eq!(current(&conversation, &id).await.as_ref(), Some(&session));
    for (operation, aborted) in [("failure", false), ("cancellation", true)] {
        let mut payload = json!({"operation_id":operation,"trigger":"threshold"});
        session_fact(
            &control,
            &session,
            EventType::SessionCompactionStarted,
            payload.clone(),
        )
        .await;
        reconcile(&conversation).await;
        assert_eq!(current(&conversation, &id).await.as_ref(), Some(&session));
        payload["aborted"] = json!(aborted);
        session_fact(
            &control,
            &session,
            EventType::SessionCompactionFailed,
            payload,
        )
        .await;
        reconcile(&conversation).await;
        assert_eq!(current(&conversation, &id).await.as_ref(), Some(&session));
    }
}

#[tokio::test]
async fn main_bot_updates_only_requested_settings() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    let update =
        |input| conversation.update_own_bot(&session, serde_json::from_value(input).unwrap());
    for invalid in [
        json!({}),
        json!({"name":" "}),
        json!({"model":""}),
        json!({"reasoning_effort":"missing"}),
        json!({"description":"x","clear_description":true}),
        json!({"reasoning_effort":"high","clear_reasoning_effort":true}),
    ] {
        assert!(update(invalid).await.is_err());
    }
    let changed = update(
        json!({"name":" Atlas ", "description":" First ", "client_type":"generic",
        "client_key":"default", "model":"previous/model", "reasoning_effort":"high",
        "avatar_shape":"ghost","avatar_color":"rose"}),
    )
    .await
    .unwrap();
    assert_eq!(changed.bot_id, id);
    assert_eq!(changed.name, "Atlas");
    assert_eq!(changed.description.as_deref(), Some("First"));
    let edited = update(json!({"description":"Second"})).await.unwrap();
    assert_eq!(edited.description.as_deref(), Some("Second"));
    assert_eq!(edited.name, "Atlas");
    assert_eq!(edited.model, "previous/model");
    assert_eq!(edited.reasoning_effort.as_deref(), Some("high"));
    assert_eq!(edited.avatar_shape, pontia_bot::records::AvatarShape::Ghost);
    assert_eq!(edited.avatar_color, pontia_bot::records::AvatarColor::Rose);
    let cleared = update(json!({"clear_description":true, "clear_reasoning_effort":true}))
        .await
        .unwrap();
    assert!(cleared.description.is_none());
    assert!(cleared.reasoning_effort.is_none());
    let helpers = HelperService::new(control, conversation.clone());
    let helper = helper(&helpers, &session).await;
    assert!(
        conversation
            .update_own_bot(
                &helper,
                serde_json::from_value(json!({"name":"unauthorized"})).unwrap()
            )
            .await
            .is_err()
    );
}

#[tokio::test]
async fn setting_a_description_refreshes_the_chat_and_reaches_the_next_generation() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    let snapshot = instructions(&control, &old).await;
    let chat = conversation.chat(&id).await.unwrap();

    let mut updates = conversation.subscribe(&id);
    let delivered = client.inputs.lock().unwrap().len();
    conversation
        .update_own_bot(
            &old,
            pontia_bot::records::BotUpdate {
                description: Some("Plan releases".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(matches!(
        updates.try_recv(),
        Ok(ConversationUpdate::Changed)
    ));
    assert_eq!(client.inputs.lock().unwrap().len(), delivered);
    assert_eq!(
        conversation.chat(&id).await.unwrap().messages,
        chat.messages
    );
    assert_eq!(instructions(&control, &old).await, snapshot);
    assert!(
        control
            .queries()
            .get_session(&old)
            .await
            .unwrap()
            .unwrap()
            .description
            .is_none()
    );

    usage(&control, &old, 300_000, 1_000_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    reconcile(&conversation).await;
    let new = current(&conversation, &id).await.unwrap();
    assert_ne!(new, old);
    assert!(
        instructions(&control, &new)
            .await
            .contains("## Your Bot identity\n\nPlan releases\n\n## Workspace")
    );
    assert_eq!(
        control
            .queries()
            .get_session(&new)
            .await
            .unwrap()
            .unwrap()
            .description
            .as_deref(),
        Some("Plan releases")
    );
}

#[tokio::test]
async fn both_upper_limits_wait_for_idle_and_keep_helpers_and_work_status() {
    for (limit, window) in [(258_000, 1_000_000), (102_400, 128_000)] {
        let (_root, _pool, client, control, conversation) = fixture().await;
        let _exits = report_exits(&control);
        let (id, old) = bot(&conversation).await;
        let helpers = HelperService::new(control.clone(), conversation.clone());
        let worker = helper(&helpers, &old).await;
        status::start(&control, &worker).await;
        conversation
            .send_to_user(ReplyRequest {
                session_id: old.clone(),
                input: Reply {
                    topic_summary: None,
                    todo: false,
                    resolve_todos: vec![],
                    thread: ReplyThread::None,
                    attach_user_messages: vec![],
                    message: "working".into(),
                },
            })
            .await
            .unwrap();
        usage(&control, &old, limit, window).await;
        finish(&control, &old, EventType::TurnCompleted).await;
        reconcile(&conversation).await;
        assert_eq!(
            current(&conversation, &id).await.as_deref(),
            Some(old.as_str())
        );
        conversation
            .send(&id, "already accepted by old client")
            .await
            .unwrap();
        usage(&control, &old, limit + 1, window).await;
        reconcile(&conversation).await;
        assert_eq!(
            current(&conversation, &id).await.as_deref(),
            Some(old.as_str())
        );
        finish(&control, &old, EventType::TurnCompleted).await;
        let recovered = test_conversation(control.clone()).await;
        reconcile(&recovered).await;
        let new = current(&recovered, &id).await.unwrap();
        assert_ne!(new, old);
        assert_eq!(
            control
                .queries()
                .get_session(&old)
                .await
                .unwrap()
                .unwrap()
                .state,
            "exited"
        );
        assert_eq!(
            recovered.chat(&id).await.unwrap().status,
            WorkStatus::Working {
                title: "Assigned work".into()
            }
        );
        assert_eq!(helpers.list(&id).await.unwrap()[0].session_id, worker);
        assert_eq!(
            client
                .inputs
                .lock()
                .unwrap()
                .iter()
                .filter(|input| input.session_id == new)
                .count(),
            0
        );
        recovered.send(&id, "after handoff").await.unwrap();
        let inputs = client.inputs.lock().unwrap();
        assert_eq!(inputs.last().unwrap().session_id, new);
        assert_eq!(
            inputs
                .iter()
                .filter(|input| input.input.contains("already accepted by old client"))
                .count(),
            1
        );
    }
}

#[tokio::test]
async fn idle_deadline_restarts_after_the_last_helper_even_with_an_open_todo() {
    let (_root, pool, _, control, service) = fixture().await;
    let _exits = report_exits(&control);
    let (id, main) = bot(&service).await;
    service
        .send_to_user(ReplyRequest {
            session_id: main.clone(),
            input: Reply {
                topic_summary: None,
                message: "Confirm release?".into(),
                todo: true,
                thread: ReplyThread::None,
                attach_user_messages: vec![],
                resolve_todos: vec![],
            },
        })
        .await
        .unwrap();
    usage(&control, &main, 100_000, 1_000_000).await;
    finish(&control, &main, EventType::TurnCompleted).await;
    let start = OffsetDateTime::now_utc();
    let check = async |minutes| {
        service
            .reconcile_generations(start + Duration::minutes(minutes))
            .await
            .unwrap();
        sqlx::query_scalar::<_, bool>("SELECT idle_since IS NOT NULL FROM bots WHERE bot_id=?")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert!(check(0).await);
    let helpers = HelperService::new(control.clone(), service.clone());
    let first = helper(&helpers, &main).await;
    let last = helper(&helpers, &main).await;
    status::start(&control, &first).await;
    status::start(&control, &last).await;
    assert!(!check(6).await);
    finish(&control, &first, EventType::TurnCompleted).await;
    assert!(!check(7).await);
    finish(&control, &last, EventType::TurnCompleted).await;
    assert!(check(8).await);
    assert!(check(12).await);
    assert_eq!(current(&service, &id).await, Some(main));
    assert!(!check(13).await);
    assert_eq!(current(&service, &id).await, None);
}

async fn wait_for_timers(pool: &sqlx::SqlitePool, expected: (bool, bool)) {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let timers: (bool, bool) = sqlx::query_as(
                "SELECT b.idle_since IS NOT NULL, t.idle_since IS NOT NULL
                 FROM bots b JOIN bot_topics t USING(bot_id)",
            )
            .fetch_one(pool)
            .await
            .unwrap();
            if timers == expected {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("Expected main and topic timers {expected:?}"));
}

#[tokio::test]
async fn idle_timers_follow_workflow_and_helper_events_for_each_conversation() {
    let (_root, pool, _, control, service) = fixture().await;
    let (id, main) = bot(&service).await;
    let topic = service
        .create_topic(
            &id,
            serde_json::from_value(json!({"title":"Review","first_message":"Start"})).unwrap(),
        )
        .await
        .unwrap()
        .topic;
    let session: String = sqlx::query_scalar(
        "SELECT s.session_id FROM bot_topics t JOIN sessions s ON s.application_ref=t.session_ref WHERE t.id=?",
    ).bind(&topic.id).fetch_one(&pool).await.unwrap();
    for owner in [&main, &session] {
        usage(&control, owner, 100_000, 1_000_000).await;
        finish(&control, owner, EventType::TurnCompleted).await;
    }
    let (shutdown, stopped) = tokio::sync::watch::channel(false);
    let runner = tokio::spawn(service.clone().run_generations(stopped));
    wait_for_timers(&pool, (true, true)).await;

    let workflows = test_workflows(&control).await;
    for (kind, target, timers) in [
        ("bot", id.clone(), (false, true)),
        ("bot_topic", format!("{id}:{}", topic.id), (true, false)),
    ] {
        sqlx::query("INSERT INTO workflows
            (workflow_id,title,cwd,state,initiator_session_id,target_kind,target_application_id,target_id)
            VALUES (?, 'Review', '/work', 'pending', 'origin', 'application', ?, ?)")
            .bind(kind).bind(kind).bind(target).execute(&pool).await.unwrap();
        workflows.start_workflow(kind).await.unwrap();
        wait_for_timers(&pool, timers).await;
        workflows.complete_workflow(kind).await.unwrap();
        wait_for_timers(&pool, (true, true)).await;
    }

    let helpers = HelperService::new(control.clone(), service.clone());
    let worker = helper(&helpers, &main).await;
    status::start(&control, &worker).await;
    wait_for_timers(&pool, (false, true)).await;
    helpers.execute(serde_json::from_value(json!({
        "session_id":main,"command":{"action":"transfer","input":{"session_id":worker,"topic_id":topic.id}}
    })).unwrap()).await.unwrap();
    wait_for_timers(&pool, (true, false)).await;
    finish(&control, &worker, EventType::TurnCompleted).await;
    wait_for_timers(&pool, (true, true)).await;
    shutdown.send(true).unwrap();
    runner.await.unwrap();
}

#[tokio::test]
async fn idle_timer_resets_on_execution_and_helper_wakes_a_new_generation() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let worker = helper(&helpers, &old).await;
    usage(&control, &old, 95_000, 1_000_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    conversation
        .reconcile_generations(OffsetDateTime::now_utc() + Duration::minutes(6))
        .await
        .unwrap();
    assert_eq!(
        current(&conversation, &id).await.as_deref(),
        Some(old.as_str())
    );
    usage(&control, &old, 95_001, 1_000_000).await;
    conversation
        .reconcile_generations(OffsetDateTime::now_utc() + Duration::seconds(299))
        .await
        .unwrap();
    assert_eq!(
        current(&conversation, &id).await.as_deref(),
        Some(old.as_str())
    );
    conversation.send(&id, "interrupt idle").await.unwrap();
    conversation
        .reconcile_generations(OffsetDateTime::now_utc() + Duration::minutes(6))
        .await
        .unwrap();
    assert_eq!(
        current(&conversation, &id).await.as_deref(),
        Some(old.as_str())
    );
    finish(&control, &old, EventType::TurnCompleted).await;
    reconcile(&conversation).await;
    assert_eq!(
        current(&conversation, &id).await.as_deref(),
        Some(old.as_str())
    );
    conversation
        .reconcile_generations(OffsetDateTime::now_utc() + Duration::minutes(5))
        .await
        .unwrap();
    assert_eq!(current(&conversation, &id).await, None);
    let before = client.inputs.lock().unwrap().len();
    let recovered = test_conversation(control.clone()).await;
    reconcile(&recovered).await;
    assert_eq!(client.inputs.lock().unwrap().len(), before);
    let helpers = HelperService::new(control.clone(), recovered.clone());
    let reply = helpers
        .execute(HelperRequest {
            session_id: worker,
            command: HelperCommand::Reply {
                message: "finished".into(),
            },
        })
        .await
        .unwrap();
    assert_eq!(reply["delivery"]["status"], "accepted");
    let new = current(&recovered, &id).await.unwrap();
    assert_ne!(new, old);
    assert_eq!(
        client.inputs.lock().unwrap().last().unwrap().session_id,
        new
    );
}

#[tokio::test]
async fn launch_failure_keeps_old_pointer_and_failed_input_requires_explicit_retry() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    usage(&control, &old, 300_000, 1_000_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    conversation
        .records()
        .update(&id, bot_configuration("new configuration", "missing/model"))
        .await
        .unwrap();
    reconcile(&conversation).await;
    assert!(!conversation.chat(&id).await.unwrap().notices.is_empty());
    let page =
        serde_json::to_value(conversation.timeline(&id, None, None, 1).await.unwrap()).unwrap();
    let notice = &page["entries"][0];
    assert_eq!(notice["kind"], "bot.generation_failed");
    assert!(
        conversation
            .timeline(&id, None, notice["id"].as_str(), 1)
            .await
            .is_ok()
    );
    let failed = conversation
        .send(&id, "not automatically replayed")
        .await
        .unwrap()
        .message;
    assert_eq!(failed.status, MessageStatus::Failed);
    assert_eq!(
        current(&conversation, &id).await.as_deref(),
        Some(old.as_str())
    );
    conversation
        .records()
        .update(&id, bot_configuration("new configuration", MODEL))
        .await
        .unwrap();
    let recovered = test_conversation(control.clone()).await;
    reconcile(&recovered).await;
    let new = current(&recovered, &id).await.unwrap();
    assert_ne!(new, old);
    let page = serde_json::to_value(recovered.timeline(&id, None, None, 1).await.unwrap()).unwrap();
    assert!(
        recovered
            .timeline(&id, None, notice["id"].as_str(), 1)
            .await
            .is_ok()
    );
    assert_eq!(page["notice_session_id"], new);
    assert_eq!(
        control
            .queries()
            .get_session(&new)
            .await
            .unwrap()
            .unwrap()
            .title
            .as_deref(),
        Some("new configuration")
    );
    assert_eq!(client.inputs.lock().unwrap().len(), 1);
    assert!(
        instructions(&control, &new)
            .await
            .contains("not automatically replayed")
    );
    assert_eq!(
        recovered
            .retry(&id, &failed.id)
            .await
            .unwrap()
            .message
            .status,
        MessageStatus::Normal
    );
    assert_eq!(
        client.inputs.lock().unwrap().last().unwrap().session_id,
        new
    );
}

fn launch_gate(
    client: &Client,
) -> (
    tokio::sync::oneshot::Receiver<()>,
    std::sync::mpsc::Sender<()>,
) {
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, released) = std::sync::mpsc::channel();
    *client.launch_gate.lock().unwrap() = Some((entered, released));
    (waiting, release)
}

fn exit_gate(
    client: &Client,
) -> (
    tokio::sync::oneshot::Receiver<()>,
    std::sync::mpsc::Sender<()>,
) {
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, released) = std::sync::mpsc::channel();
    *client.exit_gate.lock().unwrap() = Some((entered, released));
    (waiting, release)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn user_and_helper_inputs_arriving_during_launch_go_only_to_new_session() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let worker = helper(&helpers, &old).await;
    usage(&control, &old, 300_000, 1_000_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    let (waiting, release) = launch_gate(&client);
    let runner = conversation.clone();
    let rotating = tokio::spawn(async move { reconcile(&runner).await });
    waiting.await.unwrap();
    let sender = conversation.clone();
    let target = id.clone();
    let mut user =
        tokio::spawn(async move { sender.send(&target, "during switch").await.unwrap() });
    let mut reply = tokio::spawn(async move {
        helpers
            .execute(HelperRequest {
                session_id: worker,
                command: HelperCommand::Reply {
                    message: "during switch".into(),
                },
            })
            .await
            .unwrap()
    });
    while conversation.chat(&id).await.unwrap().messages.len() < 2 {
        tokio::task::yield_now().await;
    }
    // Poll both tasks while launch is held: neither may complete by routing to the old client.
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut user)
            .await
            .is_err()
    );
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut reply)
            .await
            .is_err()
    );
    release.send(()).unwrap();
    rotating.await.unwrap();
    assert_eq!(user.await.unwrap().message.status, MessageStatus::Normal);
    let reply = reply.await.unwrap();
    let new = current(&conversation, &id).await.unwrap();
    assert_ne!(new, old);
    if reply["delivery"]["status"] == "queued" {
        finish(&control, &new, EventType::TurnCompleted).await;
        control.inbox_commands().drain_inbox(&new).await.unwrap();
    } else {
        assert_eq!(reply["delivery"]["status"], "accepted");
    }
    let inputs = client.inputs.lock().unwrap();
    let delivered: Vec<_> = inputs
        .iter()
        .filter(|input| input.input.contains("during switch"))
        .collect();
    assert_eq!(delivered.len(), 2);
    assert!(delivered.iter().all(|input| input.session_id == new));
}

#[tokio::test]
async fn recovery_retires_uncommitted_sessions_and_never_revives_them_from_an_empty_pointer() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, orphan) = bot(&conversation).await;
    finish(&control, &orphan, EventType::TurnCompleted).await;
    // The same persisted state as a crash after launch and before committing the pointer.
    conversation
        .records()
        .set_current_session(&id, None)
        .await
        .unwrap();
    let recovered = test_conversation(control.clone()).await;
    let (shutdown, stopped) = tokio::sync::watch::channel(false);
    let runner = tokio::spawn(recovered.clone().run_generations(stopped));
    wait_for_session_state(&control, &orphan, "exited").await;
    shutdown.send(true).unwrap();
    runner.await.unwrap();
    assert_eq!(current(&recovered, &id).await, None);
    assert_eq!(
        control
            .queries()
            .get_session(&orphan)
            .await
            .unwrap()
            .unwrap()
            .state,
        "exited"
    );
    recovered.send(&id, "new request").await.unwrap();
    let new = current(&recovered, &id).await.unwrap();
    assert_ne!(new, orphan);
    assert_eq!(client.inputs.lock().unwrap().len(), 2);
    assert_eq!(
        client.inputs.lock().unwrap().last().unwrap().session_id,
        new
    );
}

#[tokio::test]
async fn startup_recovery_exits_only_obsolete_sessions_for_each_bot() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (retired_bot, obsolete) = bot(&conversation).await;
    finish(&control, &obsolete, EventType::TurnCompleted).await;
    conversation
        .records()
        .set_current_session(&retired_bot, None)
        .await
        .unwrap();
    let (active_bot, current_session) = bot(&conversation).await;
    finish(&control, &current_session, EventType::TurnCompleted).await;

    let recovered = test_conversation(control.clone()).await;
    let (shutdown, stopped) = tokio::sync::watch::channel(false);
    let runner = tokio::spawn(recovered.run_generations(stopped));
    wait_for_session_state(&control, &obsolete, "exited").await;
    shutdown.send(true).unwrap();
    runner.await.unwrap();

    assert_eq!(current(&conversation, &retired_bot).await, None);
    assert_eq!(
        control
            .queries()
            .get_session(&obsolete)
            .await
            .unwrap()
            .unwrap()
            .state,
        "exited"
    );
    assert_eq!(
        current(&conversation, &active_bot).await.as_deref(),
        Some(current_session.as_str())
    );
    assert_eq!(
        control
            .queries()
            .get_session(&current_session)
            .await
            .unwrap()
            .unwrap()
            .state,
        "idle"
    );
}

#[tokio::test]
async fn worker_does_not_poll_without_events_or_idle_deadlines() {
    let (_root, pool, _client, control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    usage(&control, &session, 100_000, 1_000_000).await;
    finish(&control, &session, EventType::TurnCompleted).await;
    let (shutdown, stopped) = tokio::sync::watch::channel(false);
    let runner = tokio::spawn(conversation.clone().run_generations(stopped));

    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !sqlx::query_scalar::<_, bool>(
            "SELECT idle_since IS NOT NULL FROM bots WHERE bot_id = ?",
        )
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap()
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    usage(&control, &session, 10_000, 1_000_000).await;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while sqlx::query_scalar::<_, bool>(
            "SELECT idle_since IS NOT NULL FROM bots WHERE bot_id = ?",
        )
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap()
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    conversation
        .records()
        .set_current_session(&id, None)
        .await
        .unwrap();
    let runtime = control
        .queries()
        .session_snapshot(&session)
        .await
        .unwrap()
        .unwrap()
        .runtimes[0]
        .runtime_id
        .clone();

    tokio::time::pause();
    tokio::time::advance(std::time::Duration::from_secs(16)).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }

    assert!(GenericRuntimeManager.is_alive(&runtime));
    shutdown.send(true).unwrap();
    runner.await.unwrap();
}

#[tokio::test]
async fn configured_upper_limits_apply_without_changing_the_idle_lower_limit() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    assert!(GenerationLimits::new(0, 80).is_err());
    assert!(GenerationLimits::new(100_000, 0).is_err());
    assert!(GenerationLimits::new(100_000, 101).is_err());
    let conversation =
        conversation.with_generation_limits(GenerationLimits::new(100_000, 50).unwrap());
    let (id, old) = bot(&conversation).await;
    usage(&control, &old, 64_001, 128_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    reconcile(&conversation).await;
    assert_ne!(
        current(&conversation, &id).await.as_deref(),
        Some(old.as_str())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn generation_rotation_retires_the_unused_replacement_after_resumed_execution() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    status::answer(&conversation, &old).await;
    usage(&control, &old, 300_000, 1_000_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    let (waiting, release) = launch_gate(&_client);
    let runner = conversation.clone();
    let rotating = tokio::spawn(async move { reconcile(&runner).await });
    waiting.await.unwrap();
    control
        .inbox_commands()
        .send(
            &old,
            "already in native queue".into(),
            pontia_agent_control::SendMode::Immediate,
        )
        .await
        .unwrap();
    release.send(()).unwrap();
    rotating.await.unwrap();
    assert_eq!(
        current(&conversation, &id).await.as_deref(),
        Some(old.as_str())
    );
    assert!(conversation.chat(&id).await.unwrap().notices.is_empty());
    let owned = control.queries().list_owned_sessions("bot").await.unwrap();
    assert_eq!(owned.len(), 2);
    let unused = owned.iter().find(|session| **session != old).unwrap();
    assert_eq!(
        control
            .queries()
            .get_session(unused)
            .await
            .unwrap()
            .unwrap()
            .state,
        "exited"
    );
    let snapshot = control
        .queries()
        .session_snapshot(&old)
        .await
        .unwrap()
        .unwrap();
    assert!(GenericRuntimeManager.is_alive(&snapshot.runtimes[0].runtime_id));
    finish(&control, &old, EventType::TurnCompleted).await;
    reconcile(&test_conversation(control.clone()).await).await;
    assert_ne!(
        current(&conversation, &id).await.as_deref(),
        Some(old.as_str())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn failed_handoff_preserves_helper_failure_notice_and_never_replays_original_report() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let worker = helper(&helpers, &old).await;
    usage(&control, &old, 300_000, 1_000_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    conversation
        .records()
        .update(&id, bot_configuration("Bot", "missing/model"))
        .await
        .unwrap();
    let (waiting, release) = launch_gate(&client);
    let runner = conversation.clone();
    let rotating = tokio::spawn(async move { reconcile(&runner).await });
    waiting.await.unwrap();
    let sender = conversation.clone();
    let target = id.clone();
    let mut user = tokio::spawn(async move { sender.send(&target, "waiting user").await.unwrap() });
    let worker_id = worker.clone();
    let mut reply = tokio::spawn(async move {
        helpers
            .execute(HelperRequest {
                session_id: worker_id,
                command: HelperCommand::Reply {
                    message: "original helper result".into(),
                },
            })
            .await
            .unwrap()
    });
    while conversation.chat(&id).await.unwrap().messages.len() < 2 {
        tokio::task::yield_now().await;
    }
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut user)
            .await
            .is_err()
    );
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut reply)
            .await
            .is_err()
    );
    let waiting = conversation
        .chat(&id)
        .await
        .unwrap()
        .messages
        .into_iter()
        .find(|message| message.content == "waiting user")
        .unwrap();
    conversation
        .change_todo(&id, &waiting.id, pontia_bot::messages::TodoAction::Mark)
        .await
        .unwrap();
    release.send(()).unwrap();
    rotating.await.unwrap();
    let user = user.await.unwrap().message;
    assert_eq!(user.status, MessageStatus::Failed);
    assert!(conversation.todos(&id).await.unwrap().open.is_empty());
    assert_eq!(reply.await.unwrap()["delivery"]["status"], "failed");
    let pending: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM bot_notifications WHERE delivered=0")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(pending, 1);
    conversation
        .records()
        .update(&id, bot_configuration("Bot", MODEL))
        .await
        .unwrap();
    let recovered = test_conversation(control.clone()).await;
    reconcile(&recovered).await;
    let new = current(&recovered, &id).await.unwrap();
    let helpers = HelperService::new(control, recovered.clone());
    let mut delivery = helpers.notification_delivery();
    delivery.deliver_pending().await.unwrap();
    delivery.deliver_pending().await.unwrap();
    assert_eq!(
        recovered
            .chat(&id)
            .await
            .unwrap()
            .messages
            .iter()
            .find(|message| message.id == user.id)
            .unwrap()
            .status,
        MessageStatus::Failed
    );
    let inputs = client.inputs.lock().unwrap();
    assert_eq!(
        inputs
            .iter()
            .filter(|input| input.input.contains("original helper result"))
            .count(),
        0
    );
    let notifications: Vec<_> = inputs
        .iter()
        .filter(|input| {
            input.session_id == new
                && input
                    .input
                    .starts_with("<source type=\"system_notification\"")
        })
        .collect();
    assert_eq!(notifications.len(), 1);
    assert!(notifications[0].input.contains(&worker));
    assert!(notifications[0].input.contains("model unavailable"));
}

#[tokio::test]
async fn unknown_exit_keeps_the_old_pointer_and_does_not_deliver_the_waiting_input() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let (id, old) = bot(&conversation).await;
    usage(&control, &old, 300_000, 1_000_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    // No exit reporter: the runtime stops but its terminal fact is delayed.
    let result = conversation.deliver_input(&id, "trigger handoff").await;
    assert!(matches!(result, Err(Error::ControlUnknown(_))));
    assert_eq!(
        current(&conversation, &id).await.as_deref(),
        Some(old.as_str())
    );
    assert!(!conversation.chat(&id).await.unwrap().notices.is_empty());
    assert_eq!(client.inputs.lock().unwrap().len(), 1);

    let runtime = control
        .queries()
        .session_snapshot(&old)
        .await
        .unwrap()
        .unwrap()
        .runtimes[0]
        .runtime_id
        .clone();
    control
        .event_ingest_service()
        .report_client_fact(
            &old,
            Some(&runtime),
            EventType::SessionExited,
            json!({"reason": "delayed exit confirmation"}),
        )
        .await
        .unwrap();
    let _exits = report_exits(&control);
    let recovered = test_conversation(control.clone()).await;
    reconcile(&recovered).await;
    assert_eq!(current(&recovered, &id).await, None);
    recovered.send(&id, "after confirmed exit").await.unwrap();
    let new = current(&recovered, &id).await.unwrap();
    assert_ne!(new, old);
    let inputs = client.inputs.lock().unwrap();
    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs.last().unwrap().session_id, new);
}

#[tokio::test]
async fn helper_wake_launch_failure_is_visible_even_with_no_current_session() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let worker = helper(&helpers, &old).await;
    status::answer(&conversation, &old).await;
    usage(&control, &old, 100_000, 1_000_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    reconcile(&conversation).await;
    conversation
        .reconcile_generations(OffsetDateTime::now_utc() + Duration::minutes(6))
        .await
        .unwrap();
    assert_eq!(current(&conversation, &id).await, None);
    conversation
        .records()
        .update(&id, bot_configuration("Bot", "missing/model"))
        .await
        .unwrap();
    let reply = helpers
        .execute(HelperRequest {
            session_id: worker,
            command: HelperCommand::Reply {
                message: "wake failed".into(),
            },
        })
        .await
        .unwrap();
    assert_eq!(reply["delivery"]["status"], "failed");
    let chat = conversation.chat(&id).await.unwrap();
    assert!(chat.bot.current_session_id.is_none());
    assert_eq!(chat.notices.len(), 1);
    assert!(
        chat.messages
            .iter()
            .all(|message| message.status == MessageStatus::Normal)
    );
}

#[tokio::test]
async fn recovery_releases_interrupted_and_error_orphan_runtimes() {
    for terminal in [EventType::TurnInterrupted, EventType::SessionError] {
        let (_root, _pool, _client, control, conversation) = fixture().await;
        let _exits = report_exits(&control);
        let (id, orphan) = bot(&conversation).await;
        if terminal == EventType::TurnInterrupted {
            finish(&control, &orphan, terminal).await;
        } else {
            let snapshot = control
                .queries()
                .session_snapshot(&orphan)
                .await
                .unwrap()
                .unwrap();
            control
                .event_ingest_service()
                .ingest_pontia_event(pontia_agent_control::PontiaEvent::new(
                    &orphan,
                    None,
                    pontia_agent_control::PontiaEventSource::RuntimeManager,
                    "generic",
                    pontia_agent_control::PontiaEventType::SessionError,
                    json!({"runtime_id":snapshot.runtimes[0].runtime_id,"reason":"test failure"}),
                ))
                .await
                .unwrap();
        }
        conversation
            .records()
            .set_current_session(&id, None)
            .await
            .unwrap();
        let recovered = test_conversation(control.clone()).await;
        let (shutdown, stopped) = tokio::sync::watch::channel(false);
        let runner = tokio::spawn(recovered.run_generations(stopped));
        wait_for_session_state(&control, &orphan, "exited").await;
        shutdown.send(true).unwrap();
        runner.await.unwrap();
        let snapshot = control
            .queries()
            .session_snapshot(&orphan)
            .await
            .unwrap()
            .unwrap();
        assert!(!GenericRuntimeManager.is_alive(&snapshot.runtimes[0].runtime_id));
        assert_eq!(current(&conversation, &id).await, None);
    }
}

#[tokio::test]
async fn helper_waiting_on_unknown_idle_exit_retains_uncertainty_and_is_not_replayed() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let (_id, old) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let worker = helper(&helpers, &old).await;
    usage(&control, &old, 100_000, 1_000_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    reconcile(&conversation).await;
    let runtime = control
        .queries()
        .session_snapshot(&old)
        .await
        .unwrap()
        .unwrap()
        .runtimes[0]
        .runtime_id
        .clone();
    let runner = conversation.clone();
    let rotating = tokio::spawn(async move {
        runner
            .reconcile_generations(OffsetDateTime::now_utc() + Duration::minutes(6))
            .await
            .unwrap();
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while GenericRuntimeManager.is_alive(&runtime) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let mut reply = Box::pin(helpers.execute(HelperRequest {
        session_id: worker.clone(),
        command: HelperCommand::Reply {
            message: "uncertain handoff reply".into(),
        },
    }));
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(100), &mut reply)
            .await
            .is_err()
    );
    rotating.await.unwrap();
    let result = reply.await.unwrap();
    assert_eq!(result["delivery"]["status"], "unknown");
    let notifications: Vec<(String, String)> =
        sqlx::query_as("SELECT source_session_id,content FROM bot_notifications WHERE delivered=0")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(notifications.len(), 1);
    assert_eq!(notifications[0].0, worker);
    assert!(notifications[0].1.contains("unknown"));
    assert_eq!(
        client
            .inputs
            .lock()
            .unwrap()
            .iter()
            .filter(|input| input.input.contains("uncertain handoff reply"))
            .count(),
        0
    );
    let _exits = report_exits(&control);
    let recovered = test_conversation(control.clone()).await;
    reconcile(&recovered).await;
    HelperService::new(control, recovered)
        .notification_delivery()
        .deliver_pending()
        .await
        .unwrap();
    assert_eq!(
        client
            .inputs
            .lock()
            .unwrap()
            .iter()
            .filter(|input| input.input.starts_with("<source type=\"helper\""))
            .count(),
        0
    );
}

#[tokio::test]
async fn idle_timer_persists_across_restart_and_resets_after_fast_turn() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    let t0 = OffsetDateTime::now_utc();
    usage(&control, &old, 100_000, 1_000_000).await;
    finish(&control, &old, EventType::TurnCompleted).await;

    // First idle check records the persisted idle timer.
    conversation.reconcile_generations(t0).await.unwrap();
    assert_eq!(
        current(&conversation, &id).await.as_deref(),
        Some(old.as_str())
    );

    // Across restart, elapsed time continues from the persisted idle_since.
    let recovered = test_conversation(control.clone()).await;
    recovered
        .reconcile_generations(t0 + Duration::seconds(299))
        .await
        .unwrap();
    assert_eq!(
        current(&recovered, &id).await.as_deref(),
        Some(old.as_str())
    );

    // A fast turn completing between checks changes current_turn_id and resets idle_since.
    recovered.send(&id, "fast turn").await.unwrap();
    finish(&control, &old, EventType::TurnCompleted).await;
    let t1 = t0 + Duration::minutes(6);
    recovered.reconcile_generations(t1).await.unwrap();
    assert_eq!(
        current(&recovered, &id).await.as_deref(),
        Some(old.as_str())
    );

    // Restarting again keeps counting from the reset timer and retires at 5 minutes.
    let restarted = test_conversation(control.clone()).await;
    restarted
        .reconcile_generations(t1 + Duration::seconds(299))
        .await
        .unwrap();
    assert_eq!(
        current(&restarted, &id).await.as_deref(),
        Some(old.as_str())
    );
    restarted
        .reconcile_generations(t1 + Duration::minutes(5))
        .await
        .unwrap();
    assert_eq!(current(&restarted, &id).await, None);
}

#[tokio::test]
async fn legacy_bot_resumes_in_its_recorded_mode_and_reloads_in_bot_mode() {
    let (root, pool, client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    control
        .session_commands()
        .abort_session(&old)
        .await
        .unwrap();
    // Model the creation event persisted by a pre-guardrails Bot.
    sqlx::query("UPDATE events SET payload=json_set(payload, '$.mode', 'memory') WHERE session_id=? AND event_type='session.created'")
        .bind(&old)
        .execute(&pool)
        .await
        .unwrap();
    control
        .session_commands()
        .resume_session(&old, root.path())
        .await
        .unwrap();
    assert_eq!(
        client.session_modes.lock().unwrap()[&old],
        pontia_core::SessionMode::Memory
    );
    conversation.reload(&id).await.unwrap();
    conversation.send(&id, "continue").await.unwrap();
    let next = current(&conversation, &id).await.unwrap();
    assert_ne!(old, next);
    assert_eq!(
        client.session_modes.lock().unwrap()[&next],
        pontia_core::SessionMode::Bot
    );
}

#[tokio::test]
async fn reload_exits_a_processing_session_and_defers_the_next_generation_until_input() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    status::start(&control, &old).await;
    *client.steer.lock().unwrap() = Some(false);
    let queued = conversation.send(&id, "also remember this").await.unwrap();
    assert!(matches!(
        queued.delivery,
        Some(pontia_bot::BotInputDelivery::Queued)
    ));
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Processing
    );
    let mut events = control.agent_events().subscribe();
    let history = conversation.chat(&id).await.unwrap().messages;
    let mut updates = conversation.subscribe(&id);
    conversation.reload(&id).await.unwrap();
    assert!(matches!(updates.try_recv(), Ok(ConversationUpdate::Reset)));
    let retired = control
        .queries()
        .session_snapshot(&old)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(retired.state, "exited");
    assert!(
        control
            .inbox_commands()
            .list_messages(&old)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(retired.turns.iter().any(|turn| turn.state == "interrupted"));
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Idle
    );
    conversation.reload(&id).await.unwrap();
    assert_eq!(current(&conversation, &id).await, None);
    assert_eq!(conversation.chat(&id).await.unwrap().messages, history);
    conversation.send(&id, "continue").await.unwrap();
    let next = current(&conversation, &id).await.unwrap();
    assert_ne!(next, old);
    assert!(
        instructions(&control, &next)
            .await
            .contains(&history.last().unwrap().id)
    );
    let exit = loop {
        let event = events.try_recv().unwrap();
        if event.session_id == old && event.event_type == EventType::SessionExited {
            break event;
        }
    };
    assert!(
        conversation
            .event_update(&id, &exit)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Processing
    );
}

#[tokio::test]
async fn an_in_flight_reply_cannot_commit_after_its_generation_is_detached() {
    let (_root, pool, _client, _control, conversation) = fixture().await;
    let (id, session) = bot(&conversation).await;
    let history = conversation.chat(&id).await.unwrap().messages;
    // Stage the pointer change so the reply still reads the old generation at authorization.
    let mut switch = pool.begin().await.unwrap();
    sqlx::query("UPDATE bots SET current_session_id = NULL WHERE bot_id = ?")
        .bind(&id)
        .execute(&mut *switch)
        .await
        .unwrap();
    let mut updates = conversation.subscribe(&id);
    let reply = conversation.send_to_user(ReplyRequest {
        session_id: session,
        input: Reply {
            topic_summary: None,
            message: "late reply".into(),
            todo: false,
            thread: ReplyThread::None,
            attach_user_messages: vec![],
            resolve_todos: vec![],
        },
    });
    let detach = async {
        assert!(matches!(
            updates.recv().await.unwrap(),
            ConversationUpdate::Typing
        ));
        switch.commit().await.unwrap();
    };
    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(reply, detach)
    })
    .await
    .unwrap();
    assert!(matches!(
        result,
        Err(Error::Conflict {
            code: "bot_session_required",
            ..
        })
    ));
    assert_eq!(conversation.chat(&id).await.unwrap().messages, history);
}

#[tokio::test]
async fn failed_busy_reload_preserves_the_current_generation_for_retry() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    *client.fail_next_exit.lock().unwrap() = true;
    assert!(matches!(
        conversation.reload(&id).await,
        Err(Error::Unavailable(_))
    ));
    assert_eq!(
        current(&conversation, &id).await.as_deref(),
        Some(old.as_str())
    );
    assert_eq!(
        conversation.chat(&id).await.unwrap().status,
        WorkStatus::Processing
    );
    conversation.reload(&id).await.unwrap();
    assert_eq!(current(&conversation, &id).await, None);
}

#[tokio::test]
async fn idle_rotation_retires_an_exited_runtime_without_its_control_peer() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let (id, old) = bot(&conversation).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    usage(&control, &old, 95_001, 1_000_000).await;
    reconcile(&conversation).await;
    exit_runtime(&control, &old).await;
    client.exit_unavailable.lock().unwrap().insert(old.clone());

    conversation
        .reconcile_generations(OffsetDateTime::now_utc() + Duration::minutes(5))
        .await
        .unwrap();

    assert_eq!(current(&conversation, &id).await, None);
    assert_eq!(
        control
            .queries()
            .get_session(&old)
            .await
            .unwrap()
            .unwrap()
            .state,
        "exited"
    );
}

#[tokio::test]
async fn reload_retires_an_exited_runtime_without_its_control_peer() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let (id, old) = bot(&conversation).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    exit_runtime(&control, &old).await;
    client.exit_unavailable.lock().unwrap().insert(old.clone());

    conversation.reload(&id).await.unwrap();

    assert_eq!(current(&conversation, &id).await, None);
    assert_eq!(
        control
            .queries()
            .get_session(&old)
            .await
            .unwrap()
            .unwrap()
            .state,
        "exited"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn failed_rotation_does_not_block_one_unavailable_session_replacement() {
    let (_root, _pool, client, control, conversation) = fixture().await;
    let _exits = report_exits(&control);
    let (id, old) = bot(&conversation).await;
    finish(&control, &old, EventType::TurnCompleted).await;
    usage(&control, &old, 300_000, 1_000_000).await;
    *client.fail_next_exit.lock().unwrap() = true;
    let (entered, release) = exit_gate(&client);
    let rotating = {
        let conversation = conversation.clone();
        tokio::spawn(async move {
            conversation
                .reconcile_generations(OffsetDateTime::now_utc())
                .await
                .unwrap();
        })
    };
    entered.await.unwrap();

    let mut updates = conversation.subscribe(&id);
    let sending = {
        let conversation = conversation.clone();
        let id = id.clone();
        tokio::spawn(async move { conversation.send(&id, "heal after rotation failure").await })
    };
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            if matches!(
                updates.recv().await.unwrap(),
                ConversationUpdate::Message { message }
                    if message.content == "heal after rotation failure"
            ) {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    usage(&control, &old, 0, 1_000_000).await;
    client.unavailable.lock().unwrap().insert(old.clone());
    release.send(()).unwrap();

    rotating.await.unwrap();
    let sent = sending.await.unwrap().unwrap();
    assert_eq!(sent.message.status, MessageStatus::Normal);
    let inputs = client.inputs.lock().unwrap();
    assert_eq!(
        inputs
            .iter()
            .filter(|input| input.input.ends_with("heal after rotation failure"))
            .count(),
        2
    );
    assert_ne!(inputs.last().unwrap().session_id, old);
}

#[tokio::test]
async fn topic_rotates_after_compaction_then_retires_at_its_idle_deadline() {
    let (_root, pool, _, control, service) = fixture().await;
    let _exits = report_exits(&control);
    let (bot, main) = bot(&service).await;
    let topic = service
        .create_topic(
            &bot,
            serde_json::from_value(json!({"title":"Review","first_message":"Start"})).unwrap(),
        )
        .await
        .unwrap()
        .topic;
    let current_topic = async || -> Option<String> {
        sqlx::query_scalar("SELECT s.session_id FROM bot_topics t JOIN sessions s ON s.application_ref=t.session_ref AND s.application_id='bot' WHERE t.id=?")
            .bind(&topic.id).fetch_optional(&pool).await.unwrap()
    };
    let first = current_topic().await.unwrap();
    session_fact(
        &control,
        &first,
        EventType::SessionCompactionCompleted,
        json!({"operation_id":"compact","trigger":"threshold"}),
    )
    .await;
    reconcile(&service).await;
    assert_eq!(current_topic().await.as_ref(), Some(&first));
    finish(&control, &first, EventType::TurnCompleted).await;
    reconcile(&service).await;
    let second = current_topic().await.unwrap();
    assert_ne!(first, second);
    service
        .send_in_topic(&bot, "Continue", Some(&topic.id))
        .await
        .unwrap();
    usage(&control, &second, 100_000, 1_000_000).await;
    finish(&control, &second, EventType::TurnCompleted).await;
    let now = OffsetDateTime::now_utc();
    service.reconcile_generations(now).await.unwrap();
    service
        .reconcile_generations(now + Duration::minutes(6))
        .await
        .unwrap();
    assert!(current_topic().await.is_none());
    service
        .send_in_topic(&bot, "Resume", Some(&topic.id))
        .await
        .unwrap();
    assert_ne!(current_topic().await.unwrap(), second);
    assert_eq!(current(&service, &bot).await, Some(main));
}

#[tokio::test]
async fn topic_configuration_change_retires_idle_and_finishes_busy_turns() {
    let (_root, _, client, control, service) = fixture().await;
    let _exits = report_exits(&control);
    let (bot, _) = bot(&service).await;
    let new_topic = async |title| {
        let topic = service
            .create_topic(
                &bot,
                serde_json::from_value(json!({"title":title,"first_message":"Start"})).unwrap(),
            )
            .await
            .unwrap()
            .topic;
        let session = client
            .inputs
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .session_id
            .clone();
        (topic.id, session)
    };
    let (topic, idle) = new_topic("Idle").await;
    let (_, busy) = new_topic("Busy").await;
    finish(&control, &idle, EventType::TurnCompleted).await;
    let (stop, receiver) = tokio::sync::watch::channel(false);
    let runner = tokio::spawn(service.clone().run_generations(receiver));
    let mut config = bot_configuration("Bot", MODEL);
    config.reasoning_effort = Some("high".into());
    service.records().update(&bot, config).await.unwrap();
    wait_for_session_state(&control, &idle, "exited").await;
    assert!(service.require_conversation_session(&busy).await.is_ok());
    finish(&control, &busy, EventType::TurnCompleted).await;
    wait_for_session_state(&control, &busy, "exited").await;
    service
        .send_in_topic(&bot, "Continue", Some(&topic))
        .await
        .unwrap();
    let next = client
        .inputs
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .session_id
        .clone();
    assert_eq!(
        client.launched_efforts.lock().unwrap()[&next].as_deref(),
        Some("high")
    );
    stop.send(true).unwrap();
    runner.await.unwrap();
}

#[tokio::test]
async fn bound_error_waits_for_exit_then_hands_off_concurrent_inputs_once() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let (id, old) = bot(&conversation).await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let worker = helper(&helpers, &old).await;
    sqlx::query("INSERT OR IGNORE INTO agent_bindings(id,session_id,client_type,launch_cwd,client_session_key) VALUES('binding',?,'generic','/','native')")
        .bind(&old).execute(&pool).await.unwrap();
    let runtime = control
        .queries()
        .session_snapshot(&old)
        .await
        .unwrap()
        .unwrap()
        .runtimes[0]
        .clone();
    let failure = json!({"category":"protocol","summary":"Transport lost","code":"disconnected","retryable":false});
    control
        .event_ingest_service()
        .ingest_pontia_event(pontia_agent_control::PontiaEvent::new(
            &old,
            None,
            pontia_agent_control::PontiaEventSource::RuntimeManager,
            "generic",
            pontia_agent_control::PontiaEventType::SessionError,
            json!({"runtime_id":runtime.runtime_id,"failure":failure}),
        ))
        .await
        .unwrap();
    for input in ["unknown one", "unknown two"] {
        assert_eq!(
            conversation.send(&id, input).await.unwrap().message.status,
            MessageStatus::Failed
        );
    }
    let chat = conversation.chat(&id).await.unwrap();
    let notices: Vec<_> = chat
        .notices
        .iter()
        .filter(|n| n.kind == "bot.generation_failed")
        .collect();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].session_id.as_deref(), Some(old.as_str()));
    assert_eq!(serde_json::to_value(&notices[0].failure).unwrap(), failure);
    assert_eq!(current(&conversation, &id).await.as_ref(), Some(&old));

    GenericRuntimeManager
        .terminate_session(&runtime.runtime_id)
        .unwrap();
    control
        .event_ingest_service()
        .ingest_pontia_event(pontia_agent_control::PontiaEvent::new(
            &old,
            None,
            pontia_agent_control::PontiaEventSource::RuntimeManager,
            "generic",
            pontia_agent_control::PontiaEventType::RuntimeExited,
            json!({"runtime_id":runtime.runtime_id,"role":runtime.role}),
        ))
        .await
        .unwrap();
    *client.fail_next_launch.lock().unwrap() = true;
    let before = client.inputs.lock().unwrap().len();
    let (user, reply) = tokio::join!(
        conversation.send(&id, "fresh"),
        helpers.execute(HelperRequest {
            session_id: worker,
            command: HelperCommand::Reply {
                message: "finished".into()
            }
        })
    );
    assert_eq!(user.unwrap().message.status, MessageStatus::Normal);
    assert_eq!(reply.unwrap()["delivery"]["status"], "accepted");
    let next = current(&conversation, &id).await.unwrap();
    assert_ne!(old, next);
    let inputs = client.inputs.lock().unwrap();
    assert_eq!(inputs.len(), before + 2);
    assert!(inputs[before..].iter().all(|input| input.session_id == next
        && !input.input.contains("unknown")
        && !input.input.ends_with("start")));
}

#[tokio::test]
async fn acp_handoff_waits_for_the_native_recovery_result() {
    const ACP: pontia_agent_control::client_contract::AgentClientSpec =
        pontia_agent_control::client_contract::AgentClientSpec {
            client_type: "acp",
            ..BOT_CLIENT
        };
    let (_root, pool, client, control, conversation) = fixture_with_client(&ACP).await;
    let mut config = bot_configuration("Bot", MODEL);
    config.client_type = "acp".into();
    let id = conversation.records().create(config).await.unwrap().bot_id;
    conversation.send(&id, "old").await.unwrap();
    let old = current(&conversation, &id).await.unwrap();
    let runtime = control
        .queries()
        .session_snapshot(&old)
        .await
        .unwrap()
        .unwrap()
        .runtimes[0]
        .clone();
    sqlx::query("INSERT OR IGNORE INTO agent_bindings(id,session_id,client_type,launch_cwd,client_session_key) VALUES('binding',?,'acp','/','native')")
        .bind(&old).execute(&pool).await.unwrap();
    GenericRuntimeManager
        .terminate_session(&runtime.runtime_id)
        .unwrap();
    use pontia_agent_control::PontiaEventType as Event;
    let report = async |kind, reason: &str| {
        control
            .event_ingest_service()
            .ingest_pontia_event(pontia_agent_control::PontiaEvent::new(
                &old,
                None,
                pontia_agent_control::PontiaEventSource::RuntimeManager,
                "acp",
                kind,
                json!({"runtime_id":runtime.runtime_id,"role":runtime.role,"reason": reason}),
            ))
            .await
            .unwrap();
    };
    report(Event::SessionError, "acp_runtime_exited").await;
    report(Event::RuntimeExited, "peer_exited").await;
    assert!(conversation.deliver_input(&id, "pending").await.is_err());
    assert_eq!(current(&conversation, &id).await.as_ref(), Some(&old));
    report(Event::SessionResuming, "resume").await;
    report(Event::SessionError, "acp_recovery_failed").await;
    conversation.deliver_input(&id, "fresh").await.unwrap();
    assert_ne!(current(&conversation, &id).await.as_ref(), Some(&old));
    let inputs = client.inputs.lock().unwrap();
    assert_eq!(inputs.len(), 2);
    assert!(inputs[1].input.ends_with("fresh"));
}
