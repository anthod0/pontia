use super::*;

const MESSAGE_ID: &str = "bmsg_0193a000-0000-7000-8000-000000000002";

fn quoted(text: &str, excerpt: bool) -> String {
    let flag = if excerpt { " excerpt=\"true\"" } else { "" };
    format!(
        "<user_quote message_id=\"{MESSAGE_ID}\" speaker=\"Bot\"{flag}>{text}</user_quote>\nExplain"
    )
}

fn file_quote(name: &str) -> String {
    format!(
        "<user_quote message_id=\"{MESSAGE_ID}\" speaker=\"Bot\" path=\"/work/{name}\">{name}</user_quote>\nExplain"
    )
}

#[tokio::test]
async fn new_quotes_keep_the_existing_storage_cap() {
    let (_root, _pool, _client, _control, service) = fixture().await;
    let bot = service
        .records()
        .create(bot_configuration("Bot", MODEL))
        .await
        .unwrap();
    let cases = [
        ("a".repeat(2000), "a".repeat(2000), false),
        ("a".repeat(2001), format!("{}…", "a".repeat(2000)), true),
        ("😀".repeat(2000), "😀".repeat(2000), false),
        (
            format!("{}😀x", "中".repeat(1999)),
            format!("{}😀…", "中".repeat(1999)),
            true,
        ),
        ("&amp;".repeat(2000), "&amp;".repeat(2000), false),
        (
            format!("{}&lt;x", "&amp;".repeat(1999)),
            format!("{}&lt;…", "&amp;".repeat(1999)),
            true,
        ),
        (
            format!("{}&#x1F600;x", "a".repeat(1999)),
            format!("{}&#x1F600;…", "a".repeat(1999)),
            true,
        ),
    ];
    for (original, expected, truncated) in cases {
        for already_excerpt in [false, true] {
            let expected = quoted(&expected, truncated || already_excerpt);
            let message = service
                .send(&bot.bot_id, &quoted(&original, already_excerpt))
                .await
                .unwrap()
                .message;
            assert_eq!(message.status, MessageStatus::Normal);
            assert_eq!(message.content, expected);
            assert_eq!(
                service
                    .chat(&bot.bot_id)
                    .await
                    .unwrap()
                    .messages
                    .last()
                    .unwrap()
                    .content,
                expected
            );
        }
    }
    let capped = quoted(&format!("{}…", "😀".repeat(2000)), true);
    assert_eq!(
        service
            .send(&bot.bot_id, &capped)
            .await
            .unwrap()
            .message
            .content,
        capped
    );
}

#[tokio::test]
async fn file_quotes_and_plain_text_are_unchanged() {
    let (_root, _pool, client, _control, service) = fixture().await;
    let bot = service
        .records()
        .create(bot_configuration("Bot", MODEL))
        .await
        .unwrap();
    for content in [
        "x".repeat(2100),
        quoted(&"selected".repeat(200), true),
        file_quote(&format!("{}.png", "a".repeat(2100))),
        file_quote("chart.png").replace("speaker=\"Bot\"", "speaker=\"User\""),
        format!("Example:\n{}", quoted(&"a".repeat(2100), false)),
        quoted(&"a".repeat(2100), false).replace("speaker=\"Bot\"", "speaker=\"Other\""),
    ] {
        let message = service.send(&bot.bot_id, &content).await.unwrap().message;
        assert_eq!(message.content, content);
        assert_eq!(
            client.inputs.lock().unwrap().last().unwrap().input,
            format!(
                "<source type=\"user\" message_id=\"{}\" />\n\n{content}",
                message.id
            )
        );
    }
}

#[tokio::test]
async fn retry_compacts_only_the_delivered_copy_of_a_historical_quote() {
    let (_root, pool, client, _control, service) = fixture().await;
    let bot = service
        .records()
        .create(bot_configuration("Bot", MODEL))
        .await
        .unwrap();
    let content = quoted(&"a".repeat(2100), false);
    sqlx::query("INSERT INTO bot_messages (id, bot_id, kind, content, status) VALUES ('old', ?, 'user_input', ?, 'failed')")
        .bind(&bot.bot_id).bind(&content).execute(&pool).await.unwrap();
    assert_eq!(
        service.chat(&bot.bot_id).await.unwrap().messages[0].content,
        content
    );
    assert_eq!(
        service
            .retry(&bot.bot_id, "old")
            .await
            .unwrap()
            .message
            .content,
        content
    );
    let truncated = quoted(
        &format!("{}\n…\n{}", "a".repeat(300), "a".repeat(150)),
        true,
    )
    .replace("excerpt=\"true\"", "excerpt=\"true\" omitted=\"truncated\"");
    assert_eq!(
        client.inputs.lock().unwrap().last().unwrap().input,
        format!("<source type=\"user\" message_id=\"old\" />\n\n{truncated}")
    );
}

#[tokio::test]
async fn live_quotes_follow_the_target_in_the_resolved_session() {
    let (_root, pool, client, _control, service) = fixture().await;
    let bot = service
        .records()
        .create(bot_configuration("Bot", MODEL))
        .await
        .unwrap()
        .bot_id;

    // A historical target appears in the initial handoff. The oversized one only gets a placeholder.
    let old = MESSAGE_ID;
    let oversized = "bmsg_0193a000-0000-7000-8000-000000000003";
    let text = format!("{}&{}", "界".repeat(299), "😀".repeat(1701));
    for (id, body) in [
        (old, text.clone()),
        (oversized, format!("{text}{}", "s".repeat(30_000))),
    ] {
        sqlx::query("INSERT INTO bot_messages (id, bot_id, kind, content, created_at) VALUES (?, ?, 'bot_reply', ?, '2020-01-01T00:00:00.000Z')")
            .bind(id).bind(&bot).bind(body).execute(&pool).await.unwrap();
    }
    let auto = format!("{}{}{}…", "界".repeat(299), "&amp;", "😀".repeat(1700));
    service.send(&bot, "Start").await.unwrap();
    let current = service.send(&bot, &text).await.unwrap().message;
    for (id, in_context) in [(current.id.as_str(), true), (old, true), (oversized, false)] {
        let content = quoted(&auto, true).replace(MESSAGE_ID, id);
        let sent = service.send(&bot, &content).await.unwrap().message;
        assert_eq!(sent.content, content);
        let (body, omitted) = if in_context {
            (format!("{}…", "界".repeat(120)), "in_context")
        } else {
            (
                format!("{}&amp;\n…\n{}…", "界".repeat(299), "😀".repeat(149)),
                "truncated",
            )
        };
        let expected = quoted(&body, true).replace(MESSAGE_ID, id).replace(
            "excerpt=\"true\"",
            &format!("excerpt=\"true\" omitted=\"{omitted}\""),
        );
        assert_eq!(
            client.inputs.lock().unwrap().last().unwrap().input,
            format!(
                "<source type=\"user\" message_id=\"{}\" />\n\n{expected}",
                sent.id
            )
        );
    }
}

#[tokio::test]
async fn a_compacted_live_session_needs_the_longer_preview() {
    let (_root, _pool, client, control, service) = fixture().await;
    let (bot, session) = bot(&service).await;
    let text = "界".repeat(451);
    let target = service.send(&bot, &text).await.unwrap().message;
    let runtime = control
        .queries()
        .session_snapshot(&session)
        .await
        .unwrap()
        .unwrap()
        .runtimes[0]
        .runtime_id
        .clone();
    control
        .event_ingest_service()
        .report_client_fact(
            &session,
            Some(&runtime),
            EventType::SessionCompactionCompleted,
            json!({"operation_id":"compact","trigger":"threshold"}),
        )
        .await
        .unwrap();
    let content = quoted(&text, false).replace(MESSAGE_ID, &target.id);
    service.send(&bot, &content).await.unwrap();
    let inputs = client.inputs.lock().unwrap();
    let delivered = inputs.last().unwrap();
    assert_eq!(delivered.session_id, session);
    assert!(delivered.input.contains(&format!(
        "excerpt=\"true\" omitted=\"truncated\">{}\n…\n{}</user_quote>",
        "界".repeat(300),
        "界".repeat(150)
    )));
}

#[tokio::test]
async fn saved_user_inputs_link_only_valid_quotes_from_the_same_chat() {
    let (_root, _pool, _client, _control, service) = fixture().await;
    let a = service
        .records()
        .create(bot_configuration("A", MODEL))
        .await
        .unwrap()
        .bot_id;
    let b = service
        .records()
        .create(bot_configuration("B", MODEL))
        .await
        .unwrap()
        .bot_id;
    let target = service.send(&a, "Original").await.unwrap().message;
    let mut expected = vec![target.clone()];
    for content in [
        quoted("Original", false),
        quoted("Original", true),
        file_quote("chart.png"),
    ] {
        let content = content.replace(MESSAGE_ID, &target.id);
        let input = service.send(&a, &content).await.unwrap().message;
        let context = service.message_context(&a, &input.id).await.unwrap();
        expected.push(input);
        assert_eq!(context.messages, expected);
        let foreign = service.send(&b, &content).await.unwrap().message;
        assert_eq!(
            service
                .message_context(&b, &foreign.id)
                .await
                .unwrap()
                .messages,
            [foreign]
        );
    }
    for content in [
        quoted("missing", false),
        format!(
            "Example: {}",
            quoted("Original", false).replace(MESSAGE_ID, &target.id)
        ),
        quoted("<nested/>", false).replace(MESSAGE_ID, &target.id),
        quoted("Original", false)
            .replace(MESSAGE_ID, &target.id)
            .replace("message_id=", "file_id="),
        file_quote("chart.png")
            .replace(MESSAGE_ID, &target.id)
            .replace("speaker=\"Bot\"", "speaker=\"User\""),
    ] {
        let input = service.send(&a, &content).await.unwrap().message;
        assert_eq!(
            service
                .message_context(&a, &input.id)
                .await
                .unwrap()
                .messages,
            [input]
        );
    }
}

#[tokio::test]
async fn bot_replies_and_attachments_are_all_or_nothing() {
    let (_root, _pool, _client, _control, service) = fixture().await;
    let a = service
        .records()
        .create(bot_configuration("A", MODEL))
        .await
        .unwrap()
        .bot_id;
    let b = service
        .records()
        .create(bot_configuration("B", MODEL))
        .await
        .unwrap()
        .bot_id;
    let mut first = service.send(&a, "First").await.unwrap().message;
    let mut second = service.send(&a, "Second").await.unwrap().message;
    let foreign = service.send(&b, "Other chat").await.unwrap().message;
    let session = service
        .records()
        .get(&a)
        .await
        .unwrap()
        .current_session_id
        .unwrap();
    let reply = |targets: Vec<String>| ReplyRequest {
        session_id: session.clone(),
        input: Reply {
            topic_summary: None,
            message: "Response".into(),
            todo: false,
            resolve_todos: vec![],
            thread: ReplyThread::Target(targets[0].clone()),
            attach_user_messages: targets[1..].to_vec(),
        },
    };
    for targets in [
        vec![first.id.clone(), foreign.id],
        vec![first.id.clone(), "missing".into()],
        vec!["bthr_invalid".into()],
    ] {
        assert!(service.send_to_user(reply(targets)).await.is_err());
        assert_eq!(
            service.chat(&a).await.unwrap().messages,
            [first.clone(), second.clone()]
        );
    }
    let response = service
        .send_to_user(reply(vec![
            first.id.clone(),
            second.id.clone(),
            first.id.clone(),
        ]))
        .await
        .unwrap()
        .message;
    first.no_reply = false;
    second.no_reply = false;
    let followup = service
        .send_to_user(reply(vec![response.id.clone()]))
        .await
        .unwrap()
        .message;
    assert_eq!(
        service
            .message_context(&a, &response.id)
            .await
            .unwrap()
            .messages,
        [
            first.clone(),
            second.clone(),
            response.clone(),
            followup.clone()
        ]
    );
    assert_eq!(
        service
            .message_context(&a, &first.id)
            .await
            .unwrap()
            .messages,
        [first, second, response, followup]
    );
}
