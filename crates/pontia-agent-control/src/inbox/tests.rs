use super::*;
use pontia_core::domain::EventType;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use std::sync::atomic::Ordering;

#[tokio::test]
async fn runtime_scoped_exit_and_interrupt_reject_replaced_instances_before_native_control() {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite(&format!(
        "sqlite://{}",
        root.path().join("test.db").display()
    ))
    .await
    .unwrap();
    run_migrations(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO sessions(session_id,client_type,state) VALUES ('session','test-channel','idle')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO session_runtimes(session_id, runtime_id, role, state, created_at) VALUES ('session', 'replacement', 'generic_control', 'running', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))"#).execute(&pool).await.unwrap();
    let channel = crate::clients::testing::channel();
    let state = crate::AgentControl::builder(pool.clone(), root.path().into())
        .clients(crate::clients::testing::clients_with_channel(
            channel.clone(),
        ))
        .build();
    let session = state.session_commands();
    for error in [
        session
            .ensure_current_runtime("session", "old")
            .await
            .unwrap_err(),
        session
            .request_exit("session", Some("old"))
            .await
            .unwrap_err(),
        state
            .turn_commands()
            .interrupt_turn_for_runtime("session", "turn", "old")
            .await
            .unwrap_err(),
    ] {
        assert!(matches!(error, Error::StateConflict(_)));
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM events")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn cloned_control_preserves_session_actor_and_event_wakeup() {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    let channel = crate::clients::testing::channel();
    let state = crate::AgentControl::builder(pool.clone(), root.path().into())
        .clients(crate::clients::testing::clients_with_channel(
            channel.clone(),
        ))
        .build();
    sqlx::query("INSERT INTO sessions(session_id,client_type,state) VALUES ('session','test-channel','idle')").execute(&pool).await.unwrap();
    sqlx::query(r#"INSERT INTO session_runtimes(session_id, runtime_id, role, state, created_at) VALUES ('session', 'runtime', 'generic_control', 'running', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))"#).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO agent_bindings(id,session_id,client_type,launch_cwd,client_session_key,metadata) VALUES ('binding','session','test-channel','/unused','native','{}')").execute(&pool).await.unwrap();
    state
        .event_ingest_service()
        .report_fact(crate::ReportedFact {
            session_id: "session".into(),
            turn_id: None,
            report_key: None,
            fact_type: pontia_core::domain::EventType::SessionReady,
            data: json!({"runtime_id":"runtime"}),
        })
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET state='starting' WHERE session_id='session'")
        .execute(&pool)
        .await
        .unwrap();
    let authenticated = state.clone();
    let crate::SendOutcome::Queued { message_id, .. } = authenticated
        .inbox_commands()
        .send("session", "queued".into(), crate::SendMode::Queue)
        .await
        .unwrap()
    else {
        panic!("input must remain queued while the session is starting");
    };
    assert!(channel.input.lock().unwrap().is_empty());
    sqlx::query("UPDATE sessions SET state='idle' WHERE session_id='session'")
        .execute(&pool)
        .await
        .unwrap();
    authenticated
        .event_ingest_service()
        .control_available("session");
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            if authenticated
                .inbox_commands()
                .get_message("session", &message_id)
                .await
                .unwrap()
                .is_none()
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(*channel.input.lock().unwrap(), ["queued"]);
    authenticated.inbox_commands().stop_scheduling().await;
}

async fn connected_inbox() -> (
    tempfile::TempDir,
    crate::AgentControl,
    std::sync::Arc<crate::clients::testing::Channel>,
) {
    let root = tempfile::tempdir().unwrap();
    let pool = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&pool).await.unwrap();
    let channel = crate::clients::testing::channel();
    let state = crate::AgentControl::builder(pool.clone(), root.path().into())
        .clients(crate::clients::testing::clients_with_channel(
            channel.clone(),
        ))
        .build();
    sqlx::query("INSERT INTO sessions(session_id,client_type,state) VALUES ('session','test-channel','idle')").execute(&pool).await.unwrap();
    sqlx::query(r#"INSERT INTO session_runtimes(session_id, runtime_id, role, state, created_at) VALUES ('session', 'runtime', 'generic_control', 'running', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))"#).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO agent_bindings(id,session_id,client_type,launch_cwd,client_session_key,metadata) VALUES ('binding','session','test-channel','/unused','native','{}')").execute(&pool).await.unwrap();
    state
        .event_ingest_service()
        .report_fact(crate::ReportedFact {
            session_id: "session".into(),
            turn_id: None,
            report_key: None,
            fact_type: pontia_core::domain::EventType::SessionReady,
            data: json!({"runtime_id":"runtime"}),
        })
        .await
        .unwrap();
    state.inbox_commands().stop_scheduling().await;
    (root, state, channel)
}

#[tokio::test]
async fn steer_active_requires_a_busy_session_and_a_current_turn() {
    let (_root, state, channel) = connected_inbox().await;
    let inbox = state.inbox_commands();
    for session_state in ["idle", "busy", "waiting_for_interaction"] {
        sqlx::query("UPDATE sessions SET state=? WHERE session_id='session'")
            .bind(session_state)
            .execute(&inbox.pool)
            .await
            .unwrap();
        assert!(matches!(
            inbox.steer_active("session", "task".into()).await,
            Err(crate::DeliveryError::StateChanged(_))
        ));
    }
    assert!(channel.input.lock().unwrap().is_empty());
    assert!(inbox.list_messages("session").await.unwrap().is_empty());
}

#[tokio::test]
async fn steer_active_delivers_to_the_current_turn_and_only_queues_unsupported_input() {
    let (_root, state, channel) = connected_inbox().await;
    let inbox = state.inbox_commands();
    let events = state.event_ingest_service();
    let turn = events
        .report_fact(crate::ReportedFact {
            session_id: "session".into(),
            turn_id: None,
            report_key: None,
            fact_type: EventType::TurnStarted,
            data: json!({"runtime_id":"runtime"}),
        })
        .await
        .unwrap();
    assert_eq!(
        inbox.steer_active("session", "one".into()).await.unwrap(),
        SendOutcome::Delivered
    );
    *channel.next_error.lock().unwrap() = Some(Error::StateConflict("turn ended".into()));
    assert!(matches!(
        inbox.steer_active("session", "two".into()).await,
        Err(crate::DeliveryError::StateChanged(_))
    ));
    *channel.next_error.lock().unwrap() = Some(Error::Unsupported("cannot steer".into()));
    assert!(matches!(
        inbox.steer_active("session", "three".into()).await.unwrap(),
        SendOutcome::Queued { .. }
    ));
    assert_eq!(*channel.input.lock().unwrap(), ["one"]);
    let first_terminal = events
        .report_fact(crate::ReportedFact {
            session_id: "session".into(),
            turn_id: turn.turn_id,
            report_key: None,
            fact_type: EventType::TurnCompleted,
            data: json!({"runtime_id":"runtime"}),
        })
        .await
        .unwrap();
    assert!(
        inbox
            .has_unsettled_input_after("session", &first_terminal.event_id)
            .await
            .unwrap()
    );
    inbox.drain_inbox("session").await.unwrap();
    assert_eq!(*channel.input.lock().unwrap(), ["one", "three"]);
    assert!(
        inbox
            .has_unsettled_input_after("session", &first_terminal.event_id)
            .await
            .unwrap()
    );
    complete_first_turn(&events).await;
    let last = inbox
        .queries
        .latest_terminal_event("session", None, None)
        .await
        .unwrap()
        .unwrap();
    inbox
        .scheduler
        .session("session")
        .set_phase(SessionPhase::Busy);
    assert!(
        !inbox
            .has_unsettled_input_after("session", &last.event_id)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn immediate_send_delivers_without_creating_a_queue_row() {
    let (_root, state, channel) = connected_inbox().await;

    let outcome = state
        .inbox_commands()
        .send("session", "now".into(), crate::SendMode::Immediate)
        .await
        .unwrap();

    assert_eq!(outcome, crate::SendOutcome::Delivered);
    assert_eq!(*channel.input.lock().unwrap(), ["now"]);
    assert!(
        state
            .inbox_commands()
            .list_messages("session")
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn uncertain_immediate_send_is_not_retried_or_queued() {
    let (_root, state, channel) = connected_inbox().await;
    *channel.next_error.lock().unwrap() = Some(Error::ControlUnknown("lost receipt".into()));

    let error = state
        .inbox_commands()
        .send("session", "once".into(), crate::SendMode::Immediate)
        .await
        .unwrap_err();

    assert!(matches!(error, crate::DeliveryError::Uncertain(_)));
    assert_eq!(*channel.input.lock().unwrap(), ["once"]);
    assert!(
        state
            .inbox_commands()
            .list_messages("session")
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn successful_queued_send_deletes_its_row() {
    let (_root, state, channel) = connected_inbox().await;

    let outcome = state
        .inbox_commands()
        .send(
            "session",
            crate::InputPayload::from("queued").force_queue(),
            crate::SendMode::Queue,
        )
        .await
        .unwrap();

    assert_eq!(outcome, crate::SendOutcome::Delivered);
    assert_eq!(*channel.input.lock().unwrap(), ["queued"]);
    assert!(
        state
            .inbox_commands()
            .list_messages("session")
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn ready_during_first_delivery_defers_auto_exit_until_turn_completion() {
    let (_root, state, channel) = connected_inbox().await;
    let commands = state.session_commands();
    let inbox = state.inbox_commands();
    let events = state.event_ingest_service();
    channel.ready_on_start.store(true, Ordering::SeqCst);
    commands.exit_when_done("session").await.unwrap();
    assert_eq!(
        inbox
            .send(
                "session",
                InputPayload::from("task").force_queue(),
                SendMode::Queue
            )
            .await
            .unwrap(),
        SendOutcome::Delivered
    );
    commands.auto_exit_if_done("session").await.unwrap();
    assert_eq!(channel.exit_requests.load(Ordering::SeqCst), 0);

    events
        .report_client_fact(
            "session",
            Some("runtime"),
            EventType::SessionReady,
            json!({}),
        )
        .await
        .unwrap();
    commands.auto_exit_if_done("session").await.unwrap();
    assert_eq!(channel.exit_requests.load(Ordering::SeqCst), 0);

    complete_first_turn(&events).await;
    commands.auto_exit_if_done("session").await.unwrap();
    assert_eq!(channel.exit_requests.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn rejected_start_after_ready_allows_the_next_queued_delivery() {
    let (_root, state, channel) = connected_inbox().await;
    channel.ready_on_start.store(true, Ordering::SeqCst);
    *channel.next_error.lock().unwrap() = Some(Error::Domain("rejected".into()));
    let inbox = state.inbox_commands();
    assert!(matches!(
        inbox.send("session", "first".into(), SendMode::Queue).await,
        Err(crate::DeliveryError::Rejected(_))
    ));
    let outcome = inbox
        .send(
            "session",
            InputPayload::from("second").force_queue(),
            SendMode::Queue,
        )
        .await
        .unwrap();
    assert_eq!(outcome, SendOutcome::Delivered);
    assert_eq!(*channel.input.lock().unwrap(), ["second"]);
}

#[tokio::test]
async fn offline_start_can_return_control_to_the_caller_without_enqueuing_a_duplicate() {
    for mode in [SendMode::Queue, SendMode::SafeInterrupt] {
        let (_root, state, channel) = connected_inbox().await;
        let inbox = state.inbox_commands();
        *channel.next_error.lock().unwrap() = Some(Error::Unavailable("offline".into()));
        let input = crate::InputPayload::from("first")
            .with_metadata(json!({"queue_on_unavailable": false}));
        assert!(matches!(
            inbox.send("session", input, mode).await,
            Err(crate::DeliveryError::Offline(_))
        ));
        assert!(inbox.list_messages("session").await.unwrap().is_empty());

        *channel.next_error.lock().unwrap() = Some(Error::Unavailable("offline".into()));
        assert!(matches!(
            inbox.send("session", "second".into(), mode).await.unwrap(),
            SendOutcome::Queued {
                interrupting: false,
                ..
            }
        ));
        assert_eq!(
            inbox.list_messages("session").await.unwrap()[0].input,
            "second"
        );
    }
}

#[tokio::test]
async fn offline_queued_send_remains_pending() {
    let (_root, state, channel) = connected_inbox().await;
    *channel.next_error.lock().unwrap() = Some(Error::Unavailable("channel offline".into()));

    let crate::SendOutcome::Queued { message_id, .. } = state
        .inbox_commands()
        .send(
            "session",
            crate::InputPayload::from("queued").force_queue(),
            crate::SendMode::Queue,
        )
        .await
        .unwrap()
    else {
        panic!("offline input must remain queued");
    };

    let message = state
        .inbox_commands()
        .get_message("session", &message_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message.input, "queued");
}

#[tokio::test]
async fn state_changed_delivery_remains_pending_and_retries_once() {
    let (_root, state, channel) = connected_inbox().await;
    *channel.next_error.lock().unwrap() = Some(Error::Conflict {
        code: "input_busy",
        message: "became busy".into(),
    });

    let crate::SendOutcome::Queued { message_id, .. } = state
        .inbox_commands()
        .send(
            "session",
            crate::InputPayload::from("queued").force_queue(),
            crate::SendMode::Queue,
        )
        .await
        .unwrap()
    else {
        panic!("state change must leave input queued");
    };

    assert!(channel.input.lock().unwrap().is_empty());
    assert!(
        state
            .inbox_commands()
            .get_message("session", &message_id)
            .await
            .unwrap()
            .is_some()
    );

    state.inbox_commands().drain_inbox("session").await.unwrap();

    assert_eq!(*channel.input.lock().unwrap(), ["queued"]);
    assert!(
        state
            .inbox_commands()
            .get_message("session", &message_id)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn queued_messages_are_fifo_and_cancelled_input_is_not_sent() {
    let (_root, state, channel) = connected_inbox().await;
    let inbox = state.inbox_commands();
    sqlx::query("UPDATE sessions SET state='busy' WHERE session_id='session'")
        .execute(&state.db())
        .await
        .unwrap();
    let mut changes = state.agent_events().subscribe_state();
    let mut message_ids = Vec::new();
    for index in 0..3 {
        let crate::SendOutcome::Queued { message_id, .. } = inbox
            .send("session", index.to_string().into(), crate::SendMode::Queue)
            .await
            .unwrap()
        else {
            panic!("busy session input must be queued");
        };
        message_ids.push(message_id);
    }
    inbox
        .cancel_message("session", &message_ids[1])
        .await
        .unwrap();
    sqlx::query("UPDATE sessions SET state='idle' WHERE session_id='session'")
        .execute(&state.db())
        .await
        .unwrap();

    inbox.drain_inbox("session").await.unwrap();
    complete_first_turn(&state.event_ingest_service()).await;
    inbox.drain_inbox("session").await.unwrap();

    for _ in 0..6 {
        assert_eq!(
            changes.try_recv().unwrap(),
            crate::StateChange::SessionStateChange {
                session_id: "session".into(),
                scope: crate::SessionStateScope::Queue
            }
        );
    }
    assert_eq!(*channel.input.lock().unwrap(), ["0", "2"]);
    assert!(inbox.list_messages("session").await.unwrap().is_empty());
}

async fn complete_first_turn(events: &crate::EventIngestService) {
    let mut turn_id = None;
    for fact_type in [EventType::TurnStarted, EventType::TurnCompleted] {
        turn_id = events
            .report_fact(crate::ReportedFact {
                session_id: "session".into(),
                turn_id,
                report_key: None,
                fact_type,
                data: json!({"runtime_id":"runtime"}),
            })
            .await
            .unwrap()
            .turn_id;
    }
}

#[tokio::test]
async fn queued_dispatch_failures_leave_one_diagnostic_per_discarded_message() {
    let (_root, state, channel) = connected_inbox().await;
    let inbox = state.inbox_commands();
    for error in [
        Error::Domain("rejected".into()),
        Error::Unsupported("unsupported".into()),
        Error::ControlUnknown("receipt lost".into()),
    ] {
        *channel.next_error.lock().unwrap() = Some(error);
        inbox
            .send(
                "session",
                InputPayload::from("input").force_queue(),
                SendMode::Queue,
            )
            .await
            .unwrap_err();
    }
    assert!(inbox.list_messages("session").await.unwrap().is_empty());
    let failures: Vec<(String,String)> = sqlx::query_as("SELECT payload ->> '$.message_id', payload ->> '$.failure.category' FROM events WHERE event_type='inbox.message_failed'")
        .fetch_all(&inbox.pool).await.unwrap();
    assert_eq!(failures.len(), 3);
    assert!(
        failures
            .iter()
            .all(|(id, category)| !id.is_empty() && category == "protocol")
    );
}

#[tokio::test]
async fn malformed_structured_failure_is_a_permanent_report_error() {
    let (_root, state, _) = connected_inbox().await;
    let error = state
        .event_ingest_service()
        .report_fact(crate::ReportedFact {
            session_id: "session".into(),
            turn_id: None,
            report_key: None,
            fact_type: EventType::SessionExited,
            data: json!({"runtime_id":"runtime","failure":{"category":"quota"}}),
        })
        .await
        .unwrap_err();
    assert!(matches!(error, crate::EventReportError::InvalidFact(_)));
}

#[tokio::test]
async fn late_failed_receipt_settles_queued_input_after_the_client_completed_the_turn() {
    let (_root, state, _) = connected_inbox().await;
    let inbox = state.inbox_commands();
    inbox
        .queue_input_locked("queued", "session", &"task".into())
        .await
        .unwrap();
    let events = state.event_ingest_service();
    let started = events
        .report_fact(crate::ReportedFact {
            session_id: "session".into(),
            turn_id: None,
            report_key: None,
            fact_type: EventType::TurnStarted,
            data: json!({"runtime_id":"runtime"}),
        })
        .await
        .unwrap();
    let turn = started.turn_id.unwrap();
    events
        .report_fact(crate::ReportedFact {
            session_id: "session".into(),
            turn_id: Some(turn.clone()),
            report_key: None,
            fact_type: EventType::TurnCompleted,
            data: json!({"runtime_id":"runtime"}),
        })
        .await
        .unwrap();
    events
        .ingest_pontia_event(crate::PontiaEvent::new(
            "session",
            Some(turn.clone()),
            crate::PontiaEventSource::RuntimeManager,
            "test-channel",
            crate::PontiaEventType::TurnDispatchFailed,
            json!({"message_id":"queued","failure":{"message":"lost receipt"}}),
        ))
        .await
        .unwrap();
    assert!(inbox.list_messages("session").await.unwrap().is_empty());
    let view = inbox
        .queries
        .get_turn("session", &turn)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view.state, "completed");
    assert!(view.failure.is_none());
}

async fn turn_fact(
    state: &crate::AgentControl,
    fact_type: EventType,
    turn_id: Option<String>,
) -> Option<String> {
    state
        .event_ingest_service()
        .report_fact(crate::ReportedFact {
            session_id: "session".into(),
            turn_id,
            report_key: None,
            fact_type,
            data: json!({"runtime_id":"runtime"}),
        })
        .await
        .unwrap()
        .turn_id
}

#[tokio::test]
async fn safe_interrupt_starts_an_idle_turn_without_interrupting() {
    let (_root, state, channel) = connected_inbox().await;
    let inbox = state.inbox_commands();
    assert_eq!(
        inbox
            .send("session", "now".into(), SendMode::SafeInterrupt)
            .await
            .unwrap(),
        SendOutcome::Delivered
    );
    assert_eq!(*channel.input.lock().unwrap(), ["now"]);
    assert_eq!(channel.interrupt_requests.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn idle_safe_interrupt_respects_an_existing_queue_and_legacy_receipts() {
    let (_root, state, channel) = connected_inbox().await;
    let inbox = state.inbox_commands();
    inbox
        .queue_input_locked("old", "session", &"old".into())
        .await
        .unwrap();
    let receipt = inbox
        .send("session", "new".into(), SendMode::SafeInterrupt)
        .await
        .unwrap();
    let messages = inbox.list_messages("session").await.unwrap();
    assert_eq!(messages[0].message_id, "old");
    let legacy = json!({"status":"queued","message_id":messages[1].message_id});
    assert_eq!(serde_json::to_value(&receipt).unwrap(), legacy);
    assert_eq!(
        serde_json::from_value::<SendOutcome>(legacy).unwrap(),
        receipt
    );
    assert!(channel.input.lock().unwrap().is_empty());
    assert_eq!(channel.interrupt_requests.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn interrupts_precede_older_queue_entries_and_keep_fifo_order() {
    for mode in [SendMode::SafeInterrupt, SendMode::Interrupt] {
        let (_root, state, channel) = connected_inbox().await;
        let inbox = state.inbox_commands();
        let turn = turn_fact(&state, EventType::TurnStarted, None).await;
        for (text, mode) in [
            ("background", SendMode::Queue),
            ("first", mode),
            ("second", SendMode::SafeInterrupt),
        ] {
            let receipt = inbox.send("session", text.into(), mode).await.unwrap();
            let SendOutcome::Queued { interrupting, .. } = receipt else {
                panic!("expected queued")
            };
            assert_eq!(interrupting, mode == SendMode::SafeInterrupt);
        }
        let requests = state
            .queries()
            .list_events_by_type(
                "session",
                EventType::TurnInterruptRequested,
                turn.as_deref(),
            )
            .await
            .unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests.iter().all(|payload| payload["origin"] == "system"));
        assert_eq!(channel.interrupt_requests.load(Ordering::SeqCst), 2);
        assert!(channel.input.lock().unwrap().is_empty());
        let messages = inbox.list_messages("session").await.unwrap();
        assert_eq!(
            messages
                .iter()
                .map(|m| m.input.as_str())
                .collect::<Vec<_>>(),
            ["first", "second", "background"]
        );
        turn_fact(&state, EventType::TurnInterrupted, turn).await;
        for _ in 0..3 {
            inbox.drain_inbox("session").await.unwrap();
            complete_first_turn(&state.event_ingest_service()).await;
        }
        assert_eq!(
            *channel.input.lock().unwrap(),
            ["first", "second", "background"]
        );
    }
}

#[tokio::test]
async fn safe_interrupt_waits_for_tools_then_dispatches_after_the_terminal_fact() {
    let (_root, state, channel) = connected_inbox().await;
    let inbox = state.inbox_commands();
    let turn = turn_fact(&state, EventType::TurnStarted, None)
        .await
        .unwrap();
    let producer = crate::LiveOutputProducer {
        identity: crate::LiveOutputIdentity {
            session_id: "session".into(),
            turn_id: turn.clone(),
            stream_id: "stream".into(),
        },
        source: crate::LiveOutputSource::RuntimeBound {
            runtime_id: "runtime".into(),
        },
    };
    let tool = serde_json::from_value(json!({
        "kind":"tool_call","item_id":"tool","call_id":"call","tool_name":"bash",
        "arguments":{},"status":{"phase":"running"}
    }))
    .unwrap();
    state
        .live_output()
        .replace_snapshot(crate::LiveOutputSnapshotReplacement {
            producer: producer.clone(),
            sequence: 1,
            items: vec![tool],
        })
        .await
        .unwrap();
    let outcome = inbox
        .send("session", "next".into(), SendMode::SafeInterrupt)
        .await
        .unwrap();
    assert!(matches!(
        outcome,
        SendOutcome::Queued {
            interrupting: true,
            ..
        }
    ));
    assert_eq!(
        inbox.scheduler.session("session").phase(),
        SessionPhase::Busy
    );
    assert_eq!(channel.interrupt_requests.load(Ordering::SeqCst), 0);
    state
        .live_output()
        .replace_snapshot(crate::LiveOutputSnapshotReplacement {
            producer,
            sequence: 2,
            items: vec![],
        })
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while channel.interrupt_requests.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    inbox.drain_inbox("session").await.unwrap();
    assert!(channel.input.lock().unwrap().is_empty());
    turn_fact(&state, EventType::TurnInterrupted, Some(turn)).await;
    inbox.drain_inbox("session").await.unwrap();
    assert_eq!(*channel.input.lock().unwrap(), ["next"]);
}

#[tokio::test]
async fn safe_interrupt_rechecks_a_finished_turn_and_never_queues_control_errors() {
    let (_root, state, channel) = connected_inbox().await;
    let inbox = state.inbox_commands();
    let turn = turn_fact(&state, EventType::TurnStarted, None).await;
    for error in [
        Error::Unavailable("offline".into()),
        Error::ControlUnknown("unknown".into()),
        Error::StateConflict("changed".into()),
    ] {
        let (tx, rx) = tokio::sync::oneshot::channel();
        *channel.interrupt_result.lock().unwrap() = Some(rx);
        let offline = matches!(error, Error::Unavailable(_));
        let changed = matches!(error, Error::StateConflict(_));
        let (result, ()) = tokio::join!(
            inbox.send("session", "next".into(), SendMode::SafeInterrupt),
            async {
                channel.started.notified().await;
                if changed {
                    turn_fact(&state, EventType::TurnCompleted, turn.clone()).await;
                }
                tx.send(Err(error)).unwrap();
            }
        );
        if changed {
            assert_eq!(result.unwrap(), SendOutcome::Delivered);
        } else if offline {
            assert!(matches!(result, Err(crate::DeliveryError::Offline(_))));
        } else {
            assert!(matches!(result, Err(crate::DeliveryError::Uncertain(_))));
        }
        assert!(inbox.list_messages("session").await.unwrap().is_empty());
    }
    assert_eq!(*channel.input.lock().unwrap(), ["next"]);
}

async fn bot_mode(pool: &sqlx::SqlitePool) {
    sqlx::query(r#"INSERT INTO events(event_id,session_id,source,client_type,event_type,occurred_at,payload)
        VALUES ('created','session','external_api','test-channel','session.created','2026-01-01T00:00:00Z','{"mode":"bot"}')"#)
        .execute(pool).await.unwrap();
}

#[tokio::test]
async fn bot_retries_the_priority_batch_then_delivers_the_singleton_unchanged() {
    let (_root, state, channel) = connected_inbox().await;
    let inbox = state.inbox_commands();
    bot_mode(&inbox.pool).await;
    sqlx::raw_sql(
        "INSERT INTO inbox_messages(message_id,session_id,input_summary,priority) VALUES
        ('normal','session','  later  ',0), ('z','session','one',1), ('a','session','two',1)",
    )
    .execute(&inbox.pool)
    .await
    .unwrap();
    for error in [
        Error::Unavailable("offline".into()),
        Error::StateConflict("busy".into()),
    ] {
        *channel.next_error.lock().unwrap() = Some(error);
        inbox.drain_inbox("session").await.unwrap();
        assert_eq!(inbox.list_messages("session").await.unwrap().len(), 3);
    }
    inbox.drain_inbox("session").await.unwrap();
    assert_eq!(
        *channel.input.lock().unwrap(),
        ["[Message 1/2]\n\none\n\n---\n\n[Message 2/2]\n\ntwo"]
    );
    assert_eq!(inbox.list_messages("session").await.unwrap().len(), 1);
    complete_first_turn(&state.event_ingest_service()).await;
    inbox.drain_inbox("session").await.unwrap();
    assert_eq!(channel.input.lock().unwrap()[1], "  later  ");
    assert!(inbox.list_messages("session").await.unwrap().is_empty());
}

#[tokio::test]
async fn bot_terminal_failures_settle_only_the_selected_sixteen_messages() {
    let (_root, state, channel) = connected_inbox().await;
    let inbox = state.inbox_commands();
    bot_mode(&inbox.pool).await;
    for error in [
        Error::Domain("rejected".into()),
        Error::Unsupported("unsupported".into()),
        Error::ControlUnknown("uncertain".into()),
    ] {
        for i in 1..=17 {
            inbox
                .queue_input_locked(&i.to_string(), "session", &i.to_string().into())
                .await
                .unwrap();
        }
        *channel.next_error.lock().unwrap() = Some(error);
        inbox.drain_inbox("session").await.unwrap_err();
        let pending = inbox.list_messages("session").await.unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].input, "17");
        inbox.cancel_message("session", "17").await.unwrap();
    }
    let sent = channel.input.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].ends_with("[Message 16/16]\n\n16"));
}

#[tokio::test]
async fn bot_counts_utf8_and_separators_and_never_skips_an_oversized_head() {
    let (_root, state, channel) = connected_inbox().await;
    let inbox = state.inbox_commands();
    bot_mode(&inbox.pool).await;
    let large = "界".repeat(16 * 1024 - 1);
    let oversized = "x".repeat(48 * 1024 + 1);
    for input in [&large[..], "b", &oversized, "c"] {
        inbox.enqueue_if_live("session", input).await.unwrap();
    }
    for expected in [&large[..], "b", &oversized, "c"] {
        inbox.drain_inbox("session").await.unwrap();
        assert_eq!(channel.input.lock().unwrap().last().unwrap(), expected);
        complete_first_turn(&state.event_ingest_service()).await;
    }
}

#[tokio::test]
async fn delayed_interrupt_request_cannot_block_queued_delivery() {
    let (_root, state, channel) = connected_inbox().await;
    let inbox = state.inbox_commands();
    let actor = inbox.scheduler.session("session");
    let turn = turn_fact(&state, EventType::TurnStarted, None).await;
    inbox
        .send("session", "next".into(), SendMode::Interrupt)
        .await
        .unwrap();
    assert_eq!(actor.phase(), SessionPhase::Interrupting);
    let position = actor.phase_position();
    turn_fact(&state, EventType::TurnInterrupted, turn).await;
    assert_eq!(actor.phase(), SessionPhase::Idle);

    // Replay the request's phase effect after the terminal effect.
    assert!(position < actor.phase_position());
    inbox
        .scheduler
        .observe_phase("session", position, SessionPhase::Interrupting);
    assert_eq!(actor.phase(), SessionPhase::Idle);
    inbox.drain_inbox("session").await.unwrap();
    assert_eq!(*channel.input.lock().unwrap(), ["next"]);
    assert!(inbox.list_messages("session").await.unwrap().is_empty());
}

#[tokio::test]
async fn interrupt_request_committed_after_terminal_fact_keeps_actor_idle() {
    let (_root, state, _channel) = connected_inbox().await;
    let turn = turn_fact(&state, EventType::TurnStarted, None).await;
    turn_fact(&state, EventType::TurnInterrupted, turn.clone()).await;
    state
        .event_ingest_service()
        .ingest_pontia_event(crate::PontiaEvent::new(
            "session",
            turn,
            crate::PontiaEventSource::ExternalApi,
            "test-channel",
            crate::PontiaEventType::TurnInterruptRequested,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(
        state.inbox_commands().scheduler.session("session").phase(),
        SessionPhase::Idle
    );
}
