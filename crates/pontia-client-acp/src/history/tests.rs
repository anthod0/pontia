use serde_json::{Value, json};

use super::{Anchor, Message, append, collect, render::render};

#[test]
fn replay_renders_agent_thought_chunks_as_thinking() {
    let mut messages = Vec::new();
    collect(
        &mut messages,
        &json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"go"}}),
        None,
    )
    .unwrap();
    collect(
        &mut messages,
        &json!({"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"inspect"}}),
        None,
    )
    .unwrap();

    let timeline = render(&messages, 0, 2, Some("turn"), None).unwrap();
    assert_eq!(timeline[1].item.kind, "thinking");
    assert_eq!(timeline[1].item.role, "assistant");
    assert_eq!(timeline[1].item.content_preview, "inspect");
}

#[test]
fn replay_merges_consecutive_thought_and_text_chunks_separately() {
    let mut messages = Vec::new();
    for update in [
        json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"go"}}),
        json!({"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"inspect "}}),
        json!({"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"files"}}),
        json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"done "}}),
        json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"now"}}),
    ] {
        collect(&mut messages, &update, None).unwrap();
    }

    let timeline = render(&messages, 0, 2, Some("turn"), None).unwrap();
    assert!(
        timeline
            .windows(2)
            .all(|pair| pair[0].item.item_id < pair[1].item.item_id)
    );
    let entries: Vec<_> = timeline
        .iter()
        .map(|entry| {
            (
                entry.item.kind.as_str(),
                entry.item.role.as_str(),
                entry.item.content_preview.as_str(),
            )
        })
        .collect();
    assert_eq!(
        entries,
        [
            ("user", "user", "go"),
            ("thinking", "assistant", "inspect files"),
            ("assistant", "assistant", "done now"),
        ]
    );
}

#[test]
fn replay_skips_non_text_content_blocks() {
    let mut messages = Vec::new();
    for update in [
        json!({"sessionUpdate":"user_message_chunk","content":{"type":"image","data":"abc","mimeType":"image/png"}}),
        json!({"sessionUpdate":"agent_message_chunk","content":{"type":"audio","data":"abc","mimeType":"audio/wav"}}),
        json!({"sessionUpdate":"agent_thought_chunk","content":{"type":"resource","resource":{"uri":"file:///tmp/a"}}}),
        json!({"sessionUpdate":"agent_message_chunk","content":{"type":"resource_link","uri":"file:///tmp/a","name":"a"}}),
        json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"go"}}),
        json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"done"}}),
    ] {
        collect(&mut messages, &update, None).unwrap();
    }

    let timeline = render(&messages, 0, 2, Some("turn"), None).unwrap();
    assert_eq!(
        timeline
            .iter()
            .map(|entry| (
                entry.item.kind.as_str(),
                entry.item.content_preview.as_str()
            ))
            .collect::<Vec<_>>(),
        [("user", "go"), ("assistant", "done")]
    );
}

#[test]
fn standard_tool_updates_render_call_state_and_separate_results() {
    let mut messages = Vec::new();
    append(&mut messages, "user", "go");
    for update in [
        json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"Inspect","status":"pending"}),
        json!({"sessionUpdate":"tool_call","toolCallId":"b","title":"Run"}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"in_progress","content":[{"type":"content","content":{"type":"text","text":"partial"}}]}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"b","rawOutput":{"code":7}}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"b","status":"failed","content":[{"type":"content","content":{"type":"text","text":"fallback"}}]}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"a","title":"Read","status":"completed","content":[{"type":"content","content":{"type":"text","text":"one"}},{"type":"content","content":{"type":"text","text":"two"}}]}),
    ] {
        collect(&mut messages, &update, None).unwrap();
    }
    let timeline = render(&messages, 0, 2, Some("turn"), None).unwrap();
    let tools: Vec<_> = timeline
        .iter()
        .skip(1)
        .map(|entry| {
            let item = &entry.item;
            (
                item.kind.as_str(),
                item.call_id.as_deref(),
                item.status.as_deref(),
                item.content_preview.as_str(),
            )
        })
        .collect();
    assert_eq!(
        tools,
        [
            ("tool_call", Some("a"), Some("completed"), "Read"),
            ("tool_call", Some("b"), Some("error"), "Run"),
            ("tool_result", Some("b"), Some("error"), r#"{"code":7}"#),
            ("tool_result", Some("a"), Some("completed"), "one\ntwo"),
        ]
    );
}

#[test]
fn replay_maps_shell_invocations_and_keeps_unrecognized_calls_generic() {
    let mut messages = Vec::new();
    append(&mut messages, "user", "go");
    for update in [
        json!({"sessionUpdate":"tool_call","toolCallId":"kiro","name":"execute_bash","title":"Run tests"}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"kiro","status":"failed","rawOutput":{"exitCode":1,"stderr":"failed"}}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"kiro","rawInput":{"command":"cargo test","timeout":1000}}),
        json!({"sessionUpdate":"tool_call","toolCallId":"grok","title":"Execute `echo hello`"}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"grok","status":"completed","content":[{"type":"content","content":{"type":"text","text":"hello"}}]}),
        json!({"sessionUpdate":"tool_call","toolCallId":"agy","title":"run_command","rawInput":{"CommandLine":"pwd"}}),
        json!({"sessionUpdate":"tool_call","toolCallId":"generic","title":"Local terminal","kind":"execute"}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"generic","rawInput":{"cmd":"date"}}),
        json!({"sessionUpdate":"tool_call","toolCallId":"other","title":"Inspect","rawInput":{"command":"something"}}),
        json!({"sessionUpdate":"tool_call","toolCallId":"missing","title":"Shell","rawInput":{"command":"  "}}),
    ] {
        collect(&mut messages, &update, None).unwrap();
    }
    let timeline = render(&messages, 0, 2, Some("turn"), None).unwrap();
    let calls = timeline
        .iter()
        .filter(|entry| entry.item.kind == "tool_call")
        .map(|entry| serde_json::to_value(&entry.item.managed_tool_use).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        calls,
        [
            json!({"tool_name":"execute_bash","input":{"type":"bash","command":"cargo test","timeout":1000}}),
            json!({"tool_name":"Execute `echo hello`","input":{"type":"bash","command":"echo hello"}}),
            json!({"tool_name":"run_command","input":{"type":"bash","command":"pwd"}}),
            json!({"tool_name":"Local terminal","input":{"type":"bash","command":"date"}}),
            Value::Null,
            Value::Null,
        ]
    );
    assert_eq!(timeline[2].item.status.as_deref(), Some("error"));
    assert_eq!(timeline[2].item.content_preview, "failed");
    assert_eq!(timeline[4].item.content_preview, "hello");
}

#[test]
fn replay_uses_latest_arguments_and_extracts_structured_results() {
    let mut messages = Vec::new();
    append(&mut messages, "user", "go");
    for update in [
        json!({"sessionUpdate":"tool_call","toolCallId":"lookup","title":"Lookup","rawInput":{"query":"first"}}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"lookup","rawInput":{"query":"last"}}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"lookup","title":"Lookup finished","status":"failed","rawOutput":{"content":[{"type":"text","text":"first line"},{"type":"content","content":{"type":"text","text":"second line"}}]}}),
    ] {
        collect(&mut messages, &update, None).unwrap();
    }
    let timeline = render(&messages, 0, 2, Some("turn"), None).unwrap();
    assert_eq!(timeline[1].item.title.as_deref(), Some("Lookup finished"));
    assert_eq!(
        serde_json::from_str::<Value>(&timeline[1].item.content_preview).unwrap(),
        json!({"query":"last"})
    );
    assert_eq!(timeline[2].item.content_preview, "first line\nsecond line");
    assert_eq!(timeline[2].item.status.as_deref(), Some("error"));
}

#[test]
fn replay_maps_native_tool_arguments_across_updates() {
    for (name, args, expected) in [
        (
            "read_file",
            json!({"target_file":"g.rs","offset":4,"limit":2}),
            json!({"type":"read","path":"g.rs","start_line":4,"end_line":5}),
        ),
        (
            "search_web",
            json!({"Query":"rust"}),
            json!({"type":"web_search","query":"rust"}),
        ),
        (
            "web_search",
            json!({"query":"cargo"}),
            json!({"type":"web_search","query":"cargo"}),
        ),
        (
            "fs_read",
            json!({"operations":[{"path":"k.rs","mode":"Line"}]}),
            json!({"type":"read","path":"k.rs"}),
        ),
        (
            "fs_write",
            json!({"path":"k.rs","command":"strReplace"}),
            json!({"type":"edit","path":"k.rs","edits_count":1}),
        ),
        (
            "fs_write",
            json!({"path":"k.rs","command":"strReplace","oldStr":"old","newStr":"new"}),
            json!({"type":"file_changes","changes":[{"path":"k.rs","operation":"update","diff":"@@\n-old\n+new\n"}]}),
        ),
        (
            "multi_replace_file_content",
            json!({"TargetFile":"k.rs","ReplacementChunks":[{"TargetContent":"a","ReplacementContent":""},{"TargetContent":"b","ReplacementContent":"c"}]}),
            json!({"type":"file_changes","changes":[{"path":"k.rs","operation":"update","diff":"@@\n-a\n@@\n-b\n+c\n"}]}),
        ),
        (
            "write_to_file",
            json!({"TargetFile":"a.rs"}),
            json!({"type":"write","path":"a.rs"}),
        ),
        (
            "run_terminal_cmd",
            json!({"command":"pwd"}),
            json!({"type":"bash","command":"pwd"}),
        ),
    ] {
        let mut messages = Vec::new();
        append(&mut messages, "user", "go");
        collect(
            &mut messages,
            &json!({"sessionUpdate":"tool_call","toolCallId":"call","name":name,"title":"Tool","rawInput":{"path":"first.rs","oldText":"before","newText":"after"}}),
            None,
        )
        .unwrap();
        collect(
            &mut messages,
            &json!({"sessionUpdate":"tool_call_update","toolCallId":"call","rawInput":args}),
            None,
        )
        .unwrap();
        let timeline = render(&messages, 0, 2, Some("turn"), None).unwrap();
        assert_eq!(
            serde_json::to_value(&timeline[1].item.managed_tool_use).unwrap(),
            json!({"tool_name":name,"input":expected})
        );
    }
}

#[test]
fn replay_preserves_diff_calls_and_the_latest_plan() {
    let mut messages = Vec::new();
    append(&mut messages, "user", "go");
    for update in [
        json!({"sessionUpdate":"tool_call","toolCallId":"edit","name":"edit_file","title":"Edit file","kind":"execute","rawInput":{"path":"other.rs","oldText":"ignored","newText":"ignored"},"content":[
            {"type":"diff","path":"/workspace/main.rs","oldText":"old\n","newText":"new\n"}
        ]}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"edit","rawInput":{"path":"later.rs","oldText":"a","newText":"b"}}),
        json!({"sessionUpdate":"plan","entries":[
            {"content":"Inspect","priority":"high","status":"pending"}
        ]}),
        json!({"sessionUpdate":"plan","entries":[
            {"content":"Inspect","priority":"high","status":"completed"},
            {"content":"Test","priority":"medium","status":"in_progress"}
        ]}),
    ] {
        collect(&mut messages, &update, None).unwrap();
    }

    let timeline = render(&messages, 0, 2, Some("turn"), None).unwrap();
    assert_eq!(timeline.len(), 3);
    assert_eq!(
        serde_json::to_value(&timeline[1].item.managed_tool_use).unwrap(),
        json!({"tool_name":"edit_file","input":{"type":"file_changes","changes":[{
            "path":"/workspace/main.rs",
            "operation":"update",
            "diff":"--- /workspace/main.rs\n+++ /workspace/main.rs\n@@ -1,1 +1,1 @@\n-old\n+new\n"
        }]}})
    );
    assert_eq!(
        serde_json::to_value(&timeline[2].item.managed_tool_use).unwrap(),
        json!({"tool_name":"plan","input":{"type":"plan","entries":[
            {"content":"Inspect","priority":"high","status":"completed"},
            {"content":"Test","priority":"medium","status":"in_progress"}
        ]}})
    );
}

#[test]
fn replay_scopes_plans_to_turns_and_avoids_native_call_ids() {
    let mut messages = Vec::new();
    append(&mut messages, "user", "one");
    collect(
        &mut messages,
        &json!({"sessionUpdate":"plan","entries":[
            {"content":"First turn","priority":"high","status":"completed"}
        ]}),
        None,
    )
    .unwrap();
    append(&mut messages, "user", "two");
    for update in [
        json!({"sessionUpdate":"plan","entries":[
            {"content":"Second turn","priority":"medium","status":"in_progress"}
        ]}),
        json!({"sessionUpdate":"tool_call","toolCallId":"acp-plan","title":"Native call"}),
    ] {
        collect(&mut messages, &update, None).unwrap();
    }

    let first = render(&messages, 0, 3, Some("first"), None).unwrap();
    let second = render(&messages, 3, 6, Some("second"), None).unwrap();
    assert_eq!(first.len(), 2);
    assert_eq!(second.len(), 3);
    assert_eq!(first[1].item.content_preview, "plan");
    assert_eq!(second[1].item.content_preview, "plan");
    assert_ne!(second[1].item.call_id, second[2].item.call_id);
    assert_eq!(second[2].item.content_preview, "Native call");
}

#[test]
fn kiro_replay_keeps_checkpoints_between_chunks_and_between_turns() {
    let mut messages = Vec::new();
    append(&mut messages, "user", "one");
    append(&mut messages, "assistant", "before");
    messages.push(Message::compaction_separator());
    append(&mut messages, "assistant", "after");
    messages.push(Message::compaction_separator());
    append(&mut messages, "user", "two");
    let first = render(&messages, 0, 3, Some("a"), Some(false)).unwrap();
    let second = render(&messages, 3, 6, Some("b"), Some(true)).unwrap();
    let entries: Vec<_> = first
        .iter()
        .chain(&second)
        .map(|entry| {
            (
                entry.turn_id.as_deref(),
                entry.item.kind.as_str(),
                entry.item.content_preview.as_str(),
            )
        })
        .collect();
    assert_eq!(
        entries,
        [
            (Some("a"), "user", "one"),
            (Some("a"), "assistant", "before"),
            (None, "context_compaction", ""),
            (Some("a"), "assistant", "after"),
            (None, "context_compaction", ""),
            (Some("b"), "user", "two"),
        ]
    );
    assert!(
        first
            .iter()
            .chain(&second)
            .map(|entry| &entry.item.item_id)
            .is_sorted()
    );
}

#[test]
fn captured_interjections_render_in_native_order_and_in_the_consuming_prompt() {
    let agents = crate::AcpAgents::builtin();
    let recipe = agents.get("grok").unwrap().interjection;
    for line in include_str!("../../tests/fixtures/interjection-history.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let mut messages = Vec::new();
        for update in case["updates"].as_array().unwrap() {
            collect(&mut messages, update, recipe).unwrap();
        }
        let promoted = matches!(case["case"].as_str(), Some("E8" | "E9" | "E10" | "E12"));
        let mut expected_user_texts = vec![case["updates"][0]["content"]["text"].as_str().unwrap()];
        let sent = case["sent"].as_array().unwrap();
        if !promoted {
            expected_user_texts.extend(sent.iter().map(|v| v.as_str().unwrap()));
        }
        let end = Anchor::Prompt { prompt: 1 }.offset(&messages).unwrap();
        let first = render(&messages, 0, end, Some("original"), None).unwrap();
        assert_eq!(
            first
                .iter()
                .filter(|i| i.item.role == "user")
                .map(|i| i.item.content_preview.as_str())
                .collect::<Vec<_>>(),
            expected_user_texts
        );
        assert!(
            first
                .windows(2)
                .all(|pair| pair[0].item.item_id < pair[1].item.item_id)
        );
        if case["case"] == "E5" {
            let i = first
                .iter()
                .position(|i| i.item.content_preview == sent[0])
                .unwrap();
            assert_eq!(first[i - 1].item.kind, "tool_call");
            assert_eq!(first[i + 1].item.role, "assistant");
        }
        if promoted {
            for (i, text) in sent.iter().enumerate() {
                let start = Anchor::Prompt { prompt: i + 1 }.offset(&messages).unwrap();
                let end = Anchor::Prompt { prompt: i + 2 }.offset(&messages).unwrap();
                let followup = render(&messages, start, end, Some("promotion"), None).unwrap();
                assert_eq!(followup[0].item.content_preview, text.as_str().unwrap());
                assert_eq!(followup[1].item.role, "assistant");
            }
        }
    }
}
