use super::*;
use pontia_bot::conversation::peer::{PEER_TOKEN_ENV, PeerSend};

fn send(to: Option<&str>, reply: Option<&str>) -> PeerSend {
    PeerSend {
        to_bot_id: to.map(str::to_owned),
        reply_to_id: reply.map(str::to_owned),
        message: "peer content".into(),
    }
}

#[tokio::test]
async fn peer_tools_require_the_current_main_session() {
    let (_root, _pool, client, control, service) = fixture().await;
    let (a, session) = bot(&service).await;
    let b = service
        .records()
        .create(bot_configuration("Sleeping", MODEL), Default::default())
        .await
        .unwrap()
        .bot_id;
    let peers = service.peer_list(&session).await.unwrap();
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].bot_id, b);
    assert_eq!(peers[0].status, WorkStatus::Idle);
    let helper = helper(&HelperService::new(control, service.clone()), &session).await;
    let token = client.environments.lock().unwrap()[&session][PEER_TOKEN_ENV].clone();
    service
        .authenticate_peer(&session, Some(&token))
        .await
        .unwrap();
    let helper_token = client.environments.lock().unwrap()[&helper][TOOL_TOKEN_ENV].clone();
    assert!(
        service
            .authenticate_peer(&session, Some(&helper_token))
            .await
            .is_err()
    );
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
        .create(bot_configuration("Sleeping", MODEL), Default::default())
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
                && i.input.starts_with("Source: Bot\n")
                && i.input.contains(&first.id)
                && i.input.ends_with("peer content"))
    );
    let checks: i64 = sqlx::query_scalar("SELECT count(*) FROM bot_reply_checks WHERE bot_id=?")
        .bind(&b)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(checks, 0);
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
    for hop in 2..=6 {
        message = service
            .peer_send(
                if hop % 2 == 0 { &sb } else { &sa },
                send(None, Some(&message.id)),
            )
            .await
            .unwrap();
        assert_eq!(message.hop, hop);
    }
    assert!(service.peer_send(&sa, send(Some(&b), None)).await.is_err());
    service.send(&a, "reset at sender").await.unwrap();
    assert!(
        service
            .peer_send(&sa, send(None, Some(&message.id)))
            .await
            .is_err()
    );
    for _ in 0..6 {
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
