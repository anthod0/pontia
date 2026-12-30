use super::*;
use pontia_bot::messages::{
    MessageKind, MessageService, ThreadAttachment, TodoAction, TodoScope,
    topics::{
        CreateTopicInput, TopicEntry, TopicListFilter, TopicMembership, TopicService, TopicStatus,
        UpdateTopicInput,
    },
};

fn create(root: &str, title: &str, include_context: bool) -> CreateTopicInput {
    CreateTopicInput {
        root_message_id: Some(root.into()),
        first_message: None,
        title: title.into(),
        include_context,
    }
}

#[tokio::test]
async fn attach_to_thread_requires_an_active_topic_session_and_membership_on_both_sides() {
    let (_root, pool, client, control, service) = fixture().await;
    let (bot, main) = bot(&service).await;
    let root = service.chat(&bot).await.unwrap().messages.remove(0);
    let topic = service
        .create_topic(&bot, create(&root.id, "Review", false))
        .await
        .unwrap()
        .topic;
    let messages = MessageService::new(pool);
    let outside = messages
        .append(&bot, MessageKind::UserInput, "Main chat only")
        .await
        .unwrap();
    let other = messages
        .append(&bot, MessageKind::UserInput, "Other topic")
        .await
        .unwrap();
    let other_topic = service
        .create_topic(&bot, create(&other.id, "Other", false))
        .await
        .unwrap()
        .topic;
    let other_reply = messages
        .append_in_topic(
            &bot,
            MessageKind::UserInput,
            "In another topic",
            Some(&other_topic.id),
        )
        .await
        .unwrap();
    let input = service
        .send_in_topic(&bot, "Continue", Some(&topic.id))
        .await
        .unwrap()
        .message;
    let session = client
        .inputs
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .session_id
        .clone();
    let peer = messages
        .append_in_topic(&bot, MessageKind::UserInput, "More", Some(&topic.id))
        .await
        .unwrap();
    let attach = |source: &str, target: &str| ThreadAttachment {
        thread: target.into(),
        message_ids: vec![source.into()],
    };
    let valid = attach(&input.id, &peer.id);
    let mut updates = service.subscribe(&bot);
    service.attach_to_thread(&session, &valid).await.unwrap();
    assert!(
        matches!(updates.try_recv(), Ok(ConversationUpdate::TopicChanged { topic_id }) if topic_id == topic.id)
    );
    for id in [&outside.id, &other.id, &root.id, &other_reply.id] {
        for invalid in [attach(id, &input.id), attach(&input.id, id)] {
            assert!(service.attach_to_thread(&session, &invalid).await.is_err());
        }
    }
    let context = service.message_context(&bot, &input.id).await.unwrap();
    assert_eq!(
        context.messages.iter().map(|m| &m.id).collect::<Vec<_>>(),
        [&input.id, &peer.id]
    );

    let helpers = HelperService::new(control, service.clone());
    let helper_session = helper(&helpers, &session).await;
    assert!(matches!(
        service.attach_to_thread(&helper_session, &valid).await,
        Err(Error::Conflict {
            code: "bot_session_required",
            ..
        })
    ));
    service
        .update_topic(
            &bot,
            &topic.id,
            UpdateTopicInput {
                status: Some(TopicStatus::Archived),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(matches!(
        service.attach_to_thread(&session, &valid).await,
        Err(Error::Conflict {
            code: "bot_session_required",
            ..
        })
    ));
    assert!(
        service
            .attach_to_thread(&main, &attach(&input.id, &outside.id))
            .await
            .is_err()
    );
}

async fn start_topic_session(
    service: &ConversationService,
    client: &Client,
    bot: &str,
    topic: &str,
) -> (pontia_bot::messages::BotMessage, String) {
    let input = service
        .send_in_topic(bot, "Continue", Some(topic))
        .await
        .unwrap()
        .message;
    let session = client
        .inputs
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .session_id
        .clone();
    (input, session)
}

#[tokio::test]
async fn topic_cannot_attach_messages_inherited_from_main_chat() {
    let (_root, pool, client, _, service) = fixture().await;
    let (bot, main) = bot(&service).await;
    let first = service.chat(&bot).await.unwrap().messages.remove(0);
    let messages = MessageService::new(pool);
    let attach = |source: &str, target: &str| ThreadAttachment {
        message_ids: vec![source.into()],
        thread: target.into(),
    };
    let mut chain = vec![first.id];
    for text in ["parent", "context", "root"] {
        let next = messages
            .append(&bot, MessageKind::UserInput, text)
            .await
            .unwrap();
        service
            .attach_to_thread(&main, &attach(&next.id, chain.last().unwrap()))
            .await
            .unwrap();
        chain.push(next.id);
    }
    let topic = service
        .create_topic(&bot, create(&chain[3], "Review", true))
        .await
        .unwrap()
        .topic;
    let (input, session) = start_topic_session(&service, &client, &bot, &topic.id).await;
    for source in [&chain[2], &chain[3]] {
        assert!(matches!(
            service
                .attach_to_thread(&session, &attach(source, &chain[0]))
                .await,
            Err(Error::Domain(_))
        ));
    }
    let context = service.message_context(&bot, &chain[3]).await.unwrap();
    assert_eq!(
        context
            .messages
            .into_iter()
            .map(|m| m.id)
            .collect::<Vec<_>>(),
        chain
    );
    assert!(
        service
            .attach_to_thread(&session, &attach(&input.id, &chain[2]))
            .await
            .is_err()
    );
    for id in [&chain[2], &chain[3]] {
        let text = format!(
            r#"<user_quote message_id="{id}" speaker="User">Original</user_quote>
Continue"#
        );
        let quoted = messages
            .append_in_topic(&bot, MessageKind::UserInput, &text, Some(&topic.id))
            .await
            .unwrap();
        assert_eq!(quoted.content, text);
        assert_eq!(
            service
                .message_context(&bot, &quoted.id)
                .await
                .unwrap()
                .messages,
            [quoted]
        );
    }
}

#[tokio::test]
async fn topic_replies_only_target_replies_in_the_current_topic() {
    let (_root, pool, client, _, service) = fixture().await;
    let (bot, _) = bot(&service).await;
    let root = service.chat(&bot).await.unwrap().messages.remove(0);
    let topic = service
        .create_topic(&bot, create(&root.id, "Review", false))
        .await
        .unwrap()
        .topic;
    let messages = MessageService::new(pool);
    let outside = messages
        .append(&bot, MessageKind::UserInput, "Main only")
        .await
        .unwrap();
    let other = messages
        .append(&bot, MessageKind::UserInput, "Other topic")
        .await
        .unwrap();
    service
        .create_topic(&bot, create(&other.id, "Other", false))
        .await
        .unwrap();
    let (input, session) = start_topic_session(&service, &client, &bot, &topic.id).await;
    let reply = |target| ReplyRequest {
        session_id: session.clone(),
        input: Reply {
            topic_summary: None,
            message: "Follow up".into(),
            thread: ReplyThread::Target(target),
            attach_user_messages: vec![],
            resolve_todos: vec![],
            todo: false,
        },
    };
    for invalid in [outside.id, other.id, root.id] {
        assert!(matches!(
            service.send_to_user(reply(invalid)).await,
            Err(Error::Domain(_))
        ));
    }
    let sent = service.send_to_user(reply(input.id.clone())).await.unwrap();
    let context = service
        .message_context(&bot, &sent.message.id)
        .await
        .unwrap();
    assert_eq!(
        context
            .messages
            .into_iter()
            .map(|m| m.id)
            .collect::<Vec<_>>(),
        [input.id.clone(), sent.message.id]
    );
    let derived = service
        .create_topic(&bot, create(&input.id, "Derived", true))
        .await
        .unwrap();
    assert_eq!(derived.imported_count, 0);
}

#[tokio::test]
async fn concurrent_create_imports_siblings_in_the_same_thread() {
    let (_root, pool, _, control, service) = fixture().await;
    let (bot, session) = bot(&service).await;
    let append = MessageService::new(pool);
    let parent = append
        .append(&bot, MessageKind::UserInput, "parent")
        .await
        .unwrap();
    let reply = |target: &str| ReplyRequest {
        session_id: session.clone(),
        input: Reply {
            topic_summary: None,
            message: "followup".into(),
            todo: false,
            thread: ReplyThread::Target(target.into()),
            attach_user_messages: vec![],
            resolve_todos: vec![],
        },
    };
    let root = service
        .send_to_user(reply(&parent.id))
        .await
        .unwrap()
        .message;
    let sibling = service
        .send_to_user(reply(&parent.id))
        .await
        .unwrap()
        .message;
    let child = service.send_to_user(reply(&root.id)).await.unwrap().message;
    let other_service = test_conversation(control).await;
    let first_updates = service.subscribe(&bot);
    let second_updates = other_service.subscribe(&bot);
    let input = || create(&root.id, "  发布  ", true);
    let (first, second) = tokio::join!(
        service.create_topic(&bot, input()),
        other_service.create_topic(&bot, input())
    );
    let (created, err, mut updates) = match (first, second) {
        (Ok(created), Err(error)) => (created, error, first_updates),
        (Err(error), Ok(created)) => (created, error, second_updates),
        _ => panic!("one creation must win"),
    };
    let topic = created.topic;
    assert_eq!(created.imported_count, 3);
    assert_eq!(topic.title, "发布");
    assert!(
        matches!(err,Error::Conflict{code:"topic_already_exists",message} if message==topic.id)
    );
    assert!(
        matches!(updates.try_recv(), Ok(ConversationUpdate::TopicChanged { topic_id }) if topic_id == topic.id)
    );
    let page = service
        .topic_messages_page(&bot, &topic.id, None, None, 2)
        .await
        .unwrap();
    assert_eq!(page.root_message.unwrap().id, root.id);
    assert!(matches!(&page.entries[0], TopicEntry::Message(m) if m.message.id == sibling.id));
    assert!(matches!(&page.entries[1], TopicEntry::Message(m) if m.message.id == child.id));
    let older = service
        .topic_messages_page(&bot, &topic.id, page.next_before.as_deref(), None, 2)
        .await
        .unwrap();
    assert_eq!(older.entries.len(), 2);
    assert!(
        matches!(&older.entries[0], TopicEntry::Message(m) if m.membership == TopicMembership::Context)
    );
    assert!(matches!(&older.entries[0], TopicEntry::Message(m) if m.message.id == parent.id));
    assert!(
        matches!(&older.entries[1], TopicEntry::Message(m) if m.membership == TopicMembership::Root)
    );
    assert!(older.next_before.is_none());
    let around = service
        .topic_messages_page(&bot, &topic.id, None, Some(&root.id), 1)
        .await
        .unwrap();
    assert!(matches!(&around.entries[0], TopicEntry::Message(m) if m.message.id == root.id));
}

#[tokio::test]
async fn notifications_wake_the_topic_and_replace_an_unavailable_session_once() {
    let (_root, pool, client, control, service) = fixture().await;
    let (bot, main) = bot(&service).await;
    sqlx::query("INSERT INTO bot_topics(id,bot_id,title) VALUES ('review',?,'Review')")
        .bind(&bot)
        .execute(&pool)
        .await
        .unwrap();
    service
        .deliver_topic_input(&bot, "review", "first result")
        .await
        .unwrap();
    let old = client
        .inputs
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .session_id
        .clone();
    assert_ne!(old, main);
    finish(&control, &old, EventType::TurnCompleted).await;
    client.unavailable.lock().unwrap().insert(old.clone());
    service
        .deliver_topic_input(&bot, "review", "next result")
        .await
        .unwrap();
    let last = client.inputs.lock().unwrap().last().unwrap().clone();
    assert_ne!(last.session_id, main);
    assert_ne!(last.session_id, old);
    assert_eq!(last.input, "next result");
    finish(&control, &last.session_id, EventType::TurnCompleted).await;
    *client.all_unavailable.lock().unwrap() = true;
    let launches = client.session_modes.lock().unwrap().len();
    assert!(matches!(
        service.deliver_topic_input(&bot, "review", "failed").await,
        Err(Error::Unavailable(_))
    ));
    assert_eq!(client.session_modes.lock().unwrap().len(), launches + 1);
}

#[tokio::test]
async fn topic_delivery_retry_preserves_prompt_and_leaves_threads_independent() {
    let (_root, _, client, control, service) = fixture().await;
    let (bot, session) = bot(&service).await;
    finish(&control, &session, EventType::TurnCompleted).await;
    let root = service.chat(&bot).await.unwrap().messages.remove(0);
    let topic = service
        .create_topic(&bot, create(&root.id, "Review", false))
        .await
        .unwrap()
        .topic;
    let failed = service
        .send_in_topic(&bot, "reject once", Some(&topic.id))
        .await
        .unwrap()
        .message;
    assert_eq!(failed.status, MessageStatus::Failed);
    assert_eq!(failed.topics[0].id, topic.id);
    assert!(matches!(
        service
            .create_topic(&bot, create(&failed.id, "failed", false))
            .await,
        Err(Error::StateConflict(_))
    ));
    let patch = |status| UpdateTopicInput {
        status: Some(status),
        ..Default::default()
    };
    service
        .update_topic(&bot, &topic.id, patch(TopicStatus::Archived))
        .await
        .unwrap();
    assert!(matches!(
        service.retry(&bot, &failed.id).await,
        Err(Error::StateConflict(_))
    ));
    service
        .update_topic(&bot, &topic.id, patch(TopicStatus::Open))
        .await
        .unwrap();
    let retry = service.retry(&bot, &failed.id).await.unwrap().message;
    assert_eq!(retry.status, MessageStatus::Normal);
    assert_eq!(retry.topics, failed.topics);
    let prompt = format!(
        "<source type=\"user\" message_id=\"{}\" />\n\nreject once",
        retry.id
    );
    assert_eq!(client.inputs.lock().unwrap().last().unwrap().input, prompt);
    assert_eq!(
        service
            .message_context(&bot, &retry.id)
            .await
            .unwrap()
            .messages,
        std::slice::from_ref(&retry)
    );
    let timeline = serde_json::to_value(
        service
            .timeline(&bot, None, Some(&root.id), 10)
            .await
            .unwrap(),
    )
    .unwrap();
    let entries = timeline["entries"].as_array().unwrap();
    assert_eq!(
        entries.iter().find(|m| m["id"] == root.id).unwrap()["root_topic"]["reply_count"],
        1
    );
    assert!(entries.iter().all(|m| m["id"] != retry.id));
}

#[tokio::test]
async fn main_replies_keep_threads_and_todos_without_inheriting_topic_membership() {
    let (_root, _, _, _, service) = fixture().await;
    let (bot, session) = bot(&service).await;
    let root = service.chat(&bot).await.unwrap().messages.remove(0);
    let a = service
        .create_topic(&bot, create(&root.id, "A", false))
        .await
        .unwrap()
        .topic;
    let reply = |thread, resolve_todos, todo| ReplyRequest {
        session_id: session.clone(),
        input: Reply {
            topic_summary: None,
            message: "update".into(),
            thread,
            attach_user_messages: vec![],
            resolve_todos,
            todo,
        },
    };
    let single = service
        .send_to_user(reply(ReplyThread::Target(root.id.clone()), vec![], false))
        .await
        .unwrap()
        .message;
    assert!(single.topics.is_empty());
    let independent = service
        .send_to_user(reply(ReplyThread::None, vec![], true))
        .await
        .unwrap()
        .message;
    assert!(independent.topics.is_empty());
    let b = service
        .create_topic(&bot, create(&independent.id, "B", false))
        .await
        .unwrap()
        .topic;
    assert_eq!(b.message_count, 1);
    let pending = service
        .list_topics(&bot, TopicListFilter::Todo, None, 10)
        .await
        .unwrap();
    assert_eq!(pending.topics.len(), 1);
    assert_eq!(pending.topics[0].id, b.id);
    assert!(
        service
            .scoped_todos(&bot, TodoScope::Topic(&a.id))
            .await
            .unwrap()
            .open
            .is_empty()
    );
    let topic = service
        .scoped_todos(&bot, TodoScope::Topic(&b.id))
        .await
        .unwrap();
    assert_eq!(topic.open[0].id, independent.id);
    let shared = service
        .send_to_user(reply(
            ReplyThread::Target(single.id),
            vec![independent.id.clone()],
            true,
        ))
        .await
        .unwrap()
        .message;
    assert!(shared.topics.is_empty());
    for id in [&a.id, &b.id] {
        assert!(
            service
                .scoped_todos(&bot, TodoScope::Topic(id))
                .await
                .unwrap()
                .open
                .is_empty()
        );
    }
    let topic = service
        .scoped_todos(&bot, TodoScope::Topic(&b.id))
        .await
        .unwrap();
    assert_eq!(topic.recently_resolved[0].id, independent.id);
    let main = service.scoped_todos(&bot, TodoScope::Main).await.unwrap();
    assert_eq!(main.open, std::slice::from_ref(&shared));
    assert!(main.recently_resolved.is_empty());
    service
        .change_todo(&bot, &shared.id, TodoAction::Resolve)
        .await
        .unwrap();
    let none = service
        .list_topics(&bot, TopicListFilter::Todo, None, 5)
        .await
        .unwrap();
    assert!(none.topics.is_empty());
}

#[tokio::test]
async fn sending_to_another_bots_topic_rolls_back_and_deleting_the_owner_cleans_memberships() {
    let (_root, pool, client, control, service) = fixture().await;
    let records = service.records();
    let owner = records
        .create(bot_configuration("Owner", MODEL))
        .await
        .unwrap()
        .bot_id;
    let other = records
        .create(bot_configuration("Other", MODEL))
        .await
        .unwrap()
        .bot_id;
    let messages = MessageService::new(pool.clone());
    let previous_messages = messages.list(&other).await.unwrap();
    let root = messages
        .append(&owner, MessageKind::UserInput, "start")
        .await
        .unwrap();
    let topic = service
        .create_topic(&owner, create(&root.id, "topic", false))
        .await
        .unwrap()
        .topic;
    assert!(matches!(
        service
            .send_in_topic(&other, "wrong bot", Some(&topic.id))
            .await,
        Err(Error::NotFound(_))
    ));
    assert_eq!(messages.list(&other).await.unwrap(), previous_messages);
    let session = client
        .inputs
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .session_id
        .clone();
    report_exit(&control, &session, "client_exit").await;
    service.delete(&owner).await.unwrap();
    let remaining: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM bot_topics),(SELECT count(*) FROM bot_topic_messages)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(remaining, (0, 0));
    assert!(records.get(&other).await.is_ok());
}

#[tokio::test]
async fn archived_topic_keeps_its_pin_and_excludes_late_bot_replies() {
    let (_root, pool, _, _, service) = fixture().await;
    let (bot, session) = bot(&service).await;
    let messages = MessageService::new(pool);
    let root = service.chat(&bot).await.unwrap().messages.remove(0);
    let topic = service
        .create_topic(&bot, create(&root.id, "Topic", false))
        .await
        .unwrap()
        .topic;
    let mut updates = service.subscribe(&bot);
    let archived = service
        .update_topic(
            &bot,
            &topic.id,
            UpdateTopicInput {
                title: Some("  新标题 ".into()),
                status: Some(TopicStatus::Archived),
                pinned: Some(true),
            },
        )
        .await
        .unwrap();
    assert!(
        matches!(updates.try_recv(), Ok(ConversationUpdate::TopicChanged {topic_id}) if topic_id==topic.id)
    );
    assert_eq!(archived.title, "新标题");
    assert!(archived.archived_at.is_some() && archived.pinned);
    let before = messages.list(&bot).await.unwrap();
    assert!(
        matches!(service.send_in_topic(&bot,"direct",Some(&topic.id)).await,
        Err(Error::StateConflict(error)) if error.contains("archived"))
    );
    assert_eq!(messages.list(&bot).await.unwrap(), before);

    let reply = service
        .send_to_user(ReplyRequest {
            session_id: session,
            input: Reply {
                topic_summary: None,
                message: "late reply".into(),
                thread: ReplyThread::Target(root.id),
                attach_user_messages: vec![],
                resolve_todos: vec![],
                todo: true,
            },
        })
        .await
        .unwrap()
        .message;
    assert!(reply.topics.is_empty());
    let page = service
        .list_topics(&bot, TopicListFilter::Archived, None, 1)
        .await
        .unwrap();
    assert_eq!(page.topics[0].message_count, archived.message_count);
    assert!(page.topics[0].latest_reply.is_none());
    assert_eq!(page.topics[0].archived_at, archived.archived_at);
    for filter in [TopicListFilter::Open, TopicListFilter::Todo] {
        assert!(
            service
                .list_topics(&bot, filter, None, 1)
                .await
                .unwrap()
                .topics
                .is_empty()
        );
    }
    let reopened = service
        .update_topic(
            &bot,
            &topic.id,
            UpdateTopicInput {
                status: Some(TopicStatus::Open),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(reopened.archived_at, None);
    assert_eq!(reopened.pinned, archived.pinned);
    let todo = service
        .list_topics(&bot, TopicListFilter::Todo, None, 1)
        .await
        .unwrap();
    assert!(todo.topics.is_empty());
    let updated = service
        .update_topic(
            &bot,
            &topic.id,
            UpdateTopicInput {
                pinned: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(!updated.pinned);
}

#[tokio::test]
async fn timeline_pages_keep_shared_roots_and_skip_reply_only_anchors() {
    let (_root, pool, _, _, service) = fixture().await;
    let (bot, _) = bot(&service).await;
    let messages = MessageService::new(pool);
    let root = messages
        .append(&bot, MessageKind::UserInput, "root")
        .await
        .unwrap();
    let topic = service
        .create_topic(&bot, create(&root.id, "first topic", false))
        .await
        .unwrap()
        .topic;
    let shared = messages
        .append_in_topic(&bot, MessageKind::UserInput, "also a root", Some(&topic.id))
        .await
        .unwrap();
    let second = service
        .create_topic(&bot, create(&shared.id, "second topic", false))
        .await
        .unwrap()
        .topic;
    let hidden = messages
        .append_in_topic(&bot, MessageKind::UserInput, "hidden", Some(&second.id))
        .await
        .unwrap();
    let ordinary = messages
        .append(&bot, MessageKind::UserInput, "ordinary")
        .await
        .unwrap();
    let page = serde_json::to_value(service.timeline(&bot, None, None, 2).await.unwrap()).unwrap();
    assert_eq!(page["entries"][0]["id"], shared.id);
    assert_eq!(page["entries"][1]["id"], ordinary.id);
    let before = page["next_before"].as_str().unwrap();
    let older =
        serde_json::to_value(service.timeline(&bot, Some(before), None, 1).await.unwrap()).unwrap();
    assert_eq!(older["entries"][0]["id"], root.id);
    let around = serde_json::to_value(
        service
            .timeline(&bot, None, Some(&shared.id), 3)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        around["entries"],
        serde_json::json!([older["entries"][0], page["entries"][0], page["entries"][1]])
    );
    assert!(matches!(
        service.timeline(&bot, None, Some(&hidden.id), 1).await,
        Err(Error::NotFound(_))
    ));
}

#[tokio::test]
async fn topic_list_cursors_follow_pin_activity_and_archive_order() {
    let (_root, pool, _, _, service) = fixture().await;
    let (bot, _) = bot(&service).await;
    let messages = MessageService::new(pool.clone());
    let mut ids = Vec::new();
    for (title, pinned) in [("A", true), ("B", true), ("C", false)] {
        let root = messages
            .append(&bot, MessageKind::UserInput, title)
            .await
            .unwrap();
        let topic = service
            .create_topic(&bot, create(&root.id, title, false))
            .await
            .unwrap()
            .topic;
        service
            .update_topic(
                &bot,
                &topic.id,
                UpdateTopicInput {
                    pinned: Some(pinned),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        ids.push(topic.id);
    }
    // C was active most recently. A and B tie, so their IDs break the tie.
    sqlx::query("UPDATE bot_topics SET last_activity_at=CASE title WHEN 'C' THEN '2025-03-01' ELSE '2025-01-01' END WHERE bot_id=?")
        .bind(&bot).execute(&pool).await.unwrap();
    for (filter, expected) in [
        (TopicListFilter::Open, [1, 0, 2]),
        (TopicListFilter::Archived, [0, 2, 1]),
    ] {
        if filter == TopicListFilter::Archived {
            sqlx::query("UPDATE bot_topics SET status='archived', archived_at=CASE title
                WHEN 'A' THEN '2025-04-01' WHEN 'C' THEN '2025-02-01' ELSE '2025-01-01' END WHERE bot_id=?")
                .bind(&bot).execute(&pool).await.unwrap();
        }
        let mut cursor = None;
        for index in expected {
            let page = service
                .list_topics(&bot, filter, cursor.as_deref(), 1)
                .await
                .unwrap();
            assert_eq!(page.topics[0].id, ids[index]);
            cursor = page.next_before;
        }
        assert!(cursor.is_none());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_topic_launch_does_not_block_main_or_another_topic() {
    let (_root, pool, client, control, service) = fixture().await;
    let (bot, main) = bot(&service).await;
    finish(&control, &main, EventType::TurnCompleted).await;
    let messages = MessageService::new(pool.clone());
    let mut topics = Vec::new();
    for name in ["First", "Second"] {
        let root = messages
            .append(&bot, MessageKind::UserInput, name)
            .await
            .unwrap();
        topics.push(
            TopicService::new(pool.clone())
                .create_topic(&bot, create(&root.id, name, false))
                .await
                .unwrap()
                .topic,
        );
    }
    let refs = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM bot_topics WHERE session_ref IS NOT NULL",
        )
        .fetch_one(&pool)
    };
    assert_eq!(refs().await.unwrap(), 0);
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, released) = std::sync::mpsc::channel();
    *client.launch_gate.lock().unwrap() = Some((entered, released));
    let first = tokio::spawn({
        let (service, bot, topic) = (service.clone(), bot.clone(), topics[0].id.clone());
        async move {
            service
                .send_in_topic(&bot, "first", Some(&topic))
                .await
                .unwrap()
        }
    });
    waiting.await.unwrap();
    assert!(service.deletion_blockers(&bot).await.unwrap().running);
    assert!(service.delete(&bot).await.is_err());
    let quote = format!(
        "<user_quote message_id=\"{}\" speaker=\"User\">First</user_quote>\ncontinue here",
        topics[0].root_message_id.as_deref().unwrap()
    );
    let concurrent = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        let (main, second) = tokio::join!(
            service.send(&bot, &quote),
            service.send_in_topic(&bot, "second", Some(&topics[1].id))
        );
        (main.unwrap(), second.unwrap())
    })
    .await;
    release.send(()).unwrap();
    assert!(first.await.unwrap().delivery.is_some());
    let (quoted, second) =
        concurrent.expect("other targets must finish while first launch is blocked");
    assert!(
        quoted.delivery.is_some() && quoted.message.topics.is_empty() && second.delivery.is_some()
    );
    let second_session: String = sqlx::query_scalar("SELECT s.session_id FROM sessions s JOIN bot_topics t ON t.session_ref=s.application_ref WHERE t.id=?")
        .bind(&topics[1].id).fetch_one(&pool).await.unwrap();
    assert_ne!(second_session, main);
    assert_eq!(refs().await.unwrap(), 2);
    let reply = ReplyRequest {
        session_id: second_session.clone(),
        input: Reply {
            topic_summary: None,
            message: "done".into(),
            thread: ReplyThread::None,
            attach_user_messages: vec![],
            resolve_todos: vec![],
            todo: false,
        },
    };
    let sent = service.send_to_user(reply).await.unwrap();
    assert_eq!(sent.message.topics[0].id, topics[1].id);
    let pending = |id: String| {
        sqlx::query_scalar::<_, bool>("SELECT no_reply FROM bot_messages WHERE id=?")
            .bind(id)
            .fetch_one(&pool)
    };
    assert!(pending(quoted.message.id.clone()).await.unwrap());
    assert!(!pending(second.message.id.clone()).await.unwrap());
    assert!(!sent.message.no_reply);
    let states: (bool,bool,bool) = sqlx::query_as("SELECT (SELECT awaiting_reply FROM bots WHERE bot_id=?),
        (SELECT awaiting_reply FROM bot_topics WHERE id=?),(SELECT awaiting_reply FROM bot_topics WHERE id=?)")
        .bind(&bot).bind(&topics[0].id).bind(&topics[1].id).fetch_one(&pool).await.unwrap();
    assert_eq!(states, (true, true, false));

    let patch = |status| UpdateTopicInput {
        status: Some(status),
        ..Default::default()
    };
    let invalid_archive = UpdateTopicInput {
        title: Some(" ".into()),
        ..patch(TopicStatus::Archived)
    };
    assert!(
        service
            .update_topic(&bot, &topics[1].id, invalid_archive)
            .await
            .is_err()
    );
    assert!(service.resolve(&second_session).await.is_ok());
    assert!(
        !service
            .chat(&bot)
            .await
            .unwrap()
            .messages
            .iter()
            .any(|m| m.id == sent.message.id)
    );
    let mut updates = service.subscribe(&bot);
    service
        .update_topic(&bot, &topics[1].id, patch(TopicStatus::Archived))
        .await
        .unwrap();
    assert!(service.resolve(&second_session).await.is_err());
    assert_eq!(refs().await.unwrap(), 1);
    service
        .update_topic(&bot, &topics[1].id, patch(TopicStatus::Open))
        .await
        .unwrap();
    assert_eq!(refs().await.unwrap(), 1);
    let reopened = service
        .send_in_topic(&bot, "again", Some(&topics[1].id))
        .await
        .unwrap();
    assert!(reopened.delivery.is_some());
    assert!(
        matches!(updates.try_recv(), Ok(ConversationUpdate::TopicChanged { topic_id }) if topic_id == topics[1].id)
    );
    assert!(
        matches!(updates.try_recv(), Ok(ConversationUpdate::TopicActivity { topic_id, work_status: pontia_bot::messages::topics::TopicWorkStatus::Idle }) if topic_id == topics[1].id)
    );
    assert_ne!(
        client.inputs.lock().unwrap().last().unwrap().session_id,
        second_session
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn self_archive_returns_before_exit_and_reopening_starts_a_separate_session() {
    let (_root, pool, client, control, service) = fixture().await;
    let (bot, _) = bot(&service).await;
    let root = service.chat(&bot).await.unwrap().messages.remove(0);
    let topic = TopicService::new(pool.clone())
        .create_topic(&bot, create(&root.id, "Review", false))
        .await
        .unwrap()
        .topic;
    service
        .send_in_topic(&bot, "first", Some(&topic.id))
        .await
        .unwrap();
    let current = || {
        client
            .inputs
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .session_id
            .clone()
    };
    let old = current();
    assert!(control.queries().active_turn(&old).await.unwrap().is_some());
    let _reporter = report_exits(&control);
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, released) = std::sync::mpsc::channel();
    *client.exit_gate.lock().unwrap() = Some((entered, released));
    let patch = |status| UpdateTopicInput {
        status: Some(status),
        ..Default::default()
    };
    let archived = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        service.update_topic_for_session(&bot, &topic.id, patch(TopicStatus::Archived), Some(&old)),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(archived.status, TopicStatus::Archived);
    assert!(archived.archived_at.is_some());
    assert!(service.resolve(&old).await.is_err());
    tokio::time::timeout(std::time::Duration::from_secs(5), waiting)
        .await
        .unwrap()
        .unwrap();
    service
        .update_topic(&bot, &topic.id, patch(TopicStatus::Open))
        .await
        .unwrap();
    service
        .send_in_topic(&bot, "second", Some(&topic.id))
        .await
        .unwrap();
    let new = current();
    assert_ne!(old, new);
    release.send(()).unwrap();
    wait_for_exit(&control, &old).await;
    assert!(control.queries().active_turn(&old).await.unwrap().is_none());
    assert!(service.resolve(&new).await.is_ok());
    assert!(control.queries().active_turn(&new).await.unwrap().is_some());

    // Drop the request while the archive is still waiting for the SQLite writer.
    let tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    tokio::select! {
        biased;
        _ = service.update_topic_for_session(&bot,&topic.id,patch(TopicStatus::Archived),Some(&new)) => panic!("archive completed while writer locked"),
        _ = tokio::task::yield_now() => {}
    }
    tx.rollback().await.unwrap();
    wait_for_exit(&control, &new).await;
    let detached: bool = sqlx::query_scalar("SELECT status='archived' AND session_ref IS NULL AND archived_at IS NOT NULL FROM bot_topics WHERE id=?").bind(&topic.id).fetch_one(&pool).await.unwrap();
    assert!(detached);
}

#[tokio::test]
async fn session_handoffs_preserve_topic_origins_and_isolate_chat() {
    let (_root, pool, client, control, service) = fixture().await;
    let (bot, main) = bot(&service).await;
    sqlx::query(
        "INSERT INTO bot_memories (id, content, kind, created_by)
         VALUES ('release-memory', 'shared release fact', 'fact', 'bot'),
                ('account', 'My GitHub handle is release-engineer', 'user', 'user')",
    )
    .execute(&pool)
    .await
    .unwrap();
    control
        .agent_profiles()
        .create(profile("release-reviewer", MODEL, None), None)
        .await
        .unwrap();
    let (workspace, _) = pontia_agent_control::workspaces::upsert_canonical_workspace(
        &pool,
        control.pontia_home().to_str().unwrap(),
        Some("Release project"),
    )
    .await
    .unwrap();
    let messages = MessageService::new(pool.clone());
    let context = messages
        .append(&bot, MessageKind::UserInput, "imported parent")
        .await
        .unwrap();
    let root = service
        .send_to_user(ReplyRequest {
            session_id: main.clone(),
            input: Reply {
                topic_summary: None,
                message: "release scope ".repeat(50),
                thread: ReplyThread::Target(context.id),
                attach_user_messages: vec![],
                resolve_todos: vec![],
                todo: true,
            },
        })
        .await
        .unwrap()
        .message;
    let topic = TopicService::new(pool.clone())
        .create_topic(&bot, create(&root.id, "Release", true))
        .await
        .unwrap()
        .topic;
    sqlx::query("INSERT INTO bot_peer_messages(id,thread_id,from_bot_id,to_bot_id,to_topic_id,content,hop,delivery_status,last_user_message_id)
        VALUES ('coordination','private-thread',?,?,?,?,1,'accepted','')")
        .bind(&bot).bind(&bot).bind(&topic.id).bind(format!("check\n{}", "x".repeat(200)))
        .execute(&pool).await.unwrap();
    messages
        .append(&bot, MessageKind::UserInput, "main private history")
        .await
        .unwrap();
    for n in 0..26 {
        messages
            .append_in_topic(
                &bot,
                MessageKind::BotReply,
                &format!("release note {n:02}"),
                Some(&topic.id),
            )
            .await
            .unwrap();
    }
    service
        .send_in_topic(&bot, "current topic input", Some(&topic.id))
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
    let handoff = instructions(&control, &session).await;
    assert_eq!(
        handoff
            .matches(&pontia_agent_control::device_secrets_instruction(
                control.pontia_home()
            ))
            .count(),
        1
    );
    assert!(!handoff.contains("[Related to:"));
    assert!(!handoff.contains("bthr_"));
    for body in [
        "[root]",
        "[Todo: open",
        "Bot (sendToUser)",
        "## Open todos",
        "## Recent Topic Coordination",
        "## Helpers",
        "release scope",
        "imported parent",
        "release note 25",
        "`release-reviewer`",
        "shared release fact",
        "My GitHub handle is release-engineer",
        &workspace.workspace_id,
    ] {
        assert!(handoff.contains(body), "{body}");
    }
    for body in [
        "current topic input",
        "## Recent Helper Replies",
        "main private history",
        "release note 00",
        "## Active Topics",
    ] {
        assert!(!handoff.contains(body), "{body}");
    }

    assert!(handoff.contains(&format!("`{bot}` to `{}` (`coordination`)", topic.id)));
    assert!(handoff.contains(&format!("check {}…", "x".repeat(194))));
    assert!(!handoff.contains("private-thread"));
    let todos = handoff
        .split_once("## Open todos\n")
        .unwrap()
        .1
        .split("\n## ")
        .next()
        .unwrap();
    assert!(todos.contains(&root.id));
    assert!(!todos.contains("release scope"));

    let quote = format!(
        "<user_quote message_id=\"{}\" speaker=\"Bot\">{}</user_quote>\nExplain",
        root.id, root.content
    );
    let latest = service
        .send_in_topic(&bot, &quote, Some(&topic.id))
        .await
        .unwrap();
    assert!(
        client
            .inputs
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .input
            .contains("omitted=\"in_context\"")
    );

    let next = restart_bot(&control, &service, &bot).await;
    let main = instructions(&control, &next).await;
    let topics = main
        .split_once("## Active Topics\n")
        .unwrap()
        .1
        .split("\n## ")
        .next()
        .unwrap();
    for field in [&topic.id, "Release", &latest.message.created_at] {
        assert!(topics.contains(field), "{field}");
    }
    assert!(!topics.contains("summary:") && !topics.contains("release note 25"));
    assert!(main.contains("main private history"));
    assert!(!main.contains("release note 24") && !main.contains("current topic input"));
}

#[tokio::test]
async fn topic_helpers_reply_and_notify_after_the_initiating_session_exits() {
    let (_root, _, client, control, conversation) = fixture().await;
    let (bot, main) = bot(&conversation).await;
    let root = conversation.chat(&bot).await.unwrap().messages.remove(0);
    let topic = conversation
        .create_topic(&bot, create(&root.id, "Review", false))
        .await
        .unwrap()
        .topic;
    conversation
        .send_in_topic(&bot, "Investigate", Some(&topic.id))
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
    let helpers = HelperService::new(control.clone(), conversation.clone());
    let subscription = helpers.register_events().await.unwrap();
    let sources = [
        helper(&helpers, &session).await,
        retrieval::retrieve(&helpers, &session, None).await,
    ];
    let main_helper = helper(&helpers, &main).await;
    let list = helpers
        .execute(HelperRequest {
            session_id: session.clone(),
            command: HelperCommand::List,
        })
        .await
        .unwrap();
    let listed = list["helpers"].as_array().unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|h| h["session_id"] != main_helper));
    report_exit(&control, &session, "client_exit").await;
    let mut successor = None;
    for source in &sources {
        helpers
            .execute(HelperRequest {
                session_id: source.clone(),
                command: HelperCommand::Reply {
                    message: "Findings".into(),
                },
            })
            .await
            .unwrap();
        {
            let inputs = client.inputs.lock().unwrap();
            let reply = inputs.last().unwrap();
            assert_ne!(reply.session_id, session);
            assert_eq!(
                successor.get_or_insert_with(|| reply.session_id.clone()),
                &reply.session_id
            );
            assert!(reply.input.contains("Findings"));
        }
        let target = successor.as_ref().unwrap();
        finish(&control, target, EventType::TurnCompleted).await;
        finish(&control, source, EventType::TurnCompleted).await;
        subscription.catch_up().await.unwrap();
        helpers
            .notification_delivery()
            .deliver_pending()
            .await
            .unwrap();
        {
            let inputs = client.inputs.lock().unwrap();
            let notice = inputs.last().unwrap();
            assert_eq!(&notice.session_id, target);
            assert!(notice.input.contains(source) && notice.input.contains("idle"));
        }
        finish(&control, target, EventType::TurnCompleted).await;
        report_exit(&control, source, "client_exit").await;
        subscription.catch_up().await.unwrap();
        helpers
            .notification_delivery()
            .deliver_pending()
            .await
            .unwrap();
        finish(&control, target, EventType::TurnCompleted).await;
        let inputs = client.inputs.lock().unwrap();
        let notice = inputs.last().unwrap();
        assert_eq!(Some(&notice.session_id), successor.as_ref());
        assert!(notice.input.contains(source) && notice.input.contains("session.exited"));
    }
    let successor = successor.unwrap();
    let handoff = instructions(&control, &successor).await;
    assert!(handoff.contains(&sources[0]));
    assert!(!handoff.contains("Findings"));
    assert!(!handoff.contains(&main_helper));
    report_exit(&control, &successor, "client_exit").await;
    conversation
        .send_in_topic(&bot, "Continue", Some(&topic.id))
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
    let handoff = instructions(&control, &next).await;
    assert!(handoff.contains("## Helpers\n\nNone yet."));
    assert!(sources.iter().all(|source| !handoff.contains(source)));
    assert!(!handoff.contains("Findings"));
}

#[tokio::test]
async fn topic_todos_are_scoped() {
    let (_root, pool, client, _, service) = fixture().await;
    let (bot, _) = bot(&service).await;
    let root = service.chat(&bot).await.unwrap().messages.remove(0);
    let topic = service
        .create_topic(&bot, create(&root.id, "Review", false))
        .await
        .unwrap()
        .topic;
    let outside = MessageService::new(pool.clone())
        .append(&bot, MessageKind::UserInput, "Outside")
        .await
        .unwrap();
    let question = service
        .send_in_topic(&bot, "Investigate", Some(&topic.id))
        .await
        .unwrap()
        .message;
    let session = client
        .inputs
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .session_id
        .clone();
    service
        .session_todo(&session, &root.id, TodoAction::Mark)
        .await
        .unwrap();
    let sent = service
        .send_to_user(ReplyRequest {
            session_id: session.clone(),
            input: Reply {
                message: "Done".into(),
                topic_summary: None,
                todo: false,
                thread: ReplyThread::Target(question.id.clone()),
                attach_user_messages: vec![],
                resolve_todos: vec![root.id.clone()],
            },
        })
        .await
        .unwrap();
    assert_eq!(sent.resolved, std::slice::from_ref(&root.id));
    assert_eq!(
        service
            .message_context(&bot, &root.id)
            .await
            .unwrap()
            .messages
            .len(),
        1
    );
    assert_eq!(
        service
            .message_context(&bot, &question.id)
            .await
            .unwrap()
            .messages
            .len(),
        2
    );
    for action in [TodoAction::Mark, TodoAction::Resolve] {
        assert!(matches!(
            service.session_todo(&session, &outside.id, action).await,
            Err(Error::NotFound(_))
        ));
        assert!(
            service
                .session_todo(&session, &question.id, action)
                .await
                .unwrap()
                .1
        );
    }
}

#[tokio::test]
async fn active_topic_session_can_use_shared_device_tools() {
    use pontia_bot::{
        memory::{MemoryCommands, MemoryService},
        session_messages::{SessionMessages, SessionMessagesRequest},
        workspaces::{DescribeWorkspace, WorkspaceCommand, WorkspaceCommands, WorkspaceRequest},
    };
    let (root, pool, client, control, service) = fixture().await;
    let (bot, _) = bot(&service).await;
    let first = service.chat(&bot).await.unwrap().messages.remove(0);
    let topic = service
        .create_topic(&bot, create(&first.id, "Review", false))
        .await
        .unwrap()
        .topic;
    service
        .send_in_topic(&bot, "Investigate", Some(&topic.id))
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
    let result = service
        .chat_history(
            &session,
            serde_json::from_value(json!({"action":"context","message_id":first.id,"radius":0}))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(result).unwrap()["messages"][0]["id"],
        first.id
    );
    let identity = Arc::new(service);
    let workspace = WorkspaceCommands::new(
        system_notices::workspaces(root.path(), &control),
        identity.clone(),
    );
    let registered = workspace
        .execute(WorkspaceRequest {
            session_id: session.clone(),
            command: WorkspaceCommand::Register(system_notices::register("")),
        })
        .await
        .unwrap();
    let described = workspace
        .execute(WorkspaceRequest {
            session_id: session.clone(),
            command: WorkspaceCommand::Describe(DescribeWorkspace {
                workspace_id: registered.workspace_id,
                description: Some("Review".into()),
            }),
        })
        .await
        .unwrap();
    assert_eq!(described.description.as_deref(), Some("Review"));
    let memories = MemoryCommands::new(MemoryService::new(pool), identity.clone());
    let created = retrieval::memory(
        &memories,
        &session,
        "create",
        json!({"kind":"fact","content":"Use English"}),
    )
    .await;
    assert_eq!(created["memory"]["created_by"], "bot");
    let id = &created["memory"]["id"];
    let chat = retrieval::memory(
        &memories,
        &session,
        "search",
        json!({"query":first.content,"scope":"chat"}),
    )
    .await;
    assert!(
        chat["chat"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["message_id"] == first.id)
    );
    let search = retrieval::memory(&memories, &session, "search", json!({"query":"English"})).await;
    assert_eq!(&search["memory"]["results"][0]["memory"]["id"], id);
    let read = retrieval::memory(&memories, &session, "read", json!({"ids":[id]})).await;
    assert_eq!(&read["memories"][0]["id"], id);
    let neighbors = retrieval::memory(&memories, &session, "neighbors", json!({"id":id})).await;
    assert_eq!(neighbors["memories"], json!([]));
    assert!(read["memories"][0]["last_read_at"].is_string());
    let messages = SessionMessages::new(
        pontia_agent_control::TurnTimelineService::new(control.event_ingest_service()),
        identity,
    );
    let missing = messages
        .execute(SessionMessagesRequest {
            session_id: session,
            input: serde_json::from_value(json!({"session_id":"missing"})).unwrap(),
        })
        .await;
    assert!(matches!(
        missing,
        Err(pontia_bot::session_messages::Error::Timeline(
            pontia_agent_control::TurnTimelineServiceError::SessionNotFound
        ))
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn title_only_topic_returns_during_launch_and_delivers_greeting_before_user_input() {
    use std::time::Duration;
    use tokio::time::timeout;

    let (_root, _, client, _, service) = fixture().await;
    let (bot, main) = bot(&service).await;
    let before = client.inputs.lock().unwrap().len();
    let (entered, waiting) = tokio::sync::oneshot::channel();
    let (release, released) = std::sync::mpsc::channel();
    *client.launch_gate.lock().unwrap() = Some((entered, released));

    let topic = timeout(
        Duration::from_secs(10),
        service.create_topic(
            &bot,
            serde_json::from_value(json!({"title": "Release"})).unwrap(),
        ),
    )
    .await
    .expect("creation should return while launch is blocked")
    .unwrap()
    .topic;
    timeout(Duration::from_secs(10), waiting)
        .await
        .unwrap()
        .unwrap();
    let sending = service.send_in_topic(&bot, "Please review", Some(&topic.id));
    tokio::pin!(sending);
    assert!(
        timeout(Duration::from_millis(50), &mut sending)
            .await
            .is_err()
    );
    let page = service
        .topic_messages_page(&bot, &topic.id, None, None, 10)
        .await
        .unwrap();
    assert!(page.entries.is_empty());
    assert!(page.root_message.is_none());
    assert!(topic.root_summary.is_none());
    assert_eq!(topic.message_count, 0);
    assert_eq!(topic.reply_count, 0);

    release.send(()).unwrap();
    let sent = sending.await.unwrap();
    let inputs = client.inputs.lock().unwrap();
    let [greeting, user] = &inputs[before..] else {
        panic!("expected greeting and user input")
    };
    assert_ne!(greeting.session_id, main);
    assert_eq!(greeting.session_id, user.session_id);
    assert!(
        greeting
            .input
            .starts_with("<source type=\"system_notification\" />")
    );
    assert!(greeting.input.contains(&topic.id));
    assert!(greeting.input.contains("one brief greeting"));
    assert!(greeting.input.contains("send-to-user --no-thread"));
    assert!(greeting.input.contains("pontia bot send-to-user"));
    assert_eq!(
        user.input,
        format!(
            "<source type=\"user\" message_id=\"{}\" />\n\nPlease review",
            sent.message.id
        )
    );
}

#[tokio::test]
async fn direct_topic_with_first_message_returns_after_delivering_it() {
    let (_root, _, client, _, service) = fixture().await;
    let (bot, main) = bot(&service).await;
    let content = "Please review the release";
    let before = client.inputs.lock().unwrap().len();
    let topic = service
        .create_topic(
            &bot,
            CreateTopicInput {
                title: "Release".into(),
                root_message_id: None,
                include_context: false,
                first_message: Some(content.into()),
            },
        )
        .await
        .unwrap()
        .topic;
    let page = service
        .topic_messages_page(&bot, &topic.id, None, None, 10)
        .await
        .unwrap();
    assert!(page.root_message.is_none());
    assert!(topic.root_summary.is_none());
    assert_eq!(topic.reply_count, 1);
    assert_eq!(topic.message_count, topic.reply_count);
    let inputs = client.inputs.lock().unwrap();
    let [delivery] = &inputs[before..] else {
        panic!("expected one Topic Bot input")
    };
    assert_ne!(delivery.session_id, main);
    let modes = client.session_modes.lock().unwrap();
    for session in [&main, &delivery.session_id] {
        assert_eq!(modes[session], pontia_core::SessionMode::Bot);
    }

    let [TopicEntry::Message(first)] = page.entries.as_slice() else {
        panic!("expected one message")
    };
    assert_eq!(first.membership, TopicMembership::Reply);
    assert_eq!(first.message.kind, MessageKind::UserInput);
    assert_eq!(first.message.content, content);
    assert_eq!(
        delivery.input,
        format!(
            "<source type=\"user\" message_id=\"{}\" />\n\n{content}",
            first.message.id
        )
    );
}

#[tokio::test]
async fn topic_summary_reminder_follows_three_topic_replies_and_resets_on_update() {
    let (_root, pool, client, control, service) = fixture().await;
    let (bot, _) = bot(&service).await;
    sqlx::query("INSERT INTO bot_topics(id,bot_id,title) VALUES ('review',?,'Review')")
        .bind(&bot)
        .execute(&pool)
        .await
        .unwrap();
    service
        .deliver_topic_input(&bot, "review", "begin")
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
    for count in 1..=3 {
        service
            .send_to_user(ReplyRequest {
                session_id: session.clone(),
                input: Reply {
                    topic_summary: None,
                    message: format!("Update {count}"),
                    thread: ReplyThread::None,
                    attach_user_messages: vec![],
                    todo: false,
                    resolve_todos: vec![],
                },
            })
            .await
            .unwrap();
        let sent = service
            .send_in_topic(&bot, "Continue", Some("review"))
            .await
            .unwrap();
        let inputs = client.inputs.lock().unwrap();
        let text = &inputs.last().unwrap().input;
        let body = if count == 3 {
            "Reminder: If progress has changed, refresh the topic summary.\n\nContinue"
        } else {
            "Continue"
        };
        assert_eq!(
            text,
            &format!(
                "<source type=\"user\" message_id=\"{}\" />\n\n{body}",
                sent.message.id
            )
        );
    }
    service
        .set_topic_summary(&session, "Review complete")
        .await
        .unwrap();
    finish(&control, &session, EventType::TurnCompleted).await;
    service
        .deliver_topic_input(&bot, "review", "next")
        .await
        .unwrap();
    assert_eq!(client.inputs.lock().unwrap().last().unwrap().input, "next");
}

#[tokio::test]
async fn topic_dispatch_failure_survives_reload_and_only_clears_its_own_inputs() {
    let (_root, pool, _, control, service) = fixture().await;
    let (bot, _) = bot(&service).await;
    let root = service.chat(&bot).await.unwrap().messages.remove(0);
    let topic = service
        .create_topic(&bot, create(&root.id, "Review", false))
        .await
        .unwrap()
        .topic;
    let input = service
        .send_in_topic(&bot, "Review this", Some(&topic.id))
        .await
        .unwrap()
        .message;
    let session:String=sqlx::query_scalar("SELECT session_id FROM sessions s JOIN bot_topics t ON s.application_ref=t.session_ref WHERE t.id=?").bind(&topic.id).fetch_one(&pool).await.unwrap();
    let failure = json!({"category":"quota","summary":"Quota exhausted","code":"rate_limit","retryable":false});
    sqlx::query("INSERT INTO events(event_id,session_id,event_type,source,client_type,payload,occurred_at) VALUES('dispatch',?,'turn.dispatch_failed','agent_adapter','generic',?,strftime('%Y-%m-%dT%H:%M:%fZ','now'))").bind(&session).bind(json!({"failure":failure}).to_string()).execute(&pool).await.unwrap();
    let mut updates = service.subscribe(&bot);
    service
        .register_failures()
        .await
        .unwrap()
        .catch_up()
        .await
        .unwrap();
    assert!(
        matches!(updates.try_recv(),Ok(ConversationUpdate::TopicChanged {topic_id}) if topic_id==topic.id)
    );
    let recovered = test_conversation(control).await;
    let page = serde_json::to_value(
        recovered
            .topic_messages_page(&bot, &topic.id, None, Some("dispatch"), 1)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(page["entries"][0]["failure"], failure);
    assert_eq!(page["entries"][0]["session_id"], session);
    let main = recovered.chat(&bot).await.unwrap();
    assert!(main.notices.is_empty());
    assert!(
        main.messages
            .iter()
            .find(|m| m.id == root.id)
            .unwrap()
            .no_reply
    );
    assert!(
        !sqlx::query_scalar::<_, bool>("SELECT no_reply FROM bot_messages WHERE id=?")
            .bind(input.id)
            .fetch_one(&pool)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn failed_target_invalidation_rolls_back_archive_and_deletion() {
    let (_root, pool, _, _, service) = fixture().await;
    let service = service.with_target_invalidation(|db, bot, topic| {
        Box::pin(async move {
            sqlx::query("UPDATE bots SET name='changed' WHERE bot_id=?")
                .bind(bot)
                .execute(db)
                .await?;
            Err(Error::Domain(topic.unwrap_or("deleted").into()))
        })
    });
    let bot = service
        .records()
        .create(bot_configuration("Owner", MODEL))
        .await
        .unwrap();
    let root = MessageService::new(pool.clone())
        .append(&bot.bot_id, MessageKind::UserInput, "start")
        .await
        .unwrap();
    let topic = TopicService::new(pool.clone())
        .create_topic(&bot.bot_id, create(&root.id, "Topic", false))
        .await
        .unwrap()
        .topic;
    let result = service
        .update_topic(
            &bot.bot_id,
            &topic.id,
            UpdateTopicInput {
                title: None,
                status: Some(TopicStatus::Archived),
                pinned: None,
            },
        )
        .await;
    assert!(matches!(result, Err(Error::Domain(id)) if id == topic.id));
    let status: String = sqlx::query_scalar("SELECT status FROM bot_topics WHERE id=?")
        .bind(&topic.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "open");
    assert_eq!(
        service.records().get(&bot.bot_id).await.unwrap().name,
        bot.name
    );
    let other = service
        .records()
        .create(bot_configuration("Other", MODEL))
        .await
        .unwrap();
    assert!(service.archive(&other.bot_id).await.is_err());
    assert_eq!(service.records().get(&other.bot_id).await.unwrap(), other);
    assert!(
        matches!(service.delete(&other.bot_id).await, Err(Error::Domain(reason)) if reason == "deleted")
    );
    assert_eq!(
        service.records().get(&other.bot_id).await.unwrap().name,
        other.name
    );
}

#[tokio::test]
async fn mcp_connections_wake_only_the_originating_main_chat_or_topic() {
    use pontia_core::delivery::DeliveryTarget;
    let (_root, pool, client, control, service) = fixture().await;
    let (bot, main) = bot(&service).await;
    sqlx::query("INSERT INTO bot_topics(id,bot_id,title) VALUES ('review',?,'Review')")
        .bind(&bot)
        .execute(&pool)
        .await
        .unwrap();
    finish(&control, &main, EventType::TurnCompleted).await;
    client.inputs.lock().unwrap().clear();
    service
        .notify_mcp_connected(DeliveryTarget::bot_topic(&bot, "review"), "mcp:github")
        .await
        .unwrap();
    service
        .notify_mcp_connected(DeliveryTarget::bot(&bot), "mcp-server:mcp_1 (Docs)")
        .await
        .unwrap();
    let inputs = client.inputs.lock().unwrap();
    assert_eq!(inputs.len(), 2);
    assert_ne!(inputs[0].session_id, main);
    assert_eq!(
        inputs[0].input,
        "<source type=\"system_notification\" />\n\nmcp:github connected."
    );
    assert_eq!(inputs[1].session_id, main);
    assert_eq!(
        inputs[1].input,
        "<source type=\"system_notification\" />\n\nmcp-server:mcp_1 (Docs) connected."
    );
}

#[tokio::test]
async fn archiving_ends_both_sessions_and_preserves_topic_and_chat() {
    let (_root, pool, client, control, service) = fixture().await;
    let _exits = report_exits(&control);
    let (id, main) = bot(&service).await;
    let (_, peer) = bot(&service).await;
    let root = service.chat(&id).await.unwrap().messages.remove(0);
    let topic = service
        .create_topic(&id, create(&root.id, "Review", false))
        .await
        .unwrap()
        .topic;
    let (input, session) = start_topic_session(&service, &client, &id, &topic.id).await;
    for s in [&main, &session] {
        finish(&control, s, EventType::TurnCompleted).await;
    }
    let archived = service.archive(&id).await.unwrap();
    assert!(archived.archived_at.is_some());
    assert!(archived.current_session_id.is_none());
    assert_eq!(service.chat(&id).await.unwrap().messages[0].id, root.id);
    for s in [&main, &session] {
        assert_eq!(
            control
                .queries()
                .session_snapshot(s)
                .await
                .unwrap()
                .unwrap()
                .state,
            "exited"
        );
    }
    assert!(service.peer_list(&peer).await.unwrap().is_empty());
    assert!(matches!(
        service
            .peer_send(
                &peer,
                pontia_bot::conversation::peer::PeerSend {
                    to_bot_id: Some(id.clone()),
                    reply_to_id: None,
                    message: "hello".into()
                }
            )
            .await,
        Err(Error::Conflict {
            code: "bot_archived",
            ..
        })
    ));
    assert!(service.reload(&id).await.is_err());
    assert!(service.reload_topic(&id, &topic.id).await.is_err());
    assert!(
        service
            .update_topic(
                &id,
                &topic.id,
                UpdateTopicInput {
                    title: Some("Change".into()),
                    ..Default::default()
                }
            )
            .await
            .is_err()
    );
    assert!(
        service
            .create_topic(&id, create(&input.id, "New", false))
            .await
            .is_err()
    );
    assert!(
        service
            .records()
            .write_instructions(&id, "Change".into())
            .await
            .is_err()
    );
    assert!(
        service
            .records()
            .update(&id, bot_configuration("Change", MODEL))
            .await
            .is_err()
    );
    assert!(service.deliver_input(&id, "new work").await.is_err());
    assert!(
        service
            .deliver_topic_input(&id, &topic.id, "new work")
            .await
            .is_err()
    );
    assert!(
        service
            .unarchive(&id)
            .await
            .unwrap()
            .current_session_id
            .is_none()
    );
    let row: (String, Option<String>) =
        sqlx::query_as("SELECT status,session_ref FROM bot_topics WHERE id=?")
            .bind(&topic.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(row, ("open".into(), None));
    service.send(&id, "back").await.unwrap();
    assert_ne!(
        service
            .records()
            .get(&id)
            .await
            .unwrap()
            .current_session_id
            .unwrap(),
        main
    );
    let (_, next) = start_topic_session(&service, &client, &id, &topic.id).await;
    assert_ne!(next, session);
}

#[tokio::test]
async fn safe_interrupt_keeps_main_and_topic_processing_and_preserves_background_input() {
    const INTERRUPT_CLIENT: pontia_agent_control::client_contract::AgentClientSpec =
        pontia_agent_control::client_contract::AgentClientSpec {
            capabilities: AgentClientCapabilities {
                interrupt: true,
                ..CAPABILITIES
            },
            ..BOT_CLIENT
        };
    let (_root, _, client, control, service) = fixture_with_client(&INTERRUPT_CLIENT).await;
    let (bot, main) = bot(&service).await;
    let topic = service
        .create_topic(
            &bot,
            CreateTopicInput {
                root_message_id: None,
                first_message: Some("start topic".into()),
                title: "Review".into(),
                include_context: false,
            },
        )
        .await
        .unwrap()
        .topic;
    let topic_session = client
        .inputs
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .session_id
        .clone();
    let helpers = HelperService::new(control.clone(), service.clone());
    let inbox = control.inbox_commands();
    for (topic_id, session) in [(None, main), (Some(topic.id.as_str()), topic_session)] {
        let worker = helper(&helpers, &session).await;
        let before = client.inputs.lock().unwrap().len();
        let reply = helpers
            .execute(HelperRequest {
                session_id: worker,
                command: HelperCommand::Reply {
                    message: "background".into(),
                },
            })
            .await
            .unwrap();
        assert_eq!(reply["delivery"]["status"], "queued");
        let target = match topic_id {
            Some(id) => pontia_core::delivery::DeliveryTarget::bot_topic(&bot, id),
            None => pontia_core::delivery::DeliveryTarget::bot(&bot),
        };
        service
            .notify_mcp_connected(target, "calendar")
            .await
            .unwrap();
        assert!(client.interrupts.lock().unwrap().is_empty());
        let sent = service
            .send_in_topic(&bot, "urgent", topic_id)
            .await
            .unwrap();
        assert_eq!(sent.delivery, Some(pontia_bot::BotInputDelivery::Accepted));
        assert_eq!(
            client.interrupts.lock().unwrap().pop(),
            Some(session.clone())
        );
        assert_eq!(client.inputs.lock().unwrap().len(), before);
        let status = async || match topic_id {
            Some(id) => service.topic_work_status(&bot, id).await.unwrap(),
            None => service.chat(&bot).await.unwrap().status,
        };
        assert_eq!(status().await, WorkStatus::Processing);
        finish(&control, &session, EventType::TurnInterrupted).await;
        assert_eq!(status().await, WorkStatus::Processing);
        inbox.drain_inbox(&session).await.unwrap();
        assert_eq!(status().await, WorkStatus::Processing);
        let urgent = client.inputs.lock().unwrap()[before].input.clone();
        assert!(urgent.starts_with("<source type=\"user\""));
        assert!(urgent.ends_with("urgent"));
        finish(&control, &session, EventType::TurnCompleted).await;

        inbox.drain_inbox(&session).await.unwrap();
        assert_eq!(status().await, WorkStatus::Processing);
        let batch = client.inputs.lock().unwrap()[before + 1].input.clone();
        let (helper, notice) = batch.split_once("\n\n---\n\n[Message 2/2]\n\n").unwrap();
        assert!(helper.starts_with("[Message 1/2]\n\n<source "));
        assert!(helper.ends_with("background"));
        assert_eq!(
            notice,
            "<source type=\"system_notification\" />\n\ncalendar connected."
        );
        finish(&control, &session, EventType::TurnCompleted).await;
        assert_eq!(client.inputs.lock().unwrap().len(), before + 2);
        assert!(inbox.list_messages(&session).await.unwrap().is_empty());
    }
}
