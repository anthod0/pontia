use super::*;
use pontia_bot::messages::{
    MessageKind, MessageService, TodoAction,
    topics::{CreateTopicInput, TopicListFilter, TopicMembership},
};

fn create(root: &str, title: &str, include_context: bool) -> CreateTopicInput {
    CreateTopicInput {
        root_message_id: root.into(),
        title: title.into(),
        include_context,
    }
}

#[tokio::test]
async fn concurrent_create_imports_only_ancestors_and_descendants() {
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
            message: "followup".into(),
            todo: false,
            related_to: vec![target.into()],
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
    assert_eq!(created.imported_count, 2);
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
    assert_eq!(page.root_message.id, root.id);
    assert_eq!(page.entries[0].membership, TopicMembership::Root);
    assert_eq!(page.entries[1].message.id, child.id);
    let older = service
        .topic_messages_page(&bot, &topic.id, page.next_before.as_deref(), None, 2)
        .await
        .unwrap();
    assert_eq!(older.entries.len(), 1);
    assert_eq!(older.entries[0].membership, TopicMembership::Context);
    assert_eq!(older.entries[0].message.id, parent.id);
    assert!(older.next_before.is_none());
    assert!(matches!(
        service
            .topic_messages_page(&bot, &topic.id, None, Some(&sibling.id), 2)
            .await,
        Err(Error::NotFound(_))
    ));
    let around = service
        .topic_messages_page(&bot, &topic.id, None, Some(&root.id), 1)
        .await
        .unwrap();
    assert_eq!(around.entries[0].message.id, root.id);
}

#[tokio::test]
async fn topic_delivery_retry_preserves_prompt_and_leaves_dag_independent() {
    let (_root, _, client, control, service) = fixture().await;
    let (bot, session) = bot(&service).await;
    finish(&control, &session, EventType::TurnCompleted).await;
    let root = service.chat(&bot).await.unwrap().messages.remove(0);
    let topic = service
        .create_topic(&bot, create(&root.id, "Review", false))
        .await
        .unwrap()
        .topic;
    *client.reject_tasks.lock().unwrap() = true;
    let failed = service
        .send_in_topic(&bot, "please review", Some(&topic.id))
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
    *client.reject_tasks.lock().unwrap() = false;
    let retry = service.retry(&bot, &failed.id).await.unwrap().message;
    assert_eq!(retry.status, MessageStatus::Normal);
    assert_eq!(retry.topics, failed.topics);
    let prompt = format!(
        "Source: User\nMessage: {}\nTopic: Review ({})\n\nplease review",
        retry.id, topic.id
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
    assert_eq!(timeline["topic_count"], 1);
    let entries = timeline["entries"].as_array().unwrap();
    assert_eq!(
        entries.iter().find(|m| m["id"] == root.id).unwrap()["root_topic"]["reply_count"],
        1
    );
    assert_eq!(
        entries.iter().find(|m| m["id"] == retry.id).unwrap()["topics"][0]["id"],
        topic.id
    );
}

#[tokio::test]
async fn related_and_resolved_messages_share_one_reply_across_distinct_topics() {
    let (_root, _, _, _, service) = fixture().await;
    let (bot, session) = bot(&service).await;
    let root = service.chat(&bot).await.unwrap().messages.remove(0);
    let a = service
        .create_topic(&bot, create(&root.id, "A", false))
        .await
        .unwrap()
        .topic;
    let reply = |related_to, resolve_todos, todo| ReplyRequest {
        session_id: session.clone(),
        input: Reply {
            message: "update".into(),
            related_to,
            resolve_todos,
            todo,
        },
    };
    let single = service
        .send_to_user(reply(vec![root.id.clone()], vec![], false))
        .await
        .unwrap()
        .message;
    assert_eq!(single.topics.len(), 1);
    assert_eq!(single.topics[0].id, a.id);
    let independent = service
        .send_to_user(reply(vec![], vec![], true))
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
    assert_eq!((pending.total_count, pending.todo_topic_count), (2, 1));
    assert_eq!(pending.topics[0].id, b.id);
    assert!(
        service
            .todos_in_topic(&bot, Some(&a.id))
            .await
            .unwrap()
            .open
            .is_empty()
    );
    let shared = service
        .send_to_user(reply(vec![single.id], vec![independent.id], true))
        .await
        .unwrap()
        .message;
    assert_eq!(shared.topics.len(), 2);
    let first = service
        .list_topics(&bot, TopicListFilter::Todo, None, 1)
        .await
        .unwrap();
    assert_eq!((first.total_count, first.todo_topic_count), (2, 2));
    let next = service
        .list_topics(&bot, TopicListFilter::Todo, first.next_before.as_deref(), 1)
        .await
        .unwrap();
    assert!(next.next_before.is_none());
    assert_ne!(first.topics[0].id, next.topics[0].id);
    assert!(
        service
            .list_topics(&bot, TopicListFilter::All, first.next_before.as_deref(), 1)
            .await
            .is_err()
    );
    for id in [&a.id, &b.id] {
        let todos = service.todos_in_topic(&bot, Some(id)).await.unwrap();
        assert_eq!(todos.open, std::slice::from_ref(&shared));
    }
    assert_eq!(service.todos(&bot).await.unwrap().open.len(), 1);
    service
        .change_todo(&bot, &shared.id, TodoAction::Resolve)
        .await
        .unwrap();
    let none = service
        .list_topics(&bot, TopicListFilter::Todo, None, 5)
        .await
        .unwrap();
    assert!(none.topics.is_empty());
    assert_eq!((none.total_count, none.todo_topic_count), (2, 0));
}

#[tokio::test]
async fn sending_to_another_bots_topic_rolls_back_and_deleting_the_owner_cleans_memberships() {
    let (_root, pool, _, _, service) = fixture().await;
    let records = service.records();
    let owner = records
        .create(bot_configuration("Owner", MODEL), Default::default())
        .await
        .unwrap()
        .bot_id;
    let other = records
        .create(bot_configuration("Other", MODEL), Default::default())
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
