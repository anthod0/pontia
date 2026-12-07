use pontia_agent_control::client_contract::raw_transcripts::*;
use pontia_client_codex::rollout::CodexRollout;
use serde_json::{Value, json};
use std::io::Write;

fn fixture(records: &[Value]) -> (tempfile::TempDir, ResolvedAgentBinding) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("rollout.jsonl");
    let mut file = std::fs::File::create(&path).unwrap();
    writeln!(
        file,
        "{}",
        json!({"type":"session_meta","payload":{"id":"thread-a","cli_version":"0.156.1"}})
    )
    .unwrap();
    for record in records {
        writeln!(file, "{record}").unwrap();
    }
    for turn in records
        .iter()
        .filter(|record| record["type"] == "turn_context")
        .filter_map(|record| record["payload"]["turn_id"].as_str())
        .collect::<std::collections::BTreeSet<_>>()
    {
        writeln!(
            file,
            "{}",
            json!({"type":"event_msg","payload":{"type":"task_complete","turn_id":turn}})
        )
        .unwrap();
    }
    let source = CodexRollout
        .resolve(&AgentBindingResolveRequest {
            client_session_key: "thread-a".into(),
            id: "binding".into(),
            session_id: "session".into(),
            client_type: "codex".into(),
            client_session_file: Some(path),
        })
        .unwrap();
    (root, source)
}

fn finish(source: &ResolvedAgentBinding, turn: &str) {
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&source.path)
        .unwrap();
    writeln!(
        file,
        "{}",
        json!({"type":"event_msg","payload":{"type":"task_complete","turn_id":turn}})
    )
    .unwrap();
}

fn context(turn: &str) -> Value {
    json!({"type":"turn_context","payload":{"turn_id":turn}})
}
fn item(payload: Value) -> Value {
    json!({"type":"response_item","payload":payload})
}
fn read(source: ResolvedAgentBinding, native: &str) -> Vec<TurnTimelineItem> {
    let capture = |kind| {
        CodexRollout
            .capture_boundary(TimelineBoundaryCaptureRequest {
                source: source.clone(),
                kind,
                native_entry_anchor: Some(native.into()),
                allow_missing_native_entry_anchor: false,
            })
            .unwrap()
            .cursor
    };
    let head = capture(TimelineBoundaryCaptureKind::Head);
    let tail = capture(TimelineBoundaryCaptureKind::Tail);
    CodexRollout
        .read_turn_ranges(TurnTimelineReadRequest {
            source,
            ranges: vec![TurnTimelineRange {
                turn_id: "pontia-turn".into(),
                is_first_session_turn: true,
                head_cursor: head,
                tail_cursor: Some(tail),
            }],
        })
        .unwrap()
}

#[test]
fn normalizes_message_kinds_for_chat_history() {
    let (_root, source) = fixture(&[
        context("one"),
        item(json!({"type":"message","role":"user","content":[{"type":"input_text","text":"hi"}]})),
        item(
            json!({"type":"message","role":"assistant","content":[{"type":"output_text","text":"Hello!"}]}),
        ),
    ]);
    let items = read(source, "one");
    let messages: Vec<_> = items
        .iter()
        .map(|entry| {
            (
                entry.item.kind.as_str(),
                entry.item.role.as_str(),
                entry.item.raw_kind.as_deref(),
                entry.item.content_preview.as_str(),
            )
        })
        .collect();
    assert_eq!(
        messages,
        vec![
            ("user", "user", Some("message"), "hi"),
            ("assistant", "assistant", Some("message"), "Hello!"),
        ]
    );
}

#[test]
fn tool_calls_and_outputs_expose_the_same_native_call_id() {
    let (_root, source) = fixture(&[
        context("one"),
        item(json!({
            "type": "function_call",
            "name": "shell",
            "call_id": "call-1",
            "arguments": "{\"command\":\"pwd\"}"
        })),
        item(json!({
            "type": "function_call_output",
            "call_id": "call-1",
            "output": "/workspace"
        })),
    ]);

    let items = read(source, "one");
    assert_eq!(
        items
            .iter()
            .map(|item| (item.item.kind.as_str(), item.item.call_id.as_deref()))
            .collect::<Vec<_>>(),
        vec![
            ("tool_call", Some("call-1")),
            ("tool_result", Some("call-1"))
        ]
    );
}

#[test]
fn native_call_identity_associates_actual_answers_without_crossing_turns() {
    let (_root, source) = fixture(&[
        context("one"),
        item(
            json!({"type":"function_call","name":"request_user_input","call_id":"question","arguments":"{\"questions\":[{\"question\":\"Color?\"}]}"}),
        ),
        item(
            json!({"type":"function_call_output","call_id":"question","output":"{\"answers\":{\"color\":{\"answers\":[\"Blue\"]}}}"}),
        ),
        context("two"),
        item(
            json!({"type":"message","role":"user","content":[{"type":"input_text","text":"ordinary reply"}]}),
        ),
        item(json!({"type":"function_call_output","call_id":"question","output":"unrelated"})),
    ]);
    let first = read(source.clone(), "one");
    assert_eq!(first.len(), 2);
    assert_eq!(
        first[1].item.title.as_deref(),
        Some("Questions and answers")
    );
    assert!(first[1].item.content_preview.contains("Color?"));
    assert!(first[1].item.content_preview.contains("Blue"));
    let second = read(source, "two");
    assert_eq!(second[0].item.role, "user");
    assert_eq!(second[0].item.content_preview, "ordinary reply");
    assert_ne!(
        second[1].item.title.as_deref(),
        Some("Questions and answers")
    );
}

#[test]
fn preserves_long_tool_output_unknown_items_and_explicit_turn_metadata() {
    let long = "result λ\n".repeat(20_000);
    let (_root, source) = fixture(&[
        context("one"),
        item(
            json!({"type":"custom_tool_call","name":"code_mode","call_id":"code","input":"return 42"}),
        ),
        context("two"),
        item(
            json!({"type":"custom_tool_call_output","call_id":"code","output":long,"internal_chat_message_metadata_passthrough":{"turn_id":"one"}}),
        ),
        item(
            json!({"type":"new_native_item","value":{"nested":"preserved"},"internal_chat_message_metadata_passthrough":{"turn_id":"one"}}),
        ),
    ]);
    let items = read(source, "one");
    assert_eq!(items[1].item.content_preview, long);
    assert!(items[2].item.content_preview.contains("preserved"));
}

#[test]
fn rejects_malformed_sources_and_ignores_partial_final_record() {
    let (_root, source) = fixture(&[
        context("one"),
        item(json!({"type":"message","role":"assistant","content":[{"text":"done"}]})),
    ]);
    let capture = |kind| {
        CodexRollout
            .capture_boundary(TimelineBoundaryCaptureRequest {
                source: source.clone(),
                kind,
                native_entry_anchor: Some("one".into()),
                allow_missing_native_entry_anchor: false,
            })
            .unwrap()
            .cursor
    };
    let range = TurnTimelineRange {
        turn_id: "pontia-turn".into(),
        is_first_session_turn: true,
        head_cursor: capture(TimelineBoundaryCaptureKind::Head),
        tail_cursor: Some(capture(TimelineBoundaryCaptureKind::Tail)),
    };
    std::fs::OpenOptions::new()
        .append(true)
        .open(&source.path)
        .unwrap()
        .write_all(b"{\"type\":")
        .unwrap();
    assert_eq!(read(source.clone(), "one").len(), 1);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&source.path)
        .unwrap()
        .set_len(1)
        .unwrap();
    assert!(
        CodexRollout
            .read_turn_ranges(TurnTimelineReadRequest {
                source,
                ranges: vec![range]
            })
            .is_err()
    );
}

#[test]
fn reads_native_command_patch_mcp_code_mode_and_tui_answer_records() {
    // Excerpts from isolated 0.155.1 app-server/TUI probes, with only turn ids
    // retained from environment-bearing turn_context records.
    let records: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/codex-0.155.1-native-details.json")).unwrap();
    let (_root, source) = fixture(&records);
    let cases = [
        (
            "01a0c4b8-0eb2-7121-a0a9-45fff7b7e4f0",
            "APPROVAL_OK",
            "CommandExecution",
        ),
        (
            "01a0c4b9-cdd4-7b43-b619-b642a6bba68b",
            "PATCH_APPROVAL_OK",
            "FileChange",
        ),
        (
            "01a0c4bb-9bf5-7561-a79b-6f0cfdffd174",
            "blue",
            "McpToolCall",
        ),
        (
            "01a0c759-24ad-75c2-a9bf-c0694427d47d",
            "Blue",
            "function_call_output",
        ),
    ];
    for (turn, text, kind) in cases {
        let items = read(source.clone(), turn);
        assert!(
            items
                .iter()
                .any(|item| item.item.raw_kind.as_deref() == Some(kind)
                    && item.item.content_preview.contains(text)),
            "missing {kind} native content"
        );
    }
    let complex = read(source.clone(), "01a0c7c9-a719-73e2-b50a-3605fed2a78a");
    assert!(complex.iter().any(|item| {
        item.item.raw_kind.as_deref() == Some("CommandExecution")
            && item
                .item
                .content_preview
                .contains(&format!("{}LONG_OUTPUT_END", "X".repeat(20_000)))
    }));
    assert!(complex.iter().any(|item| {
        item.item.raw_kind.as_deref() == Some("SubAgentActivity")
            && item
                .item
                .content_preview
                .contains("01a0c7c9-dcae-7920-8b33-54a172b95ad5")
    }));
    assert!(complex.iter().any(
        |item| item.item.raw_kind.as_deref() == Some("agent_message")
            && item.item.content_preview.contains("CHILD_NATIVE_OK")
    ));
    let answers = read(source, "01a0c759-24ad-75c2-a9bf-c0694427d47d");
    assert!(answers.iter().any(
        |item| item.item.title.as_deref() == Some("Questions and answers")
            && item.item.content_preview.contains("Choose Red or Blue?")
    ));
}

#[test]
fn captures_native_boundaries_without_waiting_for_file_persistence() {
    let (_root, source) = fixture(&[context("one")]);
    let turn = "native:turn:with:colons";
    let head = CodexRollout
        .capture_boundary(TimelineBoundaryCaptureRequest {
            source: source.clone(),
            kind: TimelineBoundaryCaptureKind::Head,
            native_entry_anchor: Some(turn.into()),
            allow_missing_native_entry_anchor: false,
        })
        .unwrap()
        .cursor;
    assert_eq!(
        head,
        "codex-turn-v2:binding:thread-a:native:turn:with:colons:before"
    );
    let records = CodexRollout
        .read_turn_ranges(TurnTimelineReadRequest {
            source,
            ranges: vec![TurnTimelineRange {
                turn_id: "removed".into(),
                is_first_session_turn: false,
                head_cursor: head,
                tail_cursor: None,
            }],
        })
        .unwrap();
    assert!(records.is_empty());
}

#[test]
fn native_boundary_remains_valid_when_file_content_arrives_later() {
    let (root, source) = fixture(&[]);
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&source.path)
        .unwrap();
    writeln!(file, "{}", context("delayed")).unwrap();
    let capture = || {
        CodexRollout.capture_boundary(TimelineBoundaryCaptureRequest {
            source: source.clone(),
            kind: TimelineBoundaryCaptureKind::Tail,
            native_entry_anchor: Some("delayed".into()),
            allow_missing_native_entry_anchor: false,
        })
    };
    let tail = capture().unwrap().cursor;
    writeln!(
        file,
        "{}",
        item(json!({"type":"message","role":"assistant","content":[{"text":"late final answer"}]}))
    )
    .unwrap();
    assert_eq!(capture().unwrap().cursor, tail);
    finish(&source, "delayed");
    assert_eq!(
        read(source, "delayed")[0].item.content_preview,
        "late final answer"
    );
    drop(root);
}

#[test]
fn rejects_a_source_from_another_bound_thread() {
    let (_root, source) = fixture(&[]);
    let error = CodexRollout
        .resolve(&AgentBindingResolveRequest {
            id: source.id,
            session_id: "session".into(),
            client_type: "codex".into(),
            client_session_key: "other-thread".into(),
            client_session_file: Some(source.path),
        })
        .unwrap_err();
    assert!(matches!(
        error,
        pontia_core::Error::Conflict {
            code: "timeline_source_identity_mismatch",
            ..
        }
    ));
}

fn session_selection(source: &ResolvedAgentBinding, selected: &[&str]) -> SessionTimelineSelection {
    SessionTimelineSelection {
        turns: ["a", "b"]
            .into_iter()
            .map(|native| {
                let capture = |kind| {
                    CodexRollout
                        .capture_boundary(TimelineBoundaryCaptureRequest {
                            source: source.clone(),
                            kind,
                            native_entry_anchor: Some(native.into()),
                            allow_missing_native_entry_anchor: false,
                        })
                        .unwrap()
                        .cursor
                };
                SessionTimelineTurn {
                    turn_id: format!("pontia-{native}"),
                    head_cursor: Some(capture(TimelineBoundaryCaptureKind::Head)),
                    tail_cursor: Some(capture(TimelineBoundaryCaptureKind::Tail)),
                }
            })
            .collect(),
        selected_turn_ids: selected
            .iter()
            .map(|turn| format!("pontia-{turn}"))
            .collect(),
    }
}

#[test]
fn session_history_keeps_compactions_in_native_order_and_assigns_gap_pages_without_summaries() {
    let completed =
        |turn| json!({"type":"event_msg","payload":{"type":"task_complete","turn_id":turn}});
    let compacted = || json!({"type":"compacted","payload":{"message":"native private summary","replacement_history":[]}});
    let confirmation = || json!({"type":"event_msg","payload":{"type":"context_compacted"}});
    let (_root, source) = fixture(&[
        context("a"),
        item(json!({"type":"message","role":"user","content":[{"text":"before"}]})),
        completed("a"),
        compacted(),
        confirmation(),
        json!({"type":"event_msg","payload":{"type":"task_started","turn_id":"standalone-compact"}}),
        compacted(),
        confirmation(),
        completed("standalone-compact"),
        context("b"),
        item(json!({"type":"message","role":"user","content":[{"text":"after"}]})),
        compacted(),
        confirmation(),
        compacted(),
        confirmation(),
        item(json!({"type":"message","role":"assistant","content":[{"text":"reply"}]})),
        completed("b"),
        compacted(),
        confirmation(),
    ]);
    let all = CodexRollout
        .read_session_timeline(SessionTimelineReadRequest {
            source: source.clone(),
            selection: session_selection(&source, &["a", "b"]),
        })
        .unwrap();
    let kinds: Vec<_> = all
        .iter()
        .map(|entry| (entry.item.kind.as_str(), entry.turn_id.as_deref()))
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("user", Some("pontia-a")),
            ("context_compaction", None),
            ("context_compaction", None),
            ("user", Some("pontia-b")),
            ("context_compaction", Some("pontia-b")),
            ("context_compaction", Some("pontia-b")),
            ("assistant", Some("pontia-b")),
            ("context_compaction", None),
        ]
    );
    assert!(
        all.iter()
            .filter(|entry| entry.item.kind == "context_compaction")
            .all(|entry| entry.item.content_preview.is_empty())
    );
    let first = CodexRollout
        .read_session_timeline(SessionTimelineReadRequest {
            source: source.clone(),
            selection: session_selection(&source, &["a"]),
        })
        .unwrap();
    assert_eq!(first.len(), 1);
    let next = CodexRollout
        .read_session_timeline(SessionTimelineReadRequest {
            source: source.clone(),
            selection: session_selection(&source, &["b"]),
        })
        .unwrap();
    assert_eq!(next.len(), 7);
    assert_eq!(next[0].turn_id, None);
    assert_eq!(next[1].turn_id, None);
    assert!(
        std::fs::read_to_string(&source.path)
            .unwrap()
            .contains("before")
    );
}

#[test]
fn session_without_turns_recovers_markers_offline_and_never_treats_failed_starts_as_checkpoints() {
    let (_root, source) = fixture(&[
        json!({"type":"compacted","payload":{"message":"unexposed summary"}}),
        json!({"type":"event_msg","payload":{"type":"context_compacted"}}),
        json!({"type":"event_msg","payload":{"type":"context_compacted"}}),
        json!({"type":"event_msg","payload":{"type":"item_started","turn_id":"failed","item":{"type":"ContextCompaction","id":"failed-item"}}}),
        json!({"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"failed"}}),
    ]);
    let items = CodexRollout
        .read_session_timeline(SessionTimelineReadRequest {
            source,
            selection: SessionTimelineSelection {
                turns: vec![],
                selected_turn_ids: vec![],
            },
        })
        .unwrap();
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .all(|entry| entry.item.kind == "context_compaction"
                && entry.turn_id.is_none()
                && entry.item.content_preview.is_empty())
    );
}

#[test]
fn rollout_normalizes_native_tools_and_retains_order_and_failure_output() {
    for file_kind in ["FileChange", "patch_apply_end"] {
        let patch = json!({"type":file_kind,"id":"patch","call_id":"patch","status":"failed","stderr":"permission denied","changes":{
            "a.txt":{"type":"add","content":"new"},
            "b.txt":{"type":"update","unified_diff":"-old\n+new","move_path":"c.txt"},
            "d.txt":{"type":"delete","content":"removed"}
        }});
        let patch_record = if file_kind == "FileChange" {
            json!({"type":"event_msg","payload":{"type":"item_completed","item":patch}})
        } else {
            let mut patch = patch;
            patch.as_object_mut().unwrap().remove("id");
            json!({"type":"event_msg","payload":patch})
        };
        let (_root, source) = fixture(&[
            context("a"),
            item(
                json!({"type":"function_call","name":"exec_command","call_id":"direct","arguments":"{\"cmd\":\"pwd\"}"}),
            ),
            item(json!({"type":"function_call_output","call_id":"direct","output":"/workspace"})),
            json!({"type":"event_msg","payload":{"type":"item_completed","item":{
                "type":"CommandExecution","id":"nested","command":["/bin/bash","-lc","printf 'hello world'"],
                "status":"completed","exit_code":1,"aggregated_output":"failed once","stdout":"failed once","stderr":""
            }}}),
            patch_record,
        ]);
        let items = CodexRollout
            .read_session_timeline(SessionTimelineReadRequest {
                selection: SessionTimelineSelection {
                    turns: vec![SessionTimelineTurn {
                        turn_id: "a".into(),
                        head_cursor: Some(
                            CodexRollout
                                .capture_boundary(TimelineBoundaryCaptureRequest {
                                    source: source.clone(),
                                    kind: TimelineBoundaryCaptureKind::Head,
                                    native_entry_anchor: Some("a".into()),
                                    allow_missing_native_entry_anchor: false,
                                })
                                .unwrap()
                                .cursor,
                        ),
                        tail_cursor: None,
                    }],
                    selected_turn_ids: vec!["a".into()],
                },
                source,
            })
            .unwrap();
        assert_eq!(
            items
                .iter()
                .map(|entry| (entry.item.kind.as_str(), entry.item.call_id.as_deref()))
                .collect::<Vec<_>>(),
            vec![
                ("tool_call", Some("direct")),
                ("tool_result", Some("direct")),
                ("tool_call", Some("nested")),
                ("tool_result", Some("nested")),
                ("tool_call", Some("patch")),
                ("tool_result", Some("patch")),
            ]
        );
        assert_eq!(
            serde_json::to_value(&items[0].item.managed_tool_use).unwrap(),
            json!({"tool_name":"exec_command","input":{"type":"bash","command":"pwd"}})
        );
        assert_eq!(
            serde_json::to_value(&items[2].item.managed_tool_use).unwrap(),
            json!({"tool_name":"CommandExecution","input":{"type":"bash","command":"printf 'hello world'"}})
        );
        assert_eq!(items[3].item.content_preview, "failed once");
        assert_eq!(items[3].item.status.as_deref(), Some("error"));
        assert_eq!(
            serde_json::to_value(&items[4].item.managed_tool_use).unwrap(),
            json!({"tool_name":file_kind,"input":{"type":"file_changes","changes":[
                {"path":"a.txt","operation":"add","diff":"new"},
                {"path":"b.txt","operation":"update","move_path":"c.txt","diff":"-old\n+new"},
                {"path":"d.txt","operation":"delete","diff":"removed"}
            ]}})
        );
        assert_eq!(items[5].item.content_preview, "permission denied");
        assert_eq!(items[5].item.status.as_deref(), Some("error"));
    }
}

#[test]
fn shell_calls_normalize_custom_inputs_and_preserve_shell_argument_boundaries() {
    let (_root, source) = fixture(&[
        context("a"),
        item(json!({"type":"custom_tool_call","name":"exec","input":{"cmd":"pwd"}})),
        item(
            json!({"type":"custom_tool_call","name":"shell_command","input":r"/usr/bin/zsh -c 'printf '\''hello'\'''"}),
        ),
        item(
            json!({"type":"function_call","name":"shell","arguments":{"command":["bash","-c","echo $1","_","hello world"]}}),
        ),
        item(json!({"type":"custom_tool_call","name":"command","input":"sh -c 'pwd' && 'ls'"})),
        item(
            json!({"type":"local_shell_call","action":{"type":"exec","command":["sh","-c","ls"]}}),
        ),
        item(
            json!({"type":"custom_tool_call","name":"exec","input":"text(await tools.apply_patch(patch))"}),
        ),
    ]);
    let items = read(source, "a");
    let commands = items
        .iter()
        .map(|entry| {
            entry
                .item
                .managed_tool_use
                .as_ref()
                .map(|tool| match &tool.input {
                    ManagedToolUseInput::Bash { command, .. } => command.as_str(),
                    _ => panic!("expected a shell command"),
                })
        })
        .collect::<Vec<_>>();
    assert_eq!(
        commands,
        [
            Some("pwd"),
            Some("printf 'hello'"),
            Some("bash -c 'echo $1' _ 'hello world'"),
            Some("sh -c 'pwd' && 'ls'"),
            Some("ls"),
            None
        ]
    );
}

#[test]
fn extracts_native_mcp_and_web_search_invocations_from_rollout() {
    let (_root, source) = fixture(&[
        context("a"),
        json!({"type":"event_msg","payload":{"type":"item_completed","item":{
            "type":"McpToolCall","id":"lookup","server":"docs","tool":"lookup","arguments":{"q":"rust"},
            "result":{"content":[{"type":"text","text":"found"}]}}}}),
        item(
            json!({"type":"web_search_call","id":"open","action":{"type":"open_page","url":"https://example.com"}}),
        ),
        item(
            json!({"type":"web_search_call","id":"query","action":{"type":"search","queries":["rust","cargo"]},"results":["found"]}),
        ),
    ]);
    let items = read(source, "a");
    let [call, result, search, search_result, query, query_result] = items.as_slice() else {
        panic!("expected three tool pairs")
    };
    assert_eq!(call.item.title.as_deref(), Some("docs/lookup"));
    assert_eq!(call.item.content_preview, r#"{"q":"rust"}"#);
    assert_eq!(result.item.content_preview, "found");
    assert_eq!(search.item.title.as_deref(), Some("webSearch"));
    assert_eq!(
        serde_json::from_str::<Value>(&search.item.content_preview).unwrap(),
        json!({"action":{"type":"openPage","url":"https://example.com"}})
    );
    assert!(search.item.managed_tool_use.is_none());
    assert_eq!(search_result.item.call_id.as_deref(), Some("open"));
    assert!(search_result.item.content_preview.is_empty());
    assert_eq!(
        serde_json::to_value(&query.item.managed_tool_use).unwrap()["input"],
        json!({"type":"web_search","query":"rust\ncargo"})
    );
    assert_eq!(query_result.item.content_preview, "found");
}
