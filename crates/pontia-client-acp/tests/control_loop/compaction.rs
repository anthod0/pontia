use super::*;

#[tokio::test]
async fn manual_compaction_survives_reattachment_and_replays_one_checkpoint() {
    let mut h = Harness::new(&[("ACP_COMPACT", "1")]).await;
    let session = h.create("grok").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    let receipt = h
        .app
        .session_commands()
        .compact_session(&session)
        .await
        .unwrap();
    assert!(
        h.app
            .session_commands()
            .compact_session(&session)
            .await
            .is_err()
    );
    h.stop_transport().await;
    h.release("release-compact");
    h.start_transport().await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while h.events(&session, "session.compaction_completed").await == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    h.wait_ready(&session, 2).await;
    let payload: String = sqlx::query_scalar("SELECT payload FROM events WHERE session_id=? AND event_type='session.compaction_completed'")
        .bind(&session).fetch_one(&h.app.db()).await.unwrap();
    let payload: Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(payload["operation_id"], receipt.operation_id);
    assert_eq!(payload["trigger"], "manual");
    assert_eq!(
        (
            payload["tokens_before"].as_u64(),
            payload["tokens_after"].as_u64()
        ),
        (Some(1024), Some(1024))
    );
    for _ in 0..2 {
        let page = h.history(&session).await.unwrap();
        assert_eq!(
            page.items
                .iter()
                .map(|i| i.item.kind.as_str())
                .collect::<Vec<_>>(),
            ["user", "assistant", "context_compaction"]
        );
        assert!(page.items[2].turn_id.is_none());
    }
    assert_eq!(h.events(&session, "session.compaction_completed").await, 1);
    assert_eq!(h.requests("session/prompt"), 1);
    h.release("reject-compact");
    let rejected = h
        .app
        .session_commands()
        .compact_session(&session)
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while h.events(&session, "session.compaction_failed").await == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let operation: String = sqlx::query_scalar("SELECT json_extract(payload,'$.operation_id') FROM events WHERE session_id=? AND event_type='session.compaction_failed'")
        .bind(&session).fetch_one(&h.app.db()).await.unwrap();
    assert_eq!(operation, rejected.operation_id);
    h.release("remove-compact");
    h.history(&session).await.unwrap();
    assert!(
        h.app
            .session_commands()
            .compact_session(&session)
            .await
            .is_err()
    );
    assert_eq!(h.requests("_x.ai/compact_conversation"), 2);
    h.stop().await;
}

#[tokio::test]
async fn standard_compaction_updates_report_one_paired_lifecycle() {
    let h = Harness::new(&[("ACP_COMPACT", "1"), ("ACP_STANDARD_COMPACTION", "1")]).await;
    let session = h.create("grok").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    tokio::time::timeout(Duration::from_secs(5), async {
        while h.events(&session, "session.compaction_completed").await == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    assert_eq!(h.events(&session, "session.compaction_started").await, 1);
    assert_eq!(h.events(&session, "session.compaction_completed").await, 1);
    let payload: String = sqlx::query_scalar(
        "SELECT payload FROM events WHERE session_id=? AND event_type='session.compaction_completed'",
    )
    .bind(&session)
    .fetch_one(&h.app.db())
    .await
    .unwrap();
    let payload: Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(payload["operation_id"], "acp:standard-one");
    assert_eq!(payload["native_compaction_id"], "standard-one");
    assert_eq!(payload["trigger"], "unknown");
    h.stop().await;
}

#[tokio::test]
async fn compacted_turn_reply_survives_invalid_replay_and_reordered_parallel_tools() {
    use pontia_agent_control::{TurnTimelineService, TurnTimelineServiceError};

    let h = Harness::new(&[
        ("ACP_COMPACT", "1"),
        ("ACP_STANDARD_COMPACTION", "1"),
        ("ACP_LIVE_SCRIPT", "1"),
        ("ACP_NO_UPDATES", "1"),
    ])
    .await;
    let session = h.create("grok").await.unwrap();
    let call = |id: &str| json!({"update":{"sessionUpdate":"tool_call","toolCallId":id,"title":"Read","rawInput":{"path":id}}});
    let result = |id: &str| json!({"update":{"sessionUpdate":"tool_call_update","toolCallId":id,"status":"completed","rawOutput":id}});
    let steps = json!([[
        call("a"),
        call("b"),
        result("b"),
        result("a"),
        call("c"),
        result("c"),
        {"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"streamed answer"}}}
    ]]);
    std::fs::write(h.root.path().join("live-script.json"), steps.to_string()).unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    tokio::time::timeout(Duration::from_secs(5), async {
        while h.events(&session, "session.compaction_completed").await == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        h.history(&session).await,
        Err(TurnTimelineServiceError::Pending(_))
    ));
    h.release("live-1-0");
    tokio::time::timeout(Duration::from_secs(5), async {
        while !h
            .wire()
            .iter()
            .any(|frame| frame["id"] == "live-barrier-1-0")
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;

    let path = h.root.path().join("history.jsonl");
    let mut replay: Vec<Value> = std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    // Live calls A,B completed B,A. Replay pairs A with A, then B with B.
    replay[2..5].rotate_right(1);
    replay.push(json!({"sessionUpdate":"compaction_checkpoint","checkpoint_id":"auto","created_at":"2026-11-23T00:00:00Z"}));
    let write = |messages: &[Value]| {
        std::fs::write(
            &path,
            messages
                .iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join("\n")
                + "\n",
        )
        .unwrap()
    };
    let mut changed = replay.clone();
    changed[2]["rawOutput"] = json!("edited");
    let mut failed = replay.clone();
    failed[2]["status"] = json!("failed");
    let mut missing = replay.clone();
    missing.remove(2);
    let mut moved = replay.clone();
    moved.insert(
        3,
        json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"next"}}),
    );
    let mut renamed = replay.clone();
    renamed[1]["toolCallId"] = json!("other");
    renamed[2]["toolCallId"] = json!("other");
    let mut changed_input = replay.clone();
    changed_input[1]["rawInput"]["path"] = json!("edited");
    let mut across_batches = replay.clone();
    across_batches[3..7].rotate_right(2);
    for invalid in [
        changed,
        changed_input,
        failed,
        missing,
        moved,
        renamed,
        across_batches,
    ] {
        write(&invalid);
        assert!(matches!(
            h.history(&session).await,
            Err(TurnTimelineServiceError::Inner(
                pontia_core::Error::Conflict {
                    code: "timeline_history_invalid",
                    ..
                }
            ))
        ));
    }
    let timeline = TurnTimelineService::new(h.app.event_ingest_service());
    assert_eq!(
        timeline
            .final_assistant_reply(&session, &turn.turn_id)
            .await
            .unwrap()
            .as_deref(),
        Some("streamed answer")
    );
    write(&replay);
    let page = h.history(&session).await.unwrap();
    assert_eq!(
        page.items
            .iter()
            .map(|i| i.item.kind.as_str())
            .collect::<Vec<_>>(),
        [
            "user",
            "tool_call",
            "tool_result",
            "tool_call",
            "tool_result",
            "tool_call",
            "tool_result",
            "assistant",
            "context_compaction"
        ]
    );

    // The next load returns the same batch in its original concurrent order.
    replay[2..5].rotate_left(1);
    write(&replay);
    std::fs::write(h.root.path().join("live-script.json"), "[]").unwrap();
    let next = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-2");
    h.release("release-2");
    h.wait_turn(&session, &next.turn_id, "completed").await;
    let page = h.history(&session).await.unwrap();
    assert_eq!(page.items[2].item.kind, "tool_call");
    assert_eq!(page.items[3].item.call_id.as_deref(), Some("b"));
    h.stop().await;
}
