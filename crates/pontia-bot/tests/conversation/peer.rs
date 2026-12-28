use super::*;
use pontia_bot::conversation::peer::PeerSend;

fn send(to: Option<&str>, reply: Option<&str>) -> PeerSend {
    PeerSend {
        to_bot_id: to.map(str::to_owned),
        reply_to_id: reply.map(str::to_owned),
        message: "peer content".into(),
    }
}

#[tokio::test]
async fn peer_tools_reject_helpers_and_unowned_sessions() {
    let (_root, _pool, _client, control, service) = fixture().await;
    let (a, session) = bot(&service).await;
    let b = service
        .records()
        .create(bot_configuration("Sleeping", MODEL))
        .await
        .unwrap()
        .bot_id;
    let peers = service.peer_list(&session).await.unwrap();
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].bot_id, b);
    assert_eq!(peers[0].status, WorkStatus::Idle);
    let helper = helper(&HelperService::new(control, service.clone()), &session).await;
    for caller in [&helper, "unowned"] {
        assert!(service.peer_list(caller).await.is_err());
        assert!(
            service
                .peer_send(caller, send(Some(&b), None))
                .await
                .is_err()
        );
    }
    assert!(
        service
            .peer_send(&session, send(Some(&a), None))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn peer_delivery_wakes_the_target_and_replies_share_a_timeline_thread() {
    let (_root, pool, client, control, service) = fixture().await;
    let (a, session) = bot(&service).await;
    let b = service
        .records()
        .create(bot_configuration("Sleeping", MODEL))
        .await
        .unwrap()
        .bot_id;
    let mut updates = service.subscribe(&b);
    let first = service
        .peer_send(&session, send(Some(&b), None))
        .await
        .unwrap();
    assert_eq!(first.from_bot_id, a);
    assert_eq!(first.hop, 1);
    assert!(matches!(
        updates.try_recv(),
        Ok(ConversationUpdate::Changed)
    ));
    assert_eq!(
        delivery_status(&pool, &mut updates, &first.id).await,
        "accepted"
    );
    let second_session = service
        .records()
        .get(&b)
        .await
        .unwrap()
        .current_session_id
        .unwrap();
    assert!(
        client
            .inputs
            .lock()
            .unwrap()
            .iter()
            .any(|i| i.session_id == second_session
                && i.input == format!("<source type=\"bot\" sender_bot_id=\"{a}\" sender_name=\"Bot\" message_id=\"{id}\" thread_id=\"{thread}\" hop=\"1/10\" reply=\"pontia bot peer send --reply-to {id}\" />\n\npeer content", id=first.id, thread=first.thread_id))
    );
    for bot in [&a, &b] {
        let timeline = serde_json::to_value(
            service
                .timeline(bot, None, Some(&first.id), 1)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(timeline["entries"][0]["kind"], "peer_message");
        assert_eq!(timeline["entries"][0]["id"], first.id);
    }
    let (third, third_session) = bot(&service).await;
    assert!(
        service
            .peer_send(&third_session, send(None, Some(&first.id)))
            .await
            .is_err()
    );
    assert!(
        service
            .peer_send(&second_session, send(Some(&third), Some(&first.id)))
            .await
            .is_err()
    );
    let reply = service
        .peer_send(&second_session, send(None, Some(&first.id)))
        .await
        .unwrap();
    assert_eq!(reply.to_bot_id, a);
    assert_eq!(reply.thread_id, first.thread_id);
    assert_eq!(reply.reply_to_id, Some(first.id));
    assert_eq!(reply.hop, 2);
    // The sender's current Turn is busy and supports steering.
    let mut updates = service.subscribe(&a);
    assert_eq!(
        delivery_status(&pool, &mut updates, &reply.id).await,
        "queued"
    );
    assert!(
        control
            .inbox_commands()
            .list_messages(&session)
            .await
            .unwrap()
            .iter()
            .any(|m| m.input.contains(&reply.id))
    );
}

#[tokio::test]
async fn peer_hops_and_pair_reset_at_either_bot() {
    let (_root, _pool, _client, _control, service) = fixture().await;
    let (a, sa) = bot(&service).await;
    let (b, sb) = bot(&service).await;
    let mut message = service.peer_send(&sa, send(Some(&b), None)).await.unwrap();
    for hop in 2..=10 {
        if hop == 7 {
            assert!(service.peer_send(&sa, send(Some(&b), None)).await.is_err());
            service.send(&a, "reset at sender").await.unwrap();
        }
        message = service
            .peer_send(
                if hop % 2 == 0 { &sb } else { &sa },
                send(None, Some(&message.id)),
            )
            .await
            .unwrap();
        assert_eq!(message.hop, hop);
    }
    assert!(matches!(
        service.peer_send(&sa, send(None, Some(&message.id))).await,
        Err(Error::StateConflict(reason)) if reason == "Peer thread reached 10 hops"
    ));
    // Four replies already count toward the six-message pair quota.
    for _ in 0..2 {
        service.peer_send(&sb, send(Some(&a), None)).await.unwrap();
    }
    assert!(service.peer_send(&sa, send(Some(&b), None)).await.is_err());
    service.send(&b, "reset at recipient").await.unwrap();
    service.peer_send(&sa, send(Some(&b), None)).await.unwrap();
}

#[tokio::test]
async fn peer_sender_window_spans_pairs_and_expires() {
    let (_root, pool, _client, _control, service) = fixture().await;
    let (a, session) = bot(&service).await;
    let (b, _) = bot(&service).await;
    let (c, _) = bot(&service).await;
    for _ in 0..5 {
        service
            .peer_send(&session, send(Some(&b), None))
            .await
            .unwrap();
        service
            .peer_send(&session, send(Some(&c), None))
            .await
            .unwrap();
    }
    service.send(&a, "user input").await.unwrap();
    assert!(
        service
            .peer_send(&session, send(Some(&b), None))
            .await
            .is_err()
    );
    sqlx::query("UPDATE bot_peer_messages SET created_at=strftime('%Y-%m-%dT%H:%M:%fZ','now','-5 minutes') WHERE id=(SELECT id FROM bot_peer_messages ORDER BY timeline_ms,id LIMIT 1)").execute(&pool).await.unwrap();
    service
        .peer_send(&session, send(Some(&b), None))
        .await
        .unwrap();
}

async fn delivery_status(
    pool: &sqlx::SqlitePool,
    updates: &mut tokio::sync::broadcast::Receiver<ConversationUpdate>,
    id: &str,
) -> String {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let status: String =
                sqlx::query_scalar("SELECT delivery_status FROM bot_peer_messages WHERE id=?")
                    .bind(id)
                    .fetch_one(pool)
                    .await
                    .unwrap();
            if status != "pending" {
                return status;
            }
            updates.recv().await.unwrap();
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn concurrent_peer_sends_share_the_last_pair_slot() {
    let (_root, _pool, _client, _control, service) = fixture().await;
    let (a, sa) = bot(&service).await;
    let (b, sb) = bot(&service).await;
    for _ in 0..5 {
        service.peer_send(&sa, send(Some(&b), None)).await.unwrap();
    }
    let (outgoing, incoming) = tokio::join!(
        service.peer_send(&sa, send(Some(&b), None)),
        service.peer_send(&sb, send(Some(&a), None))
    );
    assert!(matches!(
        (outgoing, incoming),
        (Ok(_), Err(Error::StateConflict(_))) | (Err(Error::StateConflict(_)), Ok(_))
    ));
}

#[tokio::test]
async fn recovery_marks_only_unconfirmed_peer_deliveries_unknown() {
    let (_root, pool, client, _control, service) = fixture().await;
    let (a, _) = bot(&service).await;
    let (b, _) = bot(&service).await;
    for (id, status) in [("lost", "pending"), ("done", "queued")] {
        sqlx::query("INSERT INTO bot_peer_messages(id,thread_id,from_bot_id,to_bot_id,content,hop,last_user_message_id,delivery_status) VALUES (?, ?, ?, ?, 'hello', 1, '', ?)")
            .bind(id).bind(id).bind(&a).bind(&b).bind(status).execute(&pool).await.unwrap();
    }
    let before = client.inputs.lock().unwrap().len();
    service.recover_peer_deliveries().await.unwrap();
    let statuses: Vec<String> =
        sqlx::query_scalar("SELECT delivery_status FROM bot_peer_messages ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(statuses, ["queued", "unknown"]);
    assert_eq!(client.inputs.lock().unwrap().len(), before);
}

#[tokio::test]
async fn cold_topic_coordination_round_trip_is_visible_and_bound_to_one_spoke() {
    use pontia_bot::{
        conversation::peer::TopicSend,
        messages::{
            MessageKind, MessageService,
            topics::{CreateTopicInput, TopicService, TopicStatus, UpdateTopicInput},
        },
    };
    let (_root, pool, client, _, service) = fixture().await;
    let (bot_id, main) = bot(&service).await;
    let messages = MessageService::new(pool.clone());
    let mut topics = Vec::new();
    for title in ["Design", "Review"] {
        let root = messages
            .append(&bot_id, MessageKind::UserInput, title)
            .await
            .unwrap();
        topics.push(
            TopicService::new(pool.clone())
                .create_topic(
                    &bot_id,
                    CreateTopicInput {
                        root_message_id: Some(root.id),
                        first_message: None,
                        title: title.into(),
                        include_context: false,
                    },
                )
                .await
                .unwrap()
                .topic
                .id,
        );
    }
    let send = |topic: Option<&String>, reply: Option<&String>| TopicSend {
        topic_id: topic.cloned(),
        to_main: topic.is_none(),
        reply_to_id: reply.cloned(),
        message: "internal coordination".into(),
    };
    let mut updates = service.subscribe(&bot_id);
    let first = service
        .topic_send(&main, send(Some(&topics[0]), None))
        .await
        .unwrap();
    assert_eq!(
        delivery_status(&pool, &mut updates, &first.id).await,
        "accepted"
    );
    let topic_session: String = sqlx::query_scalar("SELECT s.session_id FROM sessions s JOIN bot_topics t ON t.session_ref=s.application_ref WHERE t.id=?")
        .bind(&topics[0]).fetch_one(&pool).await.unwrap();
    assert!(
        client
            .inputs
            .lock()
            .unwrap()
            .iter()
            .any(|input| input.session_id == topic_session
                && input.input.contains("topic send --to-main")
                && input.input.contains(&first.id))
    );
    assert!(
        service
            .topic_send(&topic_session, send(Some(&topics[0]), None))
            .await
            .is_err()
    );
    assert!(
        service
            .topic_send(&main, send(Some(&topics[1]), Some(&first.id)))
            .await
            .is_err()
    );
    assert!(
        service
            .peer_send(&main, super::peer::send(None, Some(&first.id)))
            .await
            .is_err()
    );
    let mut previous = first;
    for hop in 2..=10 {
        if hop == 7 {
            messages
                .append(
                    &bot_id,
                    MessageKind::UserInput,
                    "new input resets the pair quota",
                )
                .await
                .unwrap();
        }
        let (caller, target) = if hop % 2 == 0 {
            (&topic_session, None)
        } else {
            (&main, Some(&topics[0]))
        };
        let reply = service
            .topic_send(caller, send(target, Some(&previous.id)))
            .await
            .unwrap();
        assert_eq!(reply.thread_id, previous.thread_id);
        assert_eq!(reply.hop, hop);
        assert!(matches!(
            delivery_status(&pool, &mut updates, &reply.id)
                .await
                .as_str(),
            "accepted" | "queued"
        ));
        let event = serde_json::to_value(
            service
                .timeline(&bot_id, None, Some(&reply.id), 1)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(event["entries"][0]["kind"], "peer_message");
        assert_eq!(
            event["entries"][0]["to_topic_id"],
            serde_json::json!(target)
        );
        previous = reply;
    }
    let feed =
        serde_json::to_value(service.timeline(&bot_id, None, None, 100).await.unwrap()).unwrap();
    let peer_ids: Vec<_> = feed["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["kind"] == "peer_message")
        .map(|entry| entry["id"].clone())
        .collect();
    assert_eq!(peer_ids.len(), 10);
    let latest = service
        .topic_messages_page(&bot_id, &topics[0], None, None, 2)
        .await
        .unwrap();
    let older = service
        .topic_messages_page(&bot_id, &topics[0], latest.next_before.as_deref(), None, 2)
        .await
        .unwrap();
    let older = serde_json::to_value(older).unwrap();
    assert_eq!(older["entries"][0]["id"], peer_ids[6]);
    assert_eq!(older["entries"][0]["to_topic_title"], "Design");
    assert_eq!(older["entries"][1]["from_topic_title"], "Design");
    let anchor = peer_ids[1].as_str();
    let around = service
        .topic_messages_page(&bot_id, &topics[0], None, anchor, 3)
        .await
        .unwrap();
    let around = serde_json::to_value(around).unwrap();
    assert_eq!(around["entries"].as_array().unwrap().len(), 3);
    for (entry, id) in around["entries"].as_array().unwrap().iter().zip(&peer_ids) {
        assert_eq!(entry["id"], *id);
        assert_eq!(entry["kind"], "peer_message");
    }
    assert!(matches!(
        service
            .topic_messages_page(&bot_id, &topics[1], None, anchor, 2)
            .await,
        Err(Error::NotFound(_))
    ));
    let history = service
        .chat_history(
            &main,
            pontia_bot::conversation::chat_history::ChatQuery::Topic {
                bot_id: None,
                topic_id: topics[0].clone(),
                before: None,
                limit: 1,
            },
        )
        .await
        .unwrap();
    let history = serde_json::to_value(history).unwrap();
    assert_eq!(history["entries"][0]["membership"], "root");
    assert!(history["next_before"].is_null());

    // Make both sources share one timestamp and walk across their boundary one row at a time.
    let root = history["root_message"]["id"].as_str().unwrap();
    sqlx::query("UPDATE bot_peer_messages SET created_at=(SELECT created_at FROM bot_messages WHERE id=?) WHERE from_bot_id=?")
        .bind(root).bind(&bot_id).execute(&pool).await.unwrap();
    let mut expected: Vec<_> = peer_ids.iter().map(|id| id.as_str().unwrap()).collect();
    expected.push(root);
    expected.sort_unstable();
    let mut cursor = None;
    for expected_id in expected.into_iter().rev() {
        let page = service
            .topic_messages_page(&bot_id, &topics[0], cursor.as_deref(), None, 1)
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(&page.entries).unwrap()[0]["id"],
            expected_id
        );
        cursor = page.next_before;
    }
    assert!(cursor.is_none());
    assert!(matches!(
        service
            .topic_send(&main, send(Some(&topics[0]), Some(&previous.id)))
            .await,
        Err(Error::StateConflict(reason)) if reason == "Peer thread reached 10 hops"
    ));
    let chat_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM bot_messages WHERE content='internal coordination'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(chat_count, 0);
    service
        .update_topic(
            &bot_id,
            &topics[0],
            UpdateTopicInput {
                status: Some(TopicStatus::Archived),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(
        service
            .topic_send(&main, send(Some(&topics[0]), None))
            .await
            .is_err()
    );
    assert!(
        service
            .topic_send(&topic_session, send(None, None))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn topic_messages_round_trip_with_other_main_sibling_and_foreign_topic() {
    use pontia_bot::{
        conversation::peer::TopicSend,
        messages::topics::{CreateTopicInput, TopicService},
    };
    let (_root, pool, client, _, service) = fixture().await;
    let (a, main_a) = bot(&service).await;
    let b = service
        .records()
        .create(bot_configuration("Other", MODEL))
        .await
        .unwrap()
        .bot_id;
    let mut topics = Vec::new();
    for (owner, title) in [(&a, "Source"), (&a, "Sibling"), (&b, "Foreign")] {
        let created = TopicService::new(pool.clone())
            .create_topic(
                owner,
                CreateTopicInput {
                    title: title.into(),
                    root_message_id: None,
                    first_message: None,
                    include_context: false,
                },
            )
            .await
            .unwrap();
        topics.push(created.topic.id);
    }
    let to_topic = |topic: &str, reply: Option<&str>| TopicSend {
        topic_id: Some(topic.into()),
        to_main: false,
        reply_to_id: reply.map(str::to_owned),
        message: "coordination".into(),
    };
    let session = async |id: &str| -> String {
        sqlx::query_scalar("SELECT s.session_id FROM sessions s JOIN bot_topics t ON t.session_ref=s.application_ref WHERE t.id=?").bind(id).fetch_one(&pool).await.unwrap()
    };
    let mut source_updates = service.subscribe(&a);
    let wake = service
        .topic_send(&main_a, to_topic(&topics[0], None))
        .await
        .unwrap();
    assert_eq!(
        delivery_status(&pool, &mut source_updates, &wake.id).await,
        "accepted"
    );
    let source = session(&topics[0]).await;
    for (owner, target) in [(&b, None), (&a, Some(&topics[1])), (&b, Some(&topics[2]))] {
        let mut updates = service.subscribe(owner);
        let mut sent_updates = service.subscribe(&a);
        let request = match target {
            None => service.peer_send(&source, send(Some(owner), None)).await,
            Some(id) => service.topic_send(&source, to_topic(id, None)).await,
        }
        .unwrap();
        assert!(matches!(
            sent_updates.try_recv(),
            Ok(ConversationUpdate::TopicChanged { topic_id }) if topic_id == topics[0]
        ));
        assert_eq!(request.to_bot_id, *owner);
        assert_eq!(request.to_topic_id.as_ref(), target);
        assert!(matches!(
            delivery_status(&pool, &mut updates, &request.id)
                .await
                .as_str(),
            "accepted" | "queued"
        ));
        let recipient = match target {
            Some(id) => session(id).await,
            None => service
                .records()
                .get(&b)
                .await
                .unwrap()
                .current_session_id
                .unwrap(),
        };
        assert!(
            client
                .inputs
                .lock()
                .unwrap()
                .iter()
                .any(|input| input.session_id == recipient
                    && input.input.contains(&format!(
                        "topic send --topic-id {} --reply-to {}",
                        topics[0], request.id
                    )))
        );
        let reply = service
            .topic_send(&recipient, to_topic(&topics[0], Some(&request.id)))
            .await
            .unwrap();
        assert_eq!(reply.thread_id, request.id);
        assert_eq!(reply.hop, 2);
        assert!(matches!(
            delivery_status(&pool, &mut source_updates, &reply.id)
                .await
                .as_str(),
            "accepted" | "queued"
        ));
        for id in [&request.id, &reply.id] {
            let source_page = service
                .topic_messages_page(&a, &topics[0], None, Some(id), 1)
                .await
                .unwrap();
            assert_eq!(
                serde_json::to_value(source_page.entries).unwrap()[0]["id"],
                *id
            );
            assert!(matches!(
                service.timeline(&a, None, Some(id), 1).await,
                Err(Error::NotFound(_))
            ));
            if let Some(topic) = target {
                let page = service
                    .topic_messages_page(owner, topic, None, Some(id), 1)
                    .await
                    .unwrap();
                assert_eq!(serde_json::to_value(page.entries).unwrap()[0]["id"], *id);
                assert!(matches!(
                    service.timeline(owner, None, Some(id), 1).await,
                    Err(Error::NotFound(_))
                ));
            } else {
                let page = service.timeline(owner, None, Some(id), 1).await.unwrap();
                assert_eq!(serde_json::to_value(page).unwrap()["entries"][0]["id"], *id);
            }
        }
        let feed =
            serde_json::to_value(service.timeline(&a, None, None, 100).await.unwrap()).unwrap();
        let peer_ids: Vec<_> = feed["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["kind"] == "peer_message")
            .map(|entry| entry["id"].as_str().unwrap())
            .collect();
        assert_eq!(peer_ids, [&wake.id]);
        if target.is_none() {
            let answer = service
                .peer_send(&source, send(None, Some(&reply.id)))
                .await
                .unwrap();
            assert_eq!(answer.to_bot_id, b);
            assert_eq!(answer.thread_id, request.id);
        }
    }
}
