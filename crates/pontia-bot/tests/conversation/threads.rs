use super::*;
use pontia_bot::messages::{MessageKind, MessageService, ThreadAttachment};

#[tokio::test]
async fn attachments_are_atomic_idempotent_and_never_merge_threads() {
    let (_root, pool, _, _, service) = fixture().await;
    let (chat, session) = bot(&service).await;
    let (other, _) = bot(&service).await;
    let messages = MessageService::new(pool.clone());
    let user = |content| messages.append(&chat, MessageKind::UserInput, content);
    let target = messages
        .append(&chat, MessageKind::BotReply, "Original")
        .await
        .unwrap();
    let foreign = messages
        .append(&other, MessageKind::UserInput, "Other")
        .await
        .unwrap();
    let a = user("A").await.unwrap();
    let b = user("B").await.unwrap();
    let c = user("C").await.unwrap();
    let d = user("D").await.unwrap();
    let attach = |thread: &str, ids: &[&str]| ThreadAttachment {
        thread: thread.into(),
        message_ids: ids.iter().map(|id| id.to_string()).collect(),
    };
    let mut updates = service.subscribe(&chat);
    for _ in 0..2 {
        service
            .attach_to_thread(&session, &attach(&target.id, &[&a.id, &b.id]))
            .await
            .unwrap();
        assert!(matches!(
            updates.recv().await.unwrap(),
            ConversationUpdate::Changed
        ));
    }
    assert_eq!(
        messages.context(&chat, &a.id).await.unwrap().messages.len(),
        3
    );
    for invalid in [
        attach(&c.id, &[]),
        attach(&c.id, &[&c.id]),
        attach(&c.id, &[&d.id, &foreign.id]),
        attach(&foreign.id, &[&c.id]),
        attach(&c.id, &[&d.id, &a.id]),
        attach(&c.id, &[&target.id]),
        attach("bthr_invalid", &[&d.id]),
    ] {
        let error = service
            .attach_to_thread(&session, &invalid)
            .await
            .unwrap_err();
        assert!(!error.to_string().contains("bthr_"));
    }
    for id in [&target.id, "bmsg_0193a000-0000-7000-8000-000000000002"] {
        let text = format!(
            "<user_quote message_id=\"{id}\" speaker=\"Bot\">Original</user_quote>\nExplain"
        );
        let quoted = messages
            .append(&chat, MessageKind::UserInput, &text)
            .await
            .unwrap();
        assert!(
            service
                .attach_to_thread(&session, &attach(&target.id, &[&quoted.id]))
                .await
                .is_err()
        );
    }
    let untouched: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM bot_messages WHERE id IN (?,?) AND thread_id IS NULL",
    )
    .bind(&c.id)
    .bind(&d.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(untouched, 2);
}
