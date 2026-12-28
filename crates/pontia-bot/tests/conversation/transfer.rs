use super::*;
use pontia_bot::helpers::HelperError;

fn command(caller: &str, action: &str, input: Value) -> HelperRequest {
    serde_json::from_value(json!({"session_id":caller,"command":{"action":action,"input":input}}))
        .unwrap()
}

#[tokio::test]
async fn transfer_to_an_offline_peer_topic_moves_queued_notices_and_replies() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (a, main_a) = bot(&conversation).await;
    let (b, main_b) = bot(&conversation).await;
    let worker = helper(&helpers, &main_a).await;
    sqlx::query("INSERT INTO bot_topics(id,bot_id,title) VALUES ('review',?,'Review')")
        .bind(&b)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO bot_notifications(id,bot_id,source_session_id,content) VALUES ('pending',?,?,'Earlier notice')")
        .bind(&a).bind(&worker).execute(&pool).await.unwrap();
    let reply = |text| command(&worker, "reply", json!({"message":text}));
    helpers
        .execute(reply("Progress before handoff"))
        .await
        .unwrap();
    finish(&control, &worker, EventType::TurnCompleted).await;
    let mut old_updates = conversation.subscribe(&a);
    let mut new_updates = conversation.subscribe(&b);
    let result = helpers
        .execute(command(
            &main_a,
            "transfer",
            json!({"session_id":worker,"topic_id":"review","note":"Continue review"}),
        ))
        .await
        .unwrap();
    assert_eq!(result["bot_id"], b);
    assert!(matches!(
        old_updates.try_recv(),
        Ok(ConversationUpdate::Changed)
    ));
    assert!(
        matches!(new_updates.try_recv(),Ok(ConversationUpdate::TopicActivityChanged {topic_id}) if topic_id=="review")
    );
    let content:String = sqlx::query_scalar("SELECT content FROM bot_notifications WHERE bot_id=? AND source_session_id=? AND delivered=0")
        .bind(&b).bind(&worker).fetch_one(&pool).await.unwrap();
    for field in [
        &a,
        &worker,
        "Assigned work",
        "assigned work",
        "Workspace:",
        "State: idle",
        "first assignment",
        "Progress before handoff",
        "Continue review",
        &format!("pontia bot helper check --session-id {worker}"),
    ] {
        assert!(content.contains(field), "{field}: {content}");
    }
    let ownership = control
        .queries()
        .session_ownership(&worker)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        pontia_bot::conversation::session_bot_id(&pool, &worker, &ownership)
            .await
            .unwrap(),
        Some(b.clone())
    );
    assert!(helpers.list(&a).await.unwrap().is_empty());
    helpers
        .notification_delivery()
        .deliver_pending()
        .await
        .unwrap();
    let session = client
        .inputs
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .session_id
        .clone();
    finish(&control, &session, EventType::TurnCompleted).await;
    control
        .inbox_commands()
        .drain_inbox(&session)
        .await
        .unwrap();
    let topic_session = {
        let inputs = client.inputs.lock().unwrap();
        let notice = inputs.iter().find(|i| i.input.contains(&content)).unwrap();
        assert!(
            inputs
                .iter()
                .any(|i| i.session_id == notice.session_id && i.input.contains("Earlier notice"))
        );
        notice.session_id.clone()
    };
    assert_eq!(
        conversation
            .require_conversation_session(&topic_session)
            .await
            .unwrap(),
        (b.clone(), Some("review".into()))
    );
    finish(&control, &topic_session, EventType::TurnCompleted).await;
    helpers
        .execute(reply("Progress after handoff"))
        .await
        .unwrap();
    assert!(
        client
            .inputs
            .lock()
            .unwrap()
            .iter()
            .any(|i| i.session_id == topic_session && i.input.contains("Progress after handoff"))
    );
    for caller in [&main_a, &main_b] {
        for action in ["check", "compact", "close", "send"] {
            let mut input = json!({"session_id":worker});
            if action == "send" {
                input["message"] = json!("stale command");
            }
            assert!(
                matches!(helpers.execute(command(caller,action,input)).await, Err(HelperError::Control(Error::Conflict{message,..})) if message.contains("transferred"))
            );
        }
    }
    let to_main = command(
        &topic_session,
        "transfer",
        json!({"session_id":worker,"to_main":true}),
    );
    assert_eq!(helpers.execute(to_main).await.unwrap()["bot_id"], b);
    assert!(
        helpers
            .execute(command(
                &topic_session,
                "check",
                json!({"session_id":worker})
            ))
            .await
            .is_err()
    );
    let to_peer = command(&main_b, "transfer", json!({"session_id":worker,"bot_id":a}));
    assert_eq!(helpers.execute(to_peer).await.unwrap()["bot_id"], a);
}

#[tokio::test]
async fn competing_transfers_have_one_winner_and_one_handoff() {
    let (_root, pool, _, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, caller) = bot(&conversation).await;
    let (b, _) = bot(&conversation).await;
    let (c, _) = bot(&conversation).await;
    let worker = helper(&helpers, &caller).await;
    let snapshot = control
        .queries()
        .session_snapshot(&worker)
        .await
        .unwrap()
        .unwrap();
    let turn = control
        .queries()
        .list_turns(&worker)
        .await
        .unwrap()
        .pop()
        .unwrap();
    report(
        &control.event_ingest_service(),
        &worker,
        &snapshot.runtimes[0].runtime_id,
        &turn.turn_id,
        EventType::TurnStarted,
    )
    .await;
    let transfer = |id| {
        command(
            &caller,
            "transfer",
            json!({"session_id":worker,"bot_id":id}),
        )
    };
    let (first, second) = tokio::join!(helpers.execute(transfer(b)), helpers.execute(transfer(c)));
    assert_ne!(first.is_ok(), second.is_ok());
    let winner = first.or(second).unwrap();
    let owners: Vec<String> = sqlx::query_scalar(
        "SELECT bot_id FROM bot_notifications WHERE source_session_id=? AND delivered=0",
    )
    .bind(&worker)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(owners, [winner["bot_id"].as_str().unwrap()]);
}

#[tokio::test]
async fn ineligible_helpers_and_invalid_destinations_do_not_enqueue_handoffs() {
    let (_root, pool, _, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (a, caller) = bot(&conversation).await;
    let (b, _) = bot(&conversation).await;
    let worker = helper(&helpers, &caller).await;
    sqlx::query(
        "INSERT INTO bot_topics(id,bot_id,title,status) VALUES ('closed',?,'Closed','archived')",
    )
    .bind(&b)
    .execute(&pool)
    .await
    .unwrap();
    let retrieval = retrieval::retrieve(&helpers, &caller, None).await;
    for input in [
        json!({"session_id":worker}),
        json!({"session_id":worker,"bot_id":a}),
        json!({"session_id":worker,"bot_id":"missing"}),
        json!({"session_id":worker,"topic_id":"closed"}),
        json!({"session_id":worker,"topic_id":"missing"}),
        json!({"session_id":worker,"bot_id":b,"topic_id":"closed"}),
        json!({"session_id":retrieval,"bot_id":b}),
    ] {
        assert!(
            helpers
                .execute(command(&caller, "transfer", input.clone()))
                .await
                .is_err(),
            "{input}"
        );
    }
    let transfer = || command(&caller, "transfer", json!({"session_id":worker,"bot_id":b}));
    sqlx::query("UPDATE bot_helpers SET bot_close_requested_after_position=0 WHERE session_id=?")
        .bind(&worker)
        .execute(&pool)
        .await
        .unwrap();
    assert!(helpers.execute(transfer()).await.is_err());
    sqlx::query(
        "UPDATE bot_helpers SET bot_close_requested_after_position=NULL WHERE session_id=?",
    )
    .bind(&worker)
    .execute(&pool)
    .await
    .unwrap();
    report_exit(&control, &worker, "client_exit").await;
    assert!(helpers.execute(transfer()).await.is_err());
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM bot_notifications WHERE id GLOB 'transfer:*'"
        )
        .fetch_one(&pool)
        .await
        .unwrap(),
        0
    );
}

#[tokio::test]
async fn reply_during_transfer_reaches_the_recipient_or_is_in_the_handoff() {
    let (_root, pool, client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let (_, source) = bot(&conversation).await;
    let (destination, recipient) = bot(&conversation).await;
    let worker = helper(&helpers, &source).await;
    finish(&control, &source, EventType::TurnCompleted).await;
    finish(&control, &recipient, EventType::TurnCompleted).await;
    let transfer = command(
        &source,
        "transfer",
        json!({"session_id":worker,"bot_id":destination}),
    );
    let reply = command(&worker, "reply", json!({"message":"Concurrent progress"}));
    let (transfer, reply) = tokio::join!(helpers.execute(transfer), helpers.execute(reply));
    transfer.unwrap();
    assert_eq!(reply.unwrap()["delivery"]["status"], "accepted");
    let content: String = sqlx::query_scalar(
        "SELECT content FROM bot_notifications WHERE source_session_id=? AND bot_id=?",
    )
    .bind(&worker)
    .bind(destination)
    .fetch_one(&pool)
    .await
    .unwrap();
    let inputs = client.inputs.lock().unwrap();
    let reports: Vec<_> = inputs
        .iter()
        .filter(|input| input.input.ends_with("Concurrent progress"))
        .collect();
    assert_eq!(reports.len(), 1);
    if reports[0].session_id == source {
        assert!(content.contains("Latest reply: Concurrent progress"));
    } else {
        assert_eq!(reports[0].session_id, recipient);
    }
}

#[tokio::test]
async fn failed_handoff_insert_rolls_back_ownership() {
    let (_root, pool, _, control, conversation) = fixture().await;
    let helpers = HelperService::new(control, conversation.clone());
    let (a, caller) = bot(&conversation).await;
    let (b, _) = bot(&conversation).await;
    let worker = helper(&helpers, &caller).await;
    sqlx::query("CREATE TRIGGER fail_handoff BEFORE INSERT ON bot_notifications BEGIN SELECT RAISE(ABORT,'failed insert'); END")
        .execute(&pool).await.unwrap();
    assert!(
        helpers
            .execute(command(
                &caller,
                "transfer",
                json!({"session_id":worker,"bot_id":b})
            ))
            .await
            .is_err()
    );
    assert_eq!(helpers.list(&a).await.unwrap()[0].session_id, worker);
    assert!(helpers.list(&b).await.unwrap().is_empty());
}

#[tokio::test]
async fn archived_bot_cannot_take_ownership_of_a_helper() {
    let (_root, _pool, _client, control, conversation) = fixture().await;
    let helpers = HelperService::new(control, conversation.clone());
    let (_, caller) = bot(&conversation).await;
    let target = conversation
        .records()
        .create(bot_configuration("Target", MODEL))
        .await
        .unwrap()
        .bot_id;
    conversation.archive(&target).await.unwrap();
    let worker = helper(&helpers, &caller).await;
    assert!(
        helpers
            .execute(command(
                &caller,
                "transfer",
                json!({"session_id":worker,"bot_id":target})
            ))
            .await
            .is_err()
    );
    assert!(helpers.list(&target).await.unwrap().is_empty());
}
