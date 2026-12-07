use super::*;
use pontia_agent_control::LiveOutputStreamEvent;

fn text(text: &str) -> Value {
    json!([{"type":"content","content":{"type":"text","text":text}}])
}

fn notification(update: Value) -> Value {
    json!({"update": update})
}

async fn start(steps: Vec<Vec<Value>>) -> (Harness, String, String) {
    let h = Harness::new(&[("ACP_LIVE_SCRIPT", "1"), ("ACP_NO_UPDATES", "1")]).await;
    std::fs::write(
        h.root.path().join("live-script.json"),
        serde_json::to_vec(&steps).unwrap(),
    )
    .unwrap();
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap()
        .turn_id;
    h.release("update-1");
    (h, session, turn)
}

async fn step(h: &Harness, index: usize) {
    h.release(&format!("live-1-{index}"));
    tokio::time::timeout(Duration::from_secs(5), async {
        while !h.wire().iter().any(|frame| {
            frame["id"] == format!("live-barrier-1-{index}") && frame.get("error").is_some()
        }) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("script notification barrier");
}

fn snapshot(h: &Harness, session: &str, turn: &str) -> Value {
    serde_json::to_value(h.app.live_output().snapshot(session, turn).unwrap()).unwrap()
}

fn tool<'a>(snapshot: &'a Value, id: &str) -> &'a Value {
    snapshot["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["call_id"] == id)
        .unwrap()
}

#[tokio::test]
async fn rolling_snapshot_keeps_in_flight_calls_and_accepts_later_results() {
    let call = |id: usize, status: &str| {
        notification(json!({
            "sessionUpdate":"tool_call","toolCallId":id.to_string(),"title":"Run","status":status
        }))
    };
    let result = |id: usize| {
        notification(json!({
            "sessionUpdate":"tool_call_update","toolCallId":id.to_string(),"status":"completed","rawOutput":id
        }))
    };
    let (h, session, turn) = start(vec![
        (0..256)
            .map(|id| {
                call(
                    id,
                    if matches!(id, 1 | 2) {
                        "completed"
                    } else {
                        "pending"
                    },
                )
            })
            .collect(),
        vec![
            call(256, "in_progress"),
            call(257, "pending"),
            call(258, "pending"),
        ],
        vec![result(0), result(256), result(257)],
    ])
    .await;
    step(&h, 0).await;
    let full = snapshot(&h, &session, &turn);
    let pending_id = &tool(&full, "0")["item_id"];
    step(&h, 1).await;
    let rolled = snapshot(&h, &session, &turn);
    let items = rolled["items"].as_array().unwrap();
    assert_eq!(items.len(), 256);
    assert_eq!(items[0]["item_id"], *pending_id);
    assert_eq!(items[1]["call_id"], "3");
    assert_eq!(items[254]["call_id"], "256");
    assert_eq!(items[255]["call_id"], "257");
    step(&h, 2).await;
    let finished = snapshot(&h, &session, &turn);
    assert!(finished["sequence"].as_u64() > rolled["sequence"].as_u64());
    for id in [0, 256, 257] {
        let call = tool(&finished, &id.to_string());
        assert_eq!(call["item_id"], tool(&rolled, &id.to_string())["item_id"]);
        assert_eq!(call["result"]["content"], id);
    }
    h.release("release-1");
    h.wait_turn(&session, &turn, "completed").await;
    h.stop().await;
}

#[tokio::test]
async fn usage_reports_update_the_session_without_starting_a_turn() {
    use pontia_agent_control::ContextUsageCapability;

    let (h, session, turn) = start(vec![
        vec![json!({"sessionId":"wrong", "update":{"sessionUpdate":"usage_update","used":1,"size":2}})],
        vec![notification(json!({"sessionUpdate":"usage_update","used":32_000,"size":128_000,
            "cost":{"amount":0.01,"currency":"USD"}}))],
        vec![notification(json!({"sessionUpdate":"usage_update","used":80_000,"size":64_000})),
            notification(json!({"sessionUpdate":"usage_update","used":1,"size":0}))],
    ]).await;
    step(&h, 0).await;
    let view = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view.context_usage, None);
    assert_eq!(
        view.capabilities.context_usage,
        ContextUsageCapability::Unsupported
    );

    for (index, used, max, remaining, ratio) in [
        (1, 32_000, 128_000, 96_000, 0.25),
        (2, 80_000, 64_000, 0, 1.0),
    ] {
        step(&h, index).await;
        let view = h
            .app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            view.capabilities.context_usage,
            ContextUsageCapability::Exact
        );
        let usage = view.context_usage.unwrap();
        assert_eq!(usage.used_tokens, Some(used));
        assert_eq!(usage.max_tokens, Some(max));
        assert_eq!(usage.remaining_tokens, Some(remaining));
        assert_eq!(usage.usage_ratio, Some(ratio));
        assert_eq!(usage.confidence, "exact");
    }
    assert_eq!(h.events(&session, "session.context_usage_updated").await, 2);
    assert_eq!(h.events(&session, "turn.started").await, 0);
    h.release("release-1");
    h.wait_turn(&session, &turn, "completed").await;
    h.stop().await;
}

#[tokio::test]
async fn interleaved_tools_and_text_survive_partial_call_snapshots_and_reconnect() {
    let (h, session, turn) = start(vec![
        vec![notification(json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Execute","kind":"execute","status":"pending","rawInput":{"command":"first"}}))],
        vec![
            notification(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"before"}})),
            notification(json!({"sessionUpdate":"tool_call","toolCallId":"b","title":"Execute","rawInput":{"command":"second"}})),
            notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"in_progress","content":text("a")})),
        ],
        vec![
            notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"b","status":"failed","content":text("failure"),"rawOutput":{"code":7}})),
            notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","content":text("ab")})),
            notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","title":"Execute updated","rawInput":{"command":"updated"}})),
        ],
        vec![
            notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed","rawOutput":{"stdout":"ab"}})),
            notification(json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Execute updated","status":"pending"})),
            notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"in_progress"})),
            notification(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":" after"}})),
        ],
    ]).await;
    let mut stream = h.app.live_output().subscribe_session(&session);
    step(&h, 0).await;
    let first = snapshot(&h, &session, &turn);
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    assert!(tool(&first, "a").get("status").is_none());
    assert_eq!(
        tool(&first, "a")["managed_tool_use"]["input"],
        json!({"type":"bash","command":"first"})
    );
    step(&h, 1).await;
    let running = snapshot(&h, &session, &turn);
    assert_eq!(tool(&running, "a")["status"], json!({"phase":"running"}));
    assert_eq!(tool(&running, "a")["output"]["text"], "a");
    assert!(tool(&running, "a").get("result").is_none());
    step(&h, 2).await;
    let partial = snapshot(&h, &session, &turn);
    assert_eq!(partial["items"].as_array().unwrap().len(), 3);
    assert_eq!(
        tool(&partial, "a")["arguments"],
        json!({"command":"updated"})
    );
    assert_eq!(tool(&partial, "a")["output"]["text"], "ab");
    assert_eq!(
        tool(&partial, "a")["managed_tool_use"],
        json!({"tool_name":"Execute updated","input":{"type":"bash","command":"updated"}})
    );
    assert_eq!(
        tool(&partial, "b")["arguments"],
        json!({"command":"second"})
    );
    assert_eq!(tool(&partial, "b")["result"]["error"], json!({"code":7}));
    assert_eq!(tool(&partial, "b")["status"]["outcome"], "failed");
    h.wait_turn(&session, &turn, "running").await;
    let mut reconnected = h.app.live_output().subscribe_session(&session);
    assert_eq!(
        serde_json::to_value(reconnected.initial_snapshot.take().unwrap()).unwrap(),
        partial
    );
    step(&h, 3).await;
    assert!(matches!(
        reconnected.recv().await.unwrap(),
        LiveOutputStreamEvent::Updates { .. }
    ));
    let finished = snapshot(&h, &session, &turn);
    assert_eq!(finished["items"].as_array().unwrap().len(), 3);
    assert_eq!(
        tool(&finished, "a")["status"],
        json!({"phase":"ended","outcome":"succeeded"})
    );
    assert_eq!(tool(&finished, "a")["output"]["text"], "ab");
    assert_eq!(tool(&finished, "a")["result"]["content"], "ab");
    assert_eq!(
        tool(&finished, "a")["arguments"],
        json!({"command":"updated"})
    );
    assert_eq!(finished["items"][1]["text"], "before after");
    // The first tool arrives as a snapshot; subsequent discoveries use exactly
    // one call update, while later call metadata changes use snapshots.
    let mut calls = Vec::new();
    while let Ok(Ok(event)) = tokio::time::timeout(Duration::from_millis(20), stream.recv()).await {
        if let LiveOutputStreamEvent::Updates { updates, .. } = event {
            for update in updates {
                if let pontia_agent_control::LiveOutputUpdate::ToolCall { call_id, .. } = update {
                    calls.push(call_id);
                }
            }
        }
    }
    assert_eq!(calls, ["b"]);
    h.release("release-1");
    h.wait_turn(&session, &turn, "completed").await;
    assert!(h.app.live_output().snapshot(&session, &turn).is_none());
    h.stop().await;
}

#[tokio::test]
async fn shell_cards_require_both_a_shell_invocation_and_a_command() {
    let (h, session, turn) = start(vec![vec![
        notification(json!({"sessionUpdate":"tool_call","toolCallId":"grok","title":"Execute `echo hello`"})),
        notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"grok","content":text("hello"),"status":"completed"})),
        notification(json!({"sessionUpdate":"tool_call","toolCallId":"delayed","title":"Terminal","kind":"execute"})),
        notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"delayed","rawInput":{"cmd":"pwd"}})),
        notification(json!({"sessionUpdate":"tool_call","toolCallId":"other","title":"Lookup","rawInput":{"cmd":"lookup"}})),
        notification(json!({"sessionUpdate":"tool_call","toolCallId":"missing","title":"Terminal","kind":"execute","rawInput":{"argv":["ls"]}})),
    ]]).await;
    step(&h, 0).await;
    let items = snapshot(&h, &session, &turn);
    assert_eq!(
        tool(&items, "grok")["managed_tool_use"]["input"],
        json!({"type":"bash","command":"echo hello"})
    );
    assert_eq!(tool(&items, "grok")["result"]["content"], "hello");
    assert_eq!(
        tool(&items, "delayed")["managed_tool_use"]["input"],
        json!({"type":"bash","command":"pwd"})
    );
    for id in ["other", "missing"] {
        assert!(tool(&items, id).get("managed_tool_use").is_none());
    }
    h.release("release-1");
    h.wait_turn(&session, &turn, "completed").await;
    h.stop().await;
}

#[tokio::test]
async fn file_kind_and_arguments_survive_separate_notifications() {
    let (h, session, turn) = start(vec![vec![
        notification(json!({"sessionUpdate":"tool_call","toolCallId":"r","kind":"read","title":"Inspect source"})),
        notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"r","rawInput":{"path":"a.rs"}})),
        notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"r","status":"failed","rawOutput":{"stdout":"partial","stderr":"failure"}})),
    ]]).await;
    step(&h, 0).await;
    let items = snapshot(&h, &session, &turn);
    let read = tool(&items, "r");
    assert_eq!(
        read["managed_tool_use"]["input"],
        json!({"type":"read","path":"a.rs"})
    );
    assert_eq!(read["result"]["error"], "partial\nfailure");
    h.release("release-1");
    h.wait_turn(&session, &turn, "completed").await;
    h.stop().await;
}

fn thought(text: &str) -> Value {
    notification(
        json!({"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":text}}),
    )
}

#[tokio::test]
async fn consecutive_thoughts_merge_and_separate_around_other_items() {
    let (h, session, turn) = start(vec![
        vec![thought("Reading"), thought(" files")],
        vec![
            notification(json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Execute","rawInput":{}})),
            thought("Checking"),
            thought(" output"),
            notification(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"answer"}})),
            thought("Again"),
            notification(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":" more"}})),
            thought("Final"),
        ],
    ])
    .await;
    step(&h, 0).await;
    let first = snapshot(&h, &session, &turn);
    assert_eq!(
        first["items"],
        json!([{"kind":"reasoning","item_id":first["items"][0]["item_id"],"text":"Reading files","truncated":false}])
    );
    step(&h, 1).await;
    let items = snapshot(&h, &session, &turn)["items"].clone();
    let summary: Vec<_> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["kind"].as_str().unwrap(),
                item["text"].as_str().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("reasoning", "Reading files"),
            ("tool_call", ""),
            ("reasoning", "Checking output"),
            ("assistant_text", "answer more"),
            ("reasoning", "Again"),
            ("reasoning", "Final"),
        ]
    );
    h.release("release-1");
    h.wait_turn(&session, &turn, "completed").await;
    h.stop().await;
}

#[tokio::test]
async fn unassociated_and_non_display_notifications_do_not_create_live_content() {
    let (h, session, turn) = start(vec![vec![
        notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"unknown","status":"failed","content":text("orphan"),"rawOutput":"orphan"})),
        notification(json!({"sessionUpdate":"agent_thought_chunk","content":{"type":"image","data":"","mimeType":"image/png"}})),
        notification(json!({"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":""}})),
        json!({"sessionId":"wrong","update":{"sessionUpdate":"tool_call","toolCallId":"wrong","title":"Wrong"}}),
    ]]).await;
    step(&h, 0).await;
    assert!(h.app.live_output().snapshot(&session, &turn).is_none());
    h.stop().await;
}

#[tokio::test]
async fn diff_content_is_preserved_as_managed_file_changes() {
    let (h, session, turn) = start(vec![vec![notification(json!({
        "sessionUpdate":"tool_call",
        "toolCallId":"edit-1",
        "name":"edit_file",
        "title":"Edit file",
        "rawInput":{"path":"/workspace/existing.rs"},
        "content":[
            {"type":"diff","path":"/workspace/existing.rs","oldText":"fn old() {}\n","newText":"fn new() {}\n"},
            {"type":"diff","path":"/workspace/new.rs","newText":"fn added() {}\n"},
            {"type":"diff","path":"/workspace/no-newline.rs","oldText":"old","newText":"new"}
        ]
    }))]]).await;

    step(&h, 0).await;
    assert_eq!(
        tool(&snapshot(&h, &session, &turn), "edit-1")["managed_tool_use"],
        json!({
            "tool_name":"edit_file",
            "input":{"type":"file_changes","changes":[
                {
                    "path":"/workspace/existing.rs",
                    "operation":"update",
                    "diff":"--- /workspace/existing.rs\n+++ /workspace/existing.rs\n@@ -1,1 +1,1 @@\n-fn old() {}\n+fn new() {}\n"
                },
                {
                    "path":"/workspace/new.rs",
                    "operation":"add",
                    "diff":"--- /workspace/new.rs\n+++ /workspace/new.rs\n@@ -1,0 +1,1 @@\n+fn added() {}\n"
                },
                {
                    "path":"/workspace/no-newline.rs",
                    "operation":"update",
                    "diff":"--- /workspace/no-newline.rs\n+++ /workspace/no-newline.rs\n@@ -1,1 +1,1 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n"
                }
            ]}
        })
    );
    h.stop().await;
}

#[tokio::test]
async fn plan_updates_replace_the_visible_managed_plan() {
    let (h, session, turn) = start(vec![
        vec![notification(json!({"sessionUpdate":"plan","entries":[
            {"content":"Inspect ACP handling","priority":"high","status":"in_progress"},
            {"content":"Add coverage","priority":"medium","status":"pending"}
        ]}))],
        vec![notification(json!({"sessionUpdate":"plan","entries":[
            {"content":"Inspect ACP handling","priority":"high","status":"completed"},
            {"content":"Add coverage","priority":"medium","status":"in_progress"}
        ]}))],
        vec![notification(
            json!({"sessionUpdate":"tool_call","toolCallId":"acp-plan","title":"Native call"}),
        )],
    ])
    .await;

    step(&h, 0).await;
    let first = snapshot(&h, &session, &turn);
    let plan = tool(&first, "acp-plan");
    assert_eq!(plan["tool_name"], "plan");
    assert_eq!(
        plan["managed_tool_use"]["input"]["entries"][0]["status"],
        "in_progress"
    );

    step(&h, 1).await;
    let updated = snapshot(&h, &session, &turn);
    assert_eq!(updated["items"].as_array().unwrap().len(), 1);
    assert_eq!(tool(&updated, "acp-plan")["item_id"], plan["item_id"]);
    assert_eq!(
        tool(&updated, "acp-plan")["managed_tool_use"]["input"]["entries"],
        json!([
            {"content":"Inspect ACP handling","priority":"high","status":"completed"},
            {"content":"Add coverage","priority":"medium","status":"in_progress"}
        ])
    );
    step(&h, 2).await;
    let collided = snapshot(&h, &session, &turn);
    assert_eq!(collided["items"].as_array().unwrap().len(), 2);
    assert_eq!(tool(&collided, "acp-plan")["tool_name"], "Native call");
    assert_eq!(tool(&collided, "acp-plan-1")["tool_name"], "plan");
    h.stop().await;
}

#[tokio::test]
async fn update_only_discovery_preserves_omitted_content_and_clears_explicit_empty_content() {
    let (h, session, turn) = start(vec![
        vec![notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","title":"Discovered","content":text("a")}))],
        vec![notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"in_progress"}))],
        vec![notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","content":[]}))],
    ]).await;
    step(&h, 0).await;
    step(&h, 1).await;
    assert_eq!(
        tool(&snapshot(&h, &session, &turn), "a")["output"]["text"],
        "a"
    );
    step(&h, 2).await;
    assert_eq!(
        tool(&snapshot(&h, &session, &turn), "a")["output"]["text"],
        ""
    );
    h.stop().await;
}

#[tokio::test]
async fn results_distinguish_missing_null_and_actual_failure_content() {
    let (h, session, turn) = start(vec![vec![
        notification(json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"No return","status":"completed"})),
        notification(json!({"sessionUpdate":"tool_call","toolCallId":"b","title":"Null return","status":"completed","rawOutput":null})),
        notification(json!({"sessionUpdate":"tool_call","toolCallId":"c","title":"Text failure","status":"failed","content":text("error details")})),
    ]]).await;
    step(&h, 0).await;
    let done = snapshot(&h, &session, &turn);
    assert!(tool(&done, "a").get("result").is_none());
    assert_eq!(tool(&done, "a")["status"]["outcome"], "succeeded");
    assert_eq!(
        tool(&done, "b")["result"],
        json!({"content":null,"truncated":false})
    );
    assert_eq!(tool(&done, "c")["result"]["error"], "error details");
    h.stop().await;
}

#[tokio::test]
async fn unsupported_tool_content_does_not_manufacture_text_but_replaces_prior_output() {
    let content = json!([{"type":"terminal","terminalId":"native-terminal"}]);
    let (h, session, turn) = start(vec![
        vec![notification(json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Terminal","content":content}))],
        vec![notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","content":text("visible")}))],
        vec![notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed","content":content}))],
    ]).await;
    step(&h, 0).await;
    assert!(
        tool(&snapshot(&h, &session, &turn), "a")
            .get("output")
            .is_none()
    );
    step(&h, 1).await;
    assert_eq!(
        tool(&snapshot(&h, &session, &turn), "a")["output"]["text"],
        "visible"
    );
    step(&h, 2).await;
    let done = snapshot(&h, &session, &turn);
    assert_eq!(tool(&done, "a")["output"]["text"], "");
    assert!(tool(&done, "a").get("result").is_none());
    h.stop().await;
}

#[tokio::test]
async fn textual_resource_content_is_available_as_output_and_terminal_result() {
    let content = json!([{"type":"content","content":{"type":"resource","resource":{
        "uri":"test://tool-result", "mimeType":"text/plain", "text":"resource output"
    }}}]);
    let (h, session, turn) = start(vec![
        vec![notification(json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Resource","content":content}))],
        vec![notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed","content":content}))],
    ]).await;
    step(&h, 0).await;
    let running = snapshot(&h, &session, &turn);
    assert_eq!(tool(&running, "a")["output"]["text"], "resource output");
    assert!(tool(&running, "a").get("result").is_none());
    step(&h, 1).await;
    assert_eq!(
        tool(&snapshot(&h, &session, &turn), "a")["result"]["content"],
        "resource output"
    );
    h.stop().await;
}

#[tokio::test]
async fn later_content_replacements_preserve_native_returns_until_explicitly_replaced() {
    let (h, session, turn) = start(vec![
        vec![notification(json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Return","status":"completed","rawOutput":{"exitCode":0}}))],
        vec![notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed","content":text("display changed")}))],
        vec![notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","rawOutput":null}))],
        vec![notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed","content":text("display changed again")}))],
    ]).await;
    step(&h, 0).await;
    step(&h, 1).await;
    let updated = snapshot(&h, &session, &turn);
    assert_eq!(
        tool(&updated, "a")["result"]["content"],
        json!({"exitCode":0})
    );
    assert_eq!(tool(&updated, "a")["output"]["text"], "display changed");
    step(&h, 2).await;
    step(&h, 3).await;
    let updated = snapshot(&h, &session, &turn);
    assert_eq!(
        tool(&updated, "a")["result"],
        json!({"content":null,"truncated":false})
    );
    assert_eq!(
        tool(&updated, "a")["output"]["text"],
        "display changed again"
    );
    h.stop().await;
}

#[tokio::test]
async fn shared_capacity_limits_reject_calls_and_bound_output_without_poisoning_following_updates()
{
    let large = "界".repeat(400_000);
    let (h, session, turn) = start(vec![
        vec![
            notification(json!({"sessionUpdate":"tool_call","toolCallId":"oversized","title":"Large input","rawInput":"x".repeat(65536)})),
            notification(json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Valid","rawInput":{}})),
            notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","content":text(&large),"rawOutput":large})),
        ],
        vec![notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","content":[],"rawOutput":{"small":true}}))],
        (0..256).map(|i| notification(json!({"sessionUpdate":"tool_call","toolCallId":format!("call-{i}"),"title":"Tool"}))).collect(),
        vec![notification(json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed"}))],
    ]).await;
    step(&h, 0).await;
    let bounded = snapshot(&h, &session, &turn);
    assert_eq!(bounded["items"].as_array().unwrap().len(), 1);
    let a = tool(&bounded, "a");
    assert_eq!(a["output"]["truncated"], true);
    assert!(a["output"]["text"].as_str().unwrap().len() < 1024 * 1024);
    assert_eq!(a["result"]["truncated"], true);
    step(&h, 1).await;
    let replaced = snapshot(&h, &session, &turn);
    assert_eq!(
        tool(&replaced, "a")["output"],
        json!({"text":"","truncated":false})
    );
    assert_eq!(
        tool(&replaced, "a")["result"],
        json!({"content":{"small":true},"truncated":false})
    );
    step(&h, 2).await;
    step(&h, 3).await;
    let full = snapshot(&h, &session, &turn);
    assert_eq!(full["items"].as_array().unwrap().len(), 256);
    assert_eq!(tool(&full, "a")["status"]["outcome"], "succeeded");
    h.stop().await;
}

#[tokio::test]
async fn load_replay_never_creates_live_tools_or_reasoning() {
    let h = Harness::new(&[]).await;
    std::fs::write(h.root.path().join("history.jsonl"), format!("{}\n{}\n{}\n",
        json!({"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"old thought"}}),
        json!({"sessionUpdate":"tool_call","toolCallId":"history","title":"Old tool","status":"in_progress"}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"history","status":"completed","content":text("old output")}))).unwrap();
    let session = h.create("first").await.unwrap();
    assert!(
        h.app
            .live_output()
            .subscribe_session(&session)
            .initial_snapshot
            .is_none()
    );
    h.history(&session).await.unwrap();
    assert!(
        h.app
            .live_output()
            .subscribe_session(&session)
            .initial_snapshot
            .is_none()
    );
    h.stop().await;
}

#[tokio::test]
async fn reattached_subscription_receives_active_output_before_history_replays() {
    let (mut h, session, turn) = start(vec![
        vec![notification(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"before"}}))],
        vec![notification(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":" after"}}))],
    ]).await;
    step(&h, 0).await;
    h.wait_turn(&session, &turn, "running").await;
    h.restart().await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let view = h
                .app
                .queries()
                .get_session(&session)
                .await
                .unwrap()
                .unwrap();
            if view.capabilities.interrupt {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(matches!(h.history(&session).await,
        Err(pontia_agent_control::TurnTimelineServiceError::Pending(reason)) if reason.contains("reattached")));
    let mut stream = h.app.live_output().subscribe_session(&session);
    step(&h, 1).await;
    let event = tokio::time::timeout(Duration::from_secs(5), stream.recv())
        .await
        .unwrap()
        .unwrap();
    let LiveOutputStreamEvent::Snapshot { snapshot } = event else {
        panic!("expected live output snapshot after reattachment");
    };
    assert_eq!(snapshot.identity.turn_id, turn);
    assert!(matches!(snapshot.items.as_slice(),
        [pontia_agent_control::LiveOutputItem::AssistantText { text, .. }] if text == " after"));
    assert_eq!(h.requests("session/load"), 1);
    h.release("release-1");
    h.wait_turn(&session, &turn, "completed").await;
    h.wait_requests("session/load", 2).await;
    let history = h.history(&session).await.unwrap();
    assert_eq!(history.items[1].item.content_preview, "before after");
    assert_eq!(h.requests("session/prompt"), 1);
    h.stop().await;
}
