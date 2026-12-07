use super::*;
use crate::CodexService;
use pontia_agent_control::client_contract::native_history::HistorySource;
use pontia_agent_control::{TurnTimelineDirection, TurnTimelineService};

async fn page(
    f: &Fixture,
    source: Option<HistorySource>,
    anchor: Option<String>,
    limit: usize,
) -> pontia_agent_control::TurnTimelinePage {
    TurnTimelineService::new(f.app.event_ingest_service())
        .with_history_source(source)
        .page(
            f.session.clone(),
            TurnTimelineDirection::Backward,
            anchor,
            limit,
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn native_history_preserves_item_times_without_substituting_turn_times() {
    let mut native = turn(json!([
        {"type":"agentMessage","id":"answer","text":"done","startedAtMs":1794614401123_i64,"completedAtMs":1794614402456_i64},
        {"type":"agentMessage","id":"untimed","text":"older message","startedAtMs":null,"completedAtMs":null},
        {"type":"reasoning","id":"thinking","summary":["working"],"startedAtMs":1794614403789_i64}
    ]));
    native["startedAt"] = json!(1794614400);
    native["items"][0]["startedAtMs"] = json!(1794614400123_i64);
    native["items"][0]["completedAtMs"] = Value::Null;
    let f = Fixture::new(native, vec![]).await;

    let result = page(&f, None, None, 20).await;
    assert_eq!(result.history_source, Some(HistorySource::Native));
    assert_eq!(
        result
            .items
            .iter()
            .map(|entry| entry.item.occurred_at.as_deref())
            .collect::<Vec<_>>(),
        [
            Some("2026-11-14T00:00:00.123Z"),
            Some("2026-11-14T00:00:02.456Z"),
            None,
            Some("2026-11-14T00:00:03.789Z"),
        ]
    );
    f.shutdown().await;
}

#[tokio::test]
async fn native_history_fills_missing_message_times_from_matching_rollout_messages() {
    let f = Fixture::new(
        turn(json!([
            {"type":"agentMessage","id":"first","text":"same reply","completedAtMs":1794614402999_i64},
            {"type":"agentMessage","id":"second","text":"same reply"},
            {"type":"agentMessage","id":"native-only","text":"not yet in rollout"}
        ])),
        vec![],
    ).await;
    let path = f.root.path().join("rollout.jsonl");
    let records = [
        json!({"type":"session_meta","payload":{"id":"thread"}}),
        json!({"type":"turn_context","payload":{"turn_id":"another-turn"}}),
        json!({"timestamp":"2026-11-13T00:00:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"hello"}]}}),
        json!({"type":"turn_context","payload":{"turn_id":"native-turn"}}),
        json!({"timestamp":"2026-11-14T00:00:00.123Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"hello"}]}}),
        json!({"timestamp":"2026-11-14T00:00:01.111Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"file-only reply"}]}}),
        json!({"timestamp":"2026-11-14T00:00:02.222Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"same reply"}]}}),
        json!({"timestamp":"2026-11-14T00:00:03.333Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"same reply"}]}}),
    ];
    std::fs::write(
        &path,
        records
            .iter()
            .map(|record| format!("{record}\n"))
            .collect::<String>(),
    )
    .unwrap();
    sqlx::query("UPDATE agent_bindings SET client_session_file=? WHERE session_id=?")
        .bind(path.to_str().unwrap())
        .bind(&f.session)
        .execute(&f.app.db())
        .await
        .unwrap();

    let result = page(&f, None, None, 20).await;
    assert_eq!(result.history_source, Some(HistorySource::Native));
    assert_eq!(
        result
            .items
            .iter()
            .map(|entry| (
                entry.item.content_preview.as_str(),
                entry.item.occurred_at.as_deref()
            ))
            .collect::<Vec<_>>(),
        [
            ("hello", Some("2026-11-14T00:00:00.123Z")),
            ("same reply", Some("2026-11-14T00:00:02.999Z")),
            ("same reply", Some("2026-11-14T00:00:03.333Z")),
            ("not yet in rollout", None),
        ]
    );

    std::fs::remove_file(&path).unwrap();
    let unavailable = page(&f, None, None, 20).await;
    assert_eq!(unavailable.history_source, Some(HistorySource::Native));
    assert_eq!(unavailable.items.len(), 4);
    assert!(unavailable.items[0].item.occurred_at.is_none());
    assert_eq!(
        unavailable.items[1].item.occurred_at.as_deref(),
        Some("2026-11-14T00:00:02.999Z")
    );
    f.shutdown().await;
}

#[tokio::test]
async fn native_pages_restore_missing_custom_tool_events_in_turn_order() {
    let mut first = turn(json!([
        {"type":"commandExecution","id":"shared","command":"pwd","aggregatedOutput":"native output"},
        {"type":"dynamicToolCall","id":"combined","tool":"lookup","success":true,"contentItems":[{"text":"ok"}]},
        {"type":"commandExecution","id":"partial","command":"ls"},
        {"type":"agentMessage","id":"done","text":"done","completedAtMs":1794614405000_i64}
    ]));
    first["items"][0]["startedAtMs"] = json!(1794614400000_i64);
    let f = Fixture::new(first.clone(), vec![]).await;
    first["status"] = json!("completed");
    let mut second = turn(json!([
        {"type":"agentMessage","id":"reply","text":"finished","completedAtMs":1794614402000_i64}
    ]));
    second["id"] = json!("second");
    second["items"][0]["startedAtMs"] = json!(1794614400000_i64);
    let turns = vec![first, second];
    let runtime = CodexRuntime::existing(f.root.path()).await.unwrap();
    CodexService::new(f.app.event_ingest_service())
        .reconcile_turns(&f.session, &runtime, &turns)
        .await
        .unwrap();
    *f.server_state.turns.lock().await = turns;

    let call =
        |id: &str| json!({"type":"custom_tool_call","name":"exec","call_id":id,"input":"pwd"});
    let result =
        |id: &str| json!({"type":"custom_tool_call_output","call_id":id,"output":"file output"});
    let mut records = vec![json!({"type":"session_meta","payload":{"id":"thread"}})];
    for (turn, events) in [
        (
            "second",
            vec![
                call("shared"),
                json!({"type":"message","role":"assistant","content":[{"text":"finished"}]}),
                result("shared"),
            ],
        ),
        (
            "native-turn",
            vec![
                call("shared"),
                result("shared"),
                call("combined"),
                result("combined"),
                call("partial"),
                result("partial"),
                call("missing"),
                call("missing"),
                result("missing"),
                result("missing"),
            ],
        ),
    ] {
        records.push(json!({"type":"turn_context","payload":{"turn_id":turn}}));
        for payload in events {
            records.push(json!({"timestamp":"2026-11-14T00:00:02Z","type":"response_item","payload":payload}));
        }
    }
    let path = f.root.path().join("rollout.jsonl");
    std::fs::write(
        &path,
        records
            .iter()
            .map(|row| format!("{row}\n"))
            .collect::<String>(),
    )
    .unwrap();
    sqlx::query("UPDATE agent_bindings SET client_session_file=? WHERE session_id=?")
        .bind(path.to_str().unwrap())
        .bind(&f.session)
        .execute(&f.app.db())
        .await
        .unwrap();

    let all = page(&f, None, None, 20).await;
    assert_eq!(all.history_source, Some(HistorySource::Native));
    assert_eq!(
        all.items
            .iter()
            .map(|entry| (
                entry.item.raw_kind.as_deref().unwrap(),
                entry.item.call_id.as_deref()
            ))
            .collect::<Vec<_>>(),
        [
            ("userMessage", None),
            ("commandExecution", Some("shared")),
            ("commandExecution", Some("shared")),
            ("dynamicToolCall", Some("combined")),
            ("commandExecution", Some("partial")),
            ("custom_tool_call_output", Some("partial")),
            ("custom_tool_call", Some("missing")),
            ("custom_tool_call_output", Some("missing")),
            ("agentMessage", None),
            ("userMessage", None),
            ("custom_tool_call", Some("shared")),
            ("agentMessage", None),
            ("custom_tool_call_output", Some("shared")),
        ]
    );
    assert_eq!(all.items[2].item.content_preview, "native output");
    assert_eq!(all.items[5].item.content_preview, "file output");
    assert_eq!(
        all.items[6].item.occurred_at.as_deref(),
        Some("2026-11-14T00:00:02Z")
    );
    let latest = page(&f, None, None, 1).await;
    assert_eq!(latest.items, all.items[9..]);
    let older = page(&f, latest.history_source, latest.next_turn_id, 1).await;
    assert_eq!(older.items, all.items[..9]);
    f.shutdown().await;
}

#[tokio::test]
async fn native_history_pages_exclude_reverted_execution_records_and_keep_the_session() {
    let f = Fixture::new(
        turn(json!([{"type":"agentMessage","id":"answer","text":"first"}])),
        vec![],
    )
    .await;
    let runtime = CodexRuntime::existing(f.root.path()).await.unwrap();
    let service = CodexService::new(f.app.event_ingest_service());
    let mut turns = f.server_state.turns.lock().await.clone();
    turns[0]["status"] = json!("completed");
    for (id, text) in [
        ("b:with:colon", "second"),
        ("c", "removed"),
        ("d", "also removed"),
    ] {
        turns.push(json!({"id":id,"status":"completed","items":[{"id":format!("u-{id}"),"type":"userMessage","content":[{"type":"text","text":text}]}]}));
    }
    service
        .reconcile_turns(&f.session, &runtime, &turns)
        .await
        .unwrap();
    let old_turns: Vec<(String, String)> =
        sqlx::query_as("SELECT turn_id,state FROM turns WHERE session_id=? ORDER BY turn_id")
            .bind(&f.session)
            .fetch_all(&f.app.db())
            .await
            .unwrap();
    sqlx::query("UPDATE turns SET head_cursor=NULL,tail_cursor=NULL WHERE turn_id=?")
        .bind(&old_turns[1].0)
        .execute(&f.app.db())
        .await
        .unwrap();
    *f.server_state.turns.lock().await = turns[..2].to_vec();
    f.server_state
        .history_page_size
        .store(1, std::sync::atomic::Ordering::SeqCst);
    f.server_state.history_requests.lock().await.clear();
    f.notify(json!({"method":"thread/status/changed","params":{"threadId":"thread","status":{"type":"notLoaded"}}})).await;
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let suspended: bool = sqlx::query_scalar("SELECT COALESCE(json_extract(metadata,'$.codex_observation_unloaded'),false) FROM sessions WHERE session_id=?").bind(&f.session).fetch_one(&f.app.db()).await.unwrap();
            if suspended { break; }
            tokio::task::yield_now().await;
        }
    }).await.unwrap();
    f.notify(json!({"method":"thread/status/changed","params":{"threadId":"thread","status":{"type":"idle"}}})).await;
    let mut changes = f.app.agent_events().subscribe_history();
    f.notify(json!({"method":"thread/reverted","params":{"threadId":"thread"}}))
        .await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(3), changes.recv())
            .await
            .unwrap()
            .unwrap(),
        f.session
    );
    assert!(
        f.app
            .live_output()
            .subscribe_session(&f.session)
            .initial_snapshot
            .is_none()
    );
    tokio::time::timeout(Duration::from_secs(3), async {
        while runtime.subscription(&f.session).await
            != Some(crate::runtime::SubscriptionState::Available)
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let suspended: bool = sqlx::query_scalar("SELECT COALESCE(json_extract(metadata,'$.codex_observation_unloaded'),false) FROM sessions WHERE session_id=?").bind(&f.session).fetch_one(&f.app.db()).await.unwrap();
    assert!(!suspended);
    f.server_state.history_requests.lock().await.clear();
    let first = page(&f, None, None, 1).await;
    assert_eq!(first.history_source, Some(HistorySource::Native));
    let requests = f.server_state.history_requests.lock().await.clone();
    assert!(!requests[0].as_object().unwrap().contains_key("cursor"));
    assert_eq!(requests[1]["cursor"], "opaque/page/1");
    assert_eq!(first.items.len(), 1);
    assert_eq!(first.items[0].item.content_preview, "second");
    let second = page(&f, first.history_source, first.next_turn_id, 1).await;
    assert!(second.next_turn_id.is_none());
    assert_eq!(second.items[1].item.content_preview, "first");
    let actual: Vec<(String, String)> =
        sqlx::query_as("SELECT turn_id,state FROM turns WHERE session_id=? ORDER BY turn_id")
            .bind(&f.session)
            .fetch_all(&f.app.db())
            .await
            .unwrap();
    assert_eq!(actual, old_turns);
    // Old v1 offsets are irrelevant to current native history, even beyond EOF.
    let binding = AgentBindingService::new(f.app.db())
        .binding_for_session(&f.session)
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE turns SET head_cursor=?,tail_cursor=? WHERE turn_id=?")
        .bind(json!({"version":1,"binding":binding.id,"thread":"thread","native_turn":"native-turn","offset":999999}).to_string())
        .bind(json!({"version":1,"binding":binding.id,"native_turn":"native-turn","offset":9999999}).to_string())
        .bind(&old_turns[0].0).execute(&f.app.db()).await.unwrap();
    assert_eq!(page(&f, None, None, 10).await.items.len(), 3);
    *f.server_state.turns.lock().await = vec![];
    let empty = page(&f, None, None, 1).await;
    assert!(empty.items.is_empty());
    assert!(empty.next_turn_id.is_none());
    f.shutdown().await;
}

#[tokio::test]
async fn history_query_errors_propagate_and_unloaded_threads_are_not_resumed() {
    let f = Fixture::new(
        turn(json!([{"type":"agentMessage","id":"answer","text":"native only"}])),
        vec![],
    )
    .await;
    let path = f.root.path().join("preview.jsonl");
    let records = [
        json!({"type":"session_meta","payload":{"id":"thread"}}),
        json!({"type":"turn_context","payload":{"turn_id":"native-turn"}}),
        json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":"file-only untruncated output"}]}}),
    ];
    std::fs::write(
        &path,
        records
            .iter()
            .map(|record| format!("{record}\n"))
            .collect::<String>(),
    )
    .unwrap();
    sqlx::query("UPDATE agent_bindings SET client_session_file=? WHERE session_id=?")
        .bind(path.to_str().unwrap())
        .bind(&f.session)
        .execute(&f.app.db())
        .await
        .unwrap();
    f.server_state
        .unloaded
        .store(true, std::sync::atomic::Ordering::SeqCst);
    f.server_state.methods.lock().await.clear();
    let current = page(&f, None, None, 20).await;
    assert_eq!(current.history_source, Some(HistorySource::Native));
    assert_eq!(current.items[1].item.content_preview, "native only");
    assert!(
        !f.server_state
            .methods
            .lock()
            .await
            .iter()
            .any(|method| method == "thread/resume")
    );
    f.server_state.rpc_errors.lock().await.insert(
        "thread/turns/list".into(),
        json!({"code":-32601,"message":"unsupported history query"}),
    );
    let result = TurnTimelineService::new(f.app.event_ingest_service())
        .page(f.session.clone(), TurnTimelineDirection::Backward, None, 20)
        .await;
    assert!(result.is_err());
    let preview = page(&f, Some(HistorySource::File), None, 20).await;
    assert_eq!(
        preview.items[0].item.content_preview,
        "file-only untruncated output"
    );
    f.server_state.rpc_errors.lock().await.clear();
    assert_eq!(
        page(&f, preview.history_source, None, 20).await.items[0]
            .item
            .content_preview,
        "file-only untruncated output"
    );
    assert_eq!(
        page(&f, None, None, 20).await.items[1].item.content_preview,
        "native only"
    );

    assert!(
        !f.server_state
            .methods
            .lock()
            .await
            .iter()
            .any(|method| method == "thread/resume")
    );
    f.shutdown().await;
}

#[tokio::test]
async fn a_later_unload_is_not_cleared_by_a_delayed_revert_notification() {
    let f = Fixture::new(turn(json!([])), vec![]).await;
    let runtime = CodexRuntime::existing(f.root.path()).await.unwrap();
    let connection = runtime.connection().await.unwrap();
    let operation = runtime.lock_session(&f.session).await;
    let mut changes = f.app.agent_events().subscribe_history();
    f.notify(json!({"method":"thread/reverted","params":{"threadId":"thread"}}))
        .await;
    f.notify(json!({"method":"thread/status/changed","params":{"threadId":"thread","status":{"type":"notLoaded"}}})).await;
    tokio::time::timeout(Duration::from_secs(3), async {
        while !connection
            .unloaded_threads
            .lock()
            .await
            .contains_key("thread")
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    drop(operation);
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(3), changes.recv())
            .await
            .unwrap()
            .unwrap(),
        f.session
    );
    tokio::time::timeout(Duration::from_secs(3), async {
        while runtime.subscription(&f.session).await.is_some() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(
        connection
            .unloaded_threads
            .lock()
            .await
            .contains_key("thread")
    );
    f.shutdown().await;
}

#[tokio::test]
async fn native_history_keeps_commands_and_multi_file_changes_with_their_results() {
    let f = Fixture::new(turn(json!([
        {"type":"commandExecution","id":"command","command":"printf hello","status":"completed","exitCode":1,"aggregatedOutput":"command failed"},
        {"type":"fileChange","id":"files","status":"completed","changes":[
            {"path":"a.txt","kind":{"type":"add"},"diff":"hello"},
            {"path":"b.txt","kind":{"type":"delete"},"diff":"old"}
        ]},
        {"type":"dynamicToolCall","id":"dynamic","tool":"shell","arguments":{"command":["sh","-c","pwd"]},"success":true,"contentItems":[{"text":"/workspace"}]},
        {"type":"mcpToolCall","id":"custom","server":"custom","tool":"unknown","arguments":{"key":1},"result":{"value":2}}
    ])), vec![]).await;
    let result = page(&f, None, None, 20).await;
    let items: Vec<_> = result.items.iter().map(|entry| &entry.item).collect();
    let command = items
        .iter()
        .find(|item| item.call_id.as_deref() == Some("command") && item.kind == "tool_call")
        .unwrap();
    assert_eq!(
        serde_json::to_value(&command.managed_tool_use).unwrap(),
        json!({"tool_name":"commandExecution","input":{"type":"bash","command":"printf hello"}})
    );
    let output = items
        .iter()
        .find(|item| item.call_id == command.call_id && item.kind == "tool_result")
        .unwrap();
    assert_eq!(output.content_preview, "command failed");
    assert_eq!(output.status.as_deref(), Some("error"));
    assert_ne!(output.item_id, command.item_id);
    let dynamic: Vec<_> = items
        .iter()
        .filter(|item| item.call_id.as_deref() == Some("dynamic"))
        .collect();
    assert_eq!(
        serde_json::to_value(&dynamic[0].managed_tool_use).unwrap(),
        json!({"tool_name":"shell","input":{"type":"bash","command":"pwd"}})
    );
    assert_eq!(dynamic[1].content_preview, "/workspace");
    let files = items
        .iter()
        .find(|item| item.call_id.as_deref() == Some("files"))
        .unwrap();
    assert_eq!(files.kind, "tool_call");
    assert_eq!(
        serde_json::to_value(&files.managed_tool_use).unwrap(),
        json!({"tool_name":"fileChange","input":{"type":"file_changes","changes":[
            {"path":"a.txt","operation":"add","diff":"hello"},
            {"path":"b.txt","operation":"delete","diff":"old"}
        ]}})
    );
    let custom: Vec<_> = items
        .into_iter()
        .filter(|item| item.call_id.as_deref() == Some("custom"))
        .collect();
    let [call, result] = custom.as_slice() else {
        panic!("expected MCP call and result")
    };
    assert_eq!(call.kind, "tool_call");
    assert!(call.managed_tool_use.is_none());
    assert_eq!(call.title.as_deref(), Some("custom/unknown"));
    assert_eq!(
        serde_json::from_str::<Value>(&call.content_preview).unwrap(),
        json!({"key":1})
    );
    assert_eq!(result.kind, "tool_result");
    assert_eq!(
        serde_json::from_str::<Value>(&result.content_preview).unwrap(),
        json!({"value":2})
    );
    f.shutdown().await;
}

#[tokio::test]
async fn cached_file_page_tracks_the_current_rollout_and_its_compressed_prefix() {
    let f = Fixture::new(turn(json!([])), vec![]).await;
    let mut completed = f.server_state.turns.lock().await.clone();
    completed[0]["status"] = json!("completed");
    let runtime = CodexRuntime::existing(f.root.path()).await.unwrap();
    CodexService::new(f.app.event_ingest_service())
        .reconcile_turns(&f.session, &runtime, &completed)
        .await
        .unwrap();

    let sessions = f.root.path().join("sessions");
    std::fs::create_dir(&sessions).unwrap();
    let prefix = sessions.join("rollout-base.jsonl.zst");
    let rollout = sessions.join("rollout-thread.jsonl");
    let write_prefix = |message: &str| {
        let text = [
            json!({"type":"session_meta","payload":{"id":"base"}}),
            json!({"type":"turn_context","payload":{"turn_id":"native-turn"}}),
            json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"text":message}]}}),
        ].iter().map(|record| format!("{record}\n")).collect::<String>();
        std::fs::write(
            &prefix,
            zstd::stream::encode_all(text.as_bytes(), 1).unwrap(),
        )
        .unwrap();
        text.len()
    };
    let cutoff = write_prefix("first");
    let header = json!({"type":"session_meta","payload":{"id":"thread","history_base":{
        "thread_id":"base","end_ordinal_exclusive":3,"end_byte_offset":cutoff
    }}});
    std::fs::write(&rollout, format!("{header}\n")).unwrap();
    let index = sqlx::SqlitePool::connect_with(
        sqlx::sqlite::SqliteConnectOptions::new()
            .filename(f.root.path().join("state_5.sqlite"))
            .create_if_missing(true),
    )
    .await
    .unwrap();
    sqlx::query("CREATE TABLE threads(id TEXT, rollout_path TEXT)")
        .execute(&index)
        .await
        .unwrap();
    sqlx::query("INSERT INTO threads VALUES ('thread',?)")
        .bind(rollout.to_str().unwrap())
        .execute(&index)
        .await
        .unwrap();

    let first = page(&f, Some(HistorySource::File), None, 10).await;
    assert_eq!(first.items[0].item.content_preview, "first");
    let db = sqlx::SqlitePool::connect_with(
        sqlx::sqlite::SqliteConnectOptions::new()
            .filename(f.root.path().join("cache/session-timeline.db")),
    )
    .await
    .unwrap();
    let row = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT rowid FROM cached_turns WHERE source_key='file/session'",
        )
        .fetch_one(&db)
    };
    let cached = row().await.unwrap();
    assert_eq!(page(&f, Some(HistorySource::File), None, 10).await, first);
    assert_eq!(row().await.unwrap(), cached);

    sqlx::query("UPDATE cached_turns SET payload=x'ff' WHERE source_key='file/session'")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(page(&f, Some(HistorySource::File), None, 10).await, first);

    assert_eq!(write_prefix("other"), cutoff);
    assert_eq!(
        page(&f, Some(HistorySource::File), None, 10).await.items[0]
            .item
            .content_preview,
        "other"
    );
    std::fs::remove_file(prefix).unwrap();
    let file = TurnTimelineService::new(f.app.event_ingest_service())
        .with_history_source(Some(HistorySource::File));
    assert!(matches!(
        file.page(f.session.clone(), TurnTimelineDirection::Forward, None, 10)
            .await,
        Err(pontia_agent_control::TurnTimelineServiceError::SourceUnavailable)
    ));
    assert_eq!(
        page(&f, None, None, 10).await.history_source,
        Some(HistorySource::Native)
    );
    std::fs::remove_file(&rollout).unwrap();
    assert!(matches!(
        file.page(f.session.clone(), TurnTimelineDirection::Forward, None, 10)
            .await,
        Err(pontia_agent_control::TurnTimelineServiceError::SourceUnavailable)
    ));
    f.shutdown().await;
}

#[tokio::test]
async fn cached_page_keeps_rollout_order_when_an_item_arrives_after_the_next_turn() {
    let f = Fixture::new(turn(json!([])), vec![]).await;
    let mut completed = f.server_state.turns.lock().await.clone();
    completed[0]["status"] = json!("completed");
    let mut second = completed[0].clone();
    second["id"] = json!("second");
    completed.push(second);
    let runtime = CodexRuntime::existing(f.root.path()).await.unwrap();
    CodexService::new(f.app.event_ingest_service())
        .reconcile_turns(&f.session, &runtime, &completed)
        .await
        .unwrap();

    let rollout = f.root.path().join("rollout.jsonl");
    let mut records = vec![json!({"type":"session_meta","payload":{"id":"thread"}})];
    for (id, text) in [
        ("native-turn", "first"),
        ("second", "second"),
        ("native-turn", "late"),
    ] {
        records.push(json!({"type":"response_item","payload":{"type":"message","role":"assistant","turn_id":id,"content":[{"text":text}]}}));
    }
    std::fs::write(
        &rollout,
        records
            .iter()
            .map(|row| format!("{row}\n"))
            .collect::<String>(),
    )
    .unwrap();
    sqlx::query("UPDATE agent_bindings SET client_session_file=? WHERE session_id=?")
        .bind(rollout.to_str().unwrap())
        .bind(&f.session)
        .execute(&f.app.db())
        .await
        .unwrap();
    for _ in 0..2 {
        let page = page(&f, Some(HistorySource::File), None, 10).await;
        assert_eq!(
            page.items
                .iter()
                .map(|i| i.item.content_preview.as_str())
                .collect::<Vec<_>>(),
            ["first", "second", "late"]
        );
    }
    f.shutdown().await;
}
