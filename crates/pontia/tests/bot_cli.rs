use axum::{Json, Router, routing::post};
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

#[cfg(unix)]
use std::{
    fs::File,
    os::fd::{FromRawFd, OwnedFd},
    time::{Duration, Instant},
};

struct Fixture {
    addr: std::net::SocketAddr,
    root: tempfile::TempDir,
    requests: tokio::sync::mpsc::UnboundedReceiver<Value>,
    server: tokio::task::JoinHandle<()>,
}

impl Fixture {
    async fn new(endpoint: &str, data: Value) -> Self {
        let root = tempfile::tempdir().unwrap();
        let (sender, requests) = tokio::sync::mpsc::unbounded_channel();
        let app = Router::new().route(
            &format!("/local/bot/{endpoint}"),
            post(
                move |headers: axum::http::HeaderMap, Json(request): Json<Value>| {
                    let sender = sender.clone();
                    let data = data.clone();
                    async move {
                        assert_eq!(headers["authorization"], "Bearer fixture-token");
                        sender.send(request).unwrap();
                        Json(json!({"data": data, "error": null, "meta": {}}))
                    }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            addr,
            root,
            requests,
            server,
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pontia"));
        command
            .arg("bot")
            .args(args)
            .env("PONTIA_BOT_API_ADDR", self.addr.to_string())
            .env("PONTIA_HOME", self.root.path())
            .env("PONTIA_SESSION_TOKEN", "fixture-token")
            .env("PONTIA_SESSION_ID", "caller-session");
        command
    }

    async fn cli(&self, args: &[&str]) -> Output {
        let mut command = self.command(args);
        tokio::task::spawn_blocking(move || command.output().unwrap())
            .await
            .unwrap()
    }

    async fn cli_with_stdin(&self, args: &[&str], input: &str) -> Output {
        let mut command = self.command(args);
        let input = input.as_bytes().to_vec();
        tokio::task::spawn_blocking(move || {
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(&input).unwrap();
            child.wait_with_output().unwrap()
        })
        .await
        .unwrap()
    }

    #[cfg(unix)]
    async fn cli_with_terminal_stdin(&self, args: &[&str]) -> Output {
        let mut command = self.command(args);
        tokio::task::spawn_blocking(move || {
            let mut master = -1;
            let mut slave = -1;
            let result = unsafe {
                libc::openpty(
                    &mut master,
                    &mut slave,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                )
            };
            assert_eq!(result, 0, "failed to open a pseudoterminal");
            let master = unsafe { OwnedFd::from_raw_fd(master) };
            let slave = File::from(unsafe { OwnedFd::from_raw_fd(slave) });
            let mut child = command
                .stdin(Stdio::from(slave))
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if child.try_wait().unwrap().is_some() {
                    drop(master);
                    return child.wait_with_output().unwrap();
                }
                if Instant::now() >= deadline {
                    child.kill().unwrap();
                    drop(master);
                    child.wait().unwrap();
                    panic!("CLI blocked while reading from a terminal");
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        })
        .await
        .unwrap()
    }

    async fn continue_page(&self, output: &Output) -> Output {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout.clone()).unwrap();
        let command = text
            .lines()
            .find_map(|line| {
                line.strip_prefix("Next page: ")
                    .or_else(|| line.strip_prefix("Next chunk: "))
                    .or_else(|| line.starts_with("pontia bot ").then_some(line))
            })
            .unwrap()
            .to_owned();
        let addr = self.addr.to_string();
        let root = self.root.path().to_path_buf();
        tokio::task::spawn_blocking(move || {
            Command::new("bash")
                .args(["-c", &command])
                .current_dir(&root)
                .env(
                    "PATH",
                    format!(
                        "{}:/usr/bin:/bin",
                        std::path::Path::new(env!("CARGO_BIN_EXE_pontia"))
                            .parent()
                            .unwrap()
                            .display()
                    ),
                )
                .env("PONTIA_BOT_API_ADDR", addr)
                .env("PONTIA_HOME", &root)
                .env("PONTIA_SESSION_TOKEN", "fixture-token")
                .env("PONTIA_SESSION_ID", "caller-session")
                .output()
                .unwrap()
        })
        .await
        .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

#[tokio::test]
async fn session_pages_preserve_filters_budget_and_opaque_anchors_in_text_and_json() {
    let next = json!({
        "session_id": "target-session", "after": "v1:opaque",
        "max_bytes": 24576, "limit": 1,
        "categories": ["tool_call", "tool_result"]
    });
    let data = json!({"session_id":"target-session", "items":[], "has_more":true, "next":next});
    let mut f = Fixture::new("session-messages", data.clone()).await;
    let args = [
        "session-messages",
        "--session-id",
        "target-session",
        "--after",
        "v1:start",
        "--limit",
        "1",
        "--category",
        "tool_call",
        "--category",
        "tool_result",
    ];
    let first = f.cli(&args).await;
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let request = f.requests.try_recv().unwrap();
    assert_eq!(request["session_id"], "caller-session");
    assert_eq!(request["input"]["session_id"], "target-session");
    assert_eq!(
        request["input"]["categories"],
        json!(["tool_call", "tool_result"])
    );
    assert_eq!(request["input"]["after"], "v1:start");
    assert_eq!(request["input"]["limit"], 1);
    let second = f.continue_page(&first).await;
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(f.requests.try_recv().unwrap()["input"], next);
    let mut args = args.to_vec();
    args.push("--json");
    let structured = f.cli(&args).await;
    assert!(structured.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&structured.stdout).unwrap(),
        data
    );
}

#[tokio::test]
async fn session_text_retains_message_content_and_citation_ids() {
    let data = json!({"session_id":"target", "items":[{
        "turn_id":"turn-42", "item_id":"native:item:23", "role":"assistant",
        "kind":"message", "content_preview":"第一行\n第二行 'quoted'"
    }], "has_more":false, "next":null});
    let mut f = Fixture::new("session-messages", data).await;
    let output = f.cli(&["session-messages", "--session-id", "target"]).await;
    assert!(output.status.success());
    assert!(serde_json::from_slice::<Value>(&output.stdout).is_err());
    let text = String::from_utf8(output.stdout).unwrap();
    for value in [
        "target",
        "turn-42",
        "native:item:23",
        "第一行",
        "第二行 'quoted'",
    ] {
        assert!(text.contains(value));
    }
    let request = f.requests.try_recv().unwrap();
    assert_eq!(
        request["input"]["categories"],
        json!(["user", "assistant", "other"])
    );
    assert_eq!(request["input"]["max_bytes"], 24576);
    assert_eq!(request["input"]["limit"], 5);
}

#[tokio::test]
async fn memory_search_continues_only_the_chat_page() {
    let data = json!({
        "memory":{"results":[],"has_more":false},
        "chat":{"messages": [{
            "bot_id": "b", "bot_name": "Beta",
            "message_id": "message-2", "created_at": "2026-11-20T00:00:02Z",
            "sender": "bot", "content": "deployment failed"
        }], "next_before": "message-2"}
    });
    let mut f = Fixture::new("memory", data).await;
    let first = f
        .cli(&[
            "memory",
            "search",
            "--query",
            "deployment",
            "--bot-id",
            "b",
            "--type",
            "file",
            "--limit",
            "1",
        ])
        .await;
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let output = String::from_utf8_lossy(&first.stdout);
    for field in [
        "memory:",
        "chat:",
        "bot id: b",
        "bot name: Beta",
        "message id: message-2",
    ] {
        assert!(output.contains(field), "{output}");
    }
    let mut expected = json!({"action":"search","input":{"query":"deployment","bot_id":"b","scope":"all","before":null,"workspace_id":null,"type":"file","limit":1}});
    assert_eq!(f.requests.try_recv().unwrap()["command"], expected);
    let second = f.continue_page(&first).await;
    assert!(second.status.success());
    expected["input"]["scope"] = json!("chat");
    expected["input"]["before"] = json!("message-2");
    assert_eq!(f.requests.try_recv().unwrap()["command"], expected);
}

#[tokio::test]
async fn chat_history_reads_main_pages_and_single_messages() {
    let mut f = Fixture::new("chat-history", json!({"messages":[],"next_before":"m2"})).await;
    let search = f
        .cli(&[
            "chat-history",
            "search",
            "--query",
            "deploy",
            "--bot-id",
            "b",
        ])
        .await;
    assert!(
        search.status.success(),
        "{}",
        String::from_utf8_lossy(&search.stderr)
    );
    let mut expected =
        json!({"action":"search","bot_id":"b","query":"deploy","limit":10,"before":null});
    assert_eq!(f.requests.try_recv().unwrap()["input"], expected);
    assert!(f.continue_page(&search).await.status.success());
    expected["before"] = json!("m2");
    assert_eq!(f.requests.try_recv().unwrap()["input"], expected);
    let first = f.cli(&["chat-history", "--limit", "2"]).await;
    assert!(first.status.success());
    assert_eq!(
        f.requests.try_recv().unwrap()["input"],
        json!({"action":"main","before":null,"limit":2})
    );
    let second = f.continue_page(&first).await;
    assert!(second.status.success());
    assert_eq!(
        f.requests.try_recv().unwrap()["input"],
        json!({"action":"main","before":"m2","limit":2})
    );
    assert!(
        f.cli(&["chat-history", "--message-id", "m1"])
            .await
            .status
            .success()
    );
    assert_eq!(
        f.requests.try_recv().unwrap()["input"],
        json!({"action":"context","message_id":"m1","radius":0})
    );
}

#[tokio::test]
async fn neighbor_continuation_preserves_origin_workspace_and_page_size() {
    let mut f = Fixture::new(
        "memory",
        json!({"memories":[], "next_cursor":"memory ' $(touch injected)"}),
    )
    .await;
    let first = f
        .cli(&[
            "memory",
            "neighbors",
            "--id",
            "origin",
            "--workspace-id",
            "project",
            "--limit",
            "2",
        ])
        .await;
    f.requests.try_recv().unwrap();
    let second = f.continue_page(&first).await;
    assert!(second.status.success());
    assert_eq!(
        f.requests.try_recv().unwrap()["command"],
        json!({
            "action":"neighbors", "input":{
                "id":"origin", "workspace_id":"project", "limit":2, "after":"memory ' $(touch injected)"
            }
        })
    );
    assert!(!f.root.path().join("injected").exists());
}

#[tokio::test]
async fn named_arguments_reject_incomplete_or_invalid_operations_before_sending_requests() {
    let mut f = Fixture::new("{endpoint}", json!({})).await;
    for args in [
        vec![
            "helper",
            "create",
            "--title",
            "Task",
            "--description",
            "task",
            "--message",
            "start",
        ],
        vec![
            "helper",
            "create",
            "--title",
            "Task",
            "--description",
            "task",
            "--message",
            "start",
            "--workspace-id",
            "project",
            "--temporary",
            "task",
        ],
        vec!["workspace", "describe", "--workspace-id", "project"],
        vec![
            "workspace",
            "describe",
            "--workspace-id",
            "project",
            "--description",
            "x",
            "--clear-description",
        ],
        vec!["memory", "create", "--kind", "invalid", "--content", "x"],
        vec!["helper", "retrieve", "--message", "question"],
        vec!["helper", "compact"],
        vec!["memory", "retrieve"],
        vec!["memory", "search"],
        vec!["memory", "search", "--query", "x", "--scope", "unknown"],
        vec!["memory", "search", "--query", "rust", "--query", "go"],
        vec!["memory", "archive", "--id", "x"],
        vec!["memory", "archive", "--id", "x", "--archived", "maybe"],
        vec!["session-messages", "--session-id", "target", "--limit", "0"],
        vec![
            "session-messages",
            "--session-id",
            "target",
            "--category",
            "invalid",
        ],
    ] {
        let output = f.cli(&args).await;
        assert!(!output.status.success(), "accepted {args:?}");
        assert!(output.stdout.is_empty());
    }
    assert!(f.requests.try_recv().is_err());
}

#[tokio::test]
async fn helper_commands_preserve_target_source_and_message_arguments() {
    let mut f = Fixture::new("helper", json!({"delivery":{"status":"accepted"}})).await;
    for action in ["create", "send", "reply", "list", "compact", "close"] {
        let mut args = vec!["helper", action, "--json"];
        if matches!(action, "send" | "compact" | "close") {
            args.extend(["--session-id", "helper-session"]);
        }
        if matches!(action, "create" | "send" | "reply") {
            args.extend(["--message", "new\nrequirements"]);
        }
        if action == "create" {
            args.extend(["--workspace-id", "project"]);
            args.extend(["--description", "Task", "--profile-id", "pi"]);
            args.extend(["--title", "核对文件下载"]);
        }
        let output = f.cli(&args).await;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let request = f.requests.recv().await.unwrap();
        assert_eq!(request["session_id"], "caller-session");
        assert_eq!(request["command"]["action"], action);
        if matches!(action, "send" | "compact" | "close") {
            assert_eq!(request["command"]["input"]["session_id"], "helper-session");
        }
        if matches!(action, "create" | "send" | "reply") {
            assert_eq!(request["command"]["input"]["message"], "new\nrequirements");
        }
        if action == "create" {
            assert_eq!(request["command"]["input"]["workspace_id"], "project");
            assert_eq!(request["command"]["input"]["profile_id"], "pi");
            assert_eq!(request["command"]["input"]["title"], "核对文件下载");
        }
    }
}

#[tokio::test]
async fn memory_retrieve_starts_a_helper_with_the_requested_scope() {
    let launch = json!({"session_id":"retrieval-session", "delivery":{"status":"accepted"}});
    let mut f = Fixture::new("helper", launch.clone()).await;
    let output = f
        .cli(&[
            "memory",
            "retrieve",
            "--message",
            "Explain the release decision",
            "--workspace-id",
            "project",
            "--json",
        ])
        .await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        launch
    );
    assert_eq!(
        f.requests.try_recv().unwrap(),
        json!({
            "session_id":"caller-session",
            "command":{"action":"retrieve", "input":{
                "message":"Explain the release decision", "workspace_id":"project"
            }}
        })
    );
}

#[tokio::test]
async fn temporary_helper_sends_the_task_directory_name_as_the_location() {
    let mut f = Fixture::new("helper", json!({"delivery":{"status":"accepted"}})).await;
    let name = "2026-11-20_汇率查询";
    let output = f
        .cli(&[
            "helper",
            "create",
            "--title",
            "Checking exchange rates",
            "--temporary",
            name,
            "--profile-id",
            "pi",
            "--description",
            name,
            "--message",
            "Find the exchange rate",
        ])
        .await;
    assert!(output.status.success());
    assert_eq!(
        f.requests.try_recv().unwrap()["command"]["input"],
        json!({
            "temporary":name, "description":name, "message":"Find the exchange rate",
            "profile_id":"pi", "title":"Checking exchange rates"
        })
    );
}

const HELPER_MESSAGE_COMMANDS: &[&[&str]] = &[
    &[
        "helper",
        "create",
        "--temporary",
        "task",
        "--profile-id",
        "pi",
        "--title",
        "Task",
        "--description",
        "Review",
    ],
    &["helper", "send", "--session-id", "helper"],
    &["helper", "reply"],
];

#[tokio::test]
async fn helper_message_comes_from_stdin_unless_supplied_inline() {
    let mut f = Fixture::new("helper", json!({})).await;
    let piped = "  First line\n'single' \"double\" `code` $var and $(literal)\n";
    for &command in HELPER_MESSAGE_COMMANDS {
        for inline in [None, Some("--literal")] {
            let mut args = command.to_vec();
            if let Some(text) = inline {
                args.extend(["--message", text]);
            }
            let output = f.cli_with_stdin(&args, piped).await;
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                f.requests.try_recv().unwrap()["command"]["input"]["message"],
                inline.unwrap_or(piped)
            );
        }
    }
}

#[tokio::test]
async fn helper_commands_reject_empty_stdin() {
    let mut f = Fixture::new("helper", json!({})).await;
    for &command in HELPER_MESSAGE_COMMANDS {
        for input in ["", " \n\t"] {
            let output = f.cli_with_stdin(command, input).await;
            assert!(!output.status.success());
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains("Message from stdin must not be empty")
            );
            assert!(f.requests.try_recv().is_err());
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn helper_commands_reject_terminal_stdin_without_reading() {
    let mut f = Fixture::new("helper", json!({})).await;
    for &command in HELPER_MESSAGE_COMMANDS {
        let output = f.cli_with_terminal_stdin(command).await;
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("Provide --message or pipe a message through stdin")
        );
        assert!(f.requests.try_recv().is_err());
    }
}

#[tokio::test]
async fn helper_create_requires_a_profile_before_contacting_the_service() {
    let mut f = Fixture::new("helper", json!({})).await;
    let output = f
        .cli(&[
            "helper",
            "create",
            "--temporary",
            "task",
            "--title",
            "Task",
            "--description",
            "Task",
            "--message",
            "Start",
        ])
        .await;
    assert!(!output.status.success());
    assert!(f.requests.try_recv().is_err());
}

#[tokio::test]
async fn helper_check_continuation_preserves_the_native_history_query() {
    let next = json!({"session_id":"helper", "before":"v1:next", "max_bytes":24576, "limit":1, "categories":["assistant"]});
    let mut f = Fixture::new(
        "helper",
        json!({"session":{"state":"busy"},"messages":{"next":next}}),
    )
    .await;
    let output = f.cli(&["helper", "check", "--session-id", "helper"]).await;
    let request = f.requests.recv().await.unwrap();
    assert_eq!(request["command"]["input"]["limit"], 5);
    let continuation = f.continue_page(&output).await;
    assert!(continuation.status.success());
    let request = f.requests.recv().await.unwrap();
    assert_eq!(request["command"]["action"], "check");
    assert_eq!(request["command"]["input"], next);
}

#[tokio::test]
async fn helper_create_rejects_removed_profile_version_argument() {
    let mut f = Fixture::new("helper", json!({})).await;
    let output = f
        .cli(&[
            "helper",
            "create",
            "--workspace-id",
            "project",
            "--profile-id",
            "reviewer",
            "--title",
            "Review",
            "--profile-version",
            "1",
            "--description",
            "Review",
            "--message",
            "Review changes",
        ])
        .await;
    assert!(!output.status.success());
    assert!(f.requests.try_recv().is_err());
}

#[tokio::test]
async fn helper_requires_a_title_before_contacting_the_service() {
    let mut f = Fixture::new("helper", json!({})).await;
    let output = f
        .cli(&[
            "helper",
            "create",
            "--temporary",
            "task",
            "--profile-id",
            "pi",
            "--description",
            "Task",
            "--message",
            "Start",
        ])
        .await;
    assert!(!output.status.success());
    assert!(f.requests.try_recv().is_err());
}

#[tokio::test]
async fn send_to_user_rejects_the_removed_working_on_argument() {
    let mut f = Fixture::new("send-to-user", json!({})).await;
    let output = f
        .cli_with_stdin(&["send-to-user", "--working-on", "Task"], "Hello")
        .await;
    assert!(!output.status.success());
    assert!(f.requests.try_recv().is_err());
}

#[tokio::test]
async fn send_to_user_reads_the_complete_message_from_stdin() {
    let mut f = Fixture::new("send-to-user", json!({"sent": true, "message_id": "new"})).await;
    let message = "First `code`\n$(literal command)\n\"double\" and 'single'\nlast line\n";
    let output = f
        .cli_with_stdin(&["send-to-user", "--no-thread"], message)
        .await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        f.requests.recv().await.unwrap()["input"]["message"],
        message
    );
}

#[cfg(unix)]
#[tokio::test]
async fn send_to_user_rejects_terminal_stdin_without_reading() {
    let mut f = Fixture::new("send-to-user", json!({})).await;
    let output = f
        .cli_with_terminal_stdin(&["send-to-user", "--no-thread"])
        .await;
    assert!(!output.status.success());
    assert!(f.requests.try_recv().is_err());
}

#[tokio::test]
async fn send_to_user_rejects_removed_message_source_arguments() {
    for arguments in [
        &["send-to-user", "--message", "inline"][..],
        &["send-to-user", "--message-stdin"][..],
    ] {
        let mut f = Fixture::new("send-to-user", json!({})).await;
        let output = f.cli_with_stdin(arguments, "stdin message").await;
        assert!(!output.status.success(), "accepted {arguments:?}");
        assert!(f.requests.try_recv().is_err());
    }
}

#[tokio::test]
async fn send_to_user_rejects_empty_stdin() {
    let mut f = Fixture::new("send-to-user", json!({})).await;
    let output = f
        .cli_with_stdin(&["send-to-user", "--no-thread"], "\n  \t")
        .await;
    assert!(!output.status.success());
    assert!(f.requests.try_recv().is_err());
}

#[tokio::test]
async fn todo_commands_target_an_existing_message_in_the_callers_session() {
    let mut f = Fixture::new("todo", json!({"changed":true})).await;
    for action in ["mark", "resolve"] {
        assert!(
            f.cli(&["todo", action, "--message-id", "m"])
                .await
                .status
                .success()
        );
        assert_eq!(
            f.requests.recv().await.unwrap(),
            json!({
                "session_id":"caller-session", "command":{"action":action,"input":{"message_id":"m"}}
            })
        );
    }
}

#[tokio::test]
async fn send_to_user_forwards_thread_and_repeated_attachments_and_todos() {
    let mut f = Fixture::new("send-to-user", json!({"sent":true})).await;
    let output = f
        .cli_with_stdin(
            &[
                "send-to-user",
                "--thread",
                A,
                "--attach-user",
                B,
                "--attach-user",
                C,
                "--todo",
                "--resolve-todo",
                B,
                "--resolve-todo",
                C,
            ],
            "Hello",
        )
        .await;
    assert!(output.status.success());
    assert_eq!(
        f.requests.recv().await.unwrap()["input"],
        json!({"message":"Hello","thread":A,"attach_user_messages":[B,C],"todo":true,"resolve_todos":[B,C]})
    );
}

const A: &str = "bmsg_0193a000-0000-7000-8000-000000000001";
const B: &str = "bmsg_0193a000-0000-7000-8000-000000000002";
const C: &str = "bmsg_0193a000-0000-7000-8000-000000000003";

#[tokio::test]
async fn invalid_thread_options_are_rejected_locally() {
    let mut f = Fixture::new("send-to-user", json!({})).await;
    for args in [
        &["send-to-user"][..],
        &["send-to-user", "--thread", A, "--no-thread"],
        &["send-to-user", "--no-thread", "--attach-user", B],
        &["send-to-user", "--no-thread", "--related-to", B],
        &["send-to-user", "--thread", "bthr_invalid"],
        &[
            "send-to-user",
            "--thread",
            A,
            "--attach-user",
            "bthr_invalid",
        ],
        &["thread", "attach", "--thread", A],
        &["thread", "attach", "--thread", A, "--message-id", A],
        &[
            "thread",
            "attach",
            "--thread",
            "bthr_invalid",
            "--message-id",
            A,
        ],
        &["link-message", "--message-id", A, "--related-to", B],
    ] {
        let output = f.cli_with_stdin(args, "hello").await;
        assert!(!output.status.success(), "{args:?}");
        assert!(!String::from_utf8_lossy(&output.stderr).contains("bthr_"));
        assert!(f.requests.try_recv().is_err());
    }
}

#[tokio::test]
async fn thread_attach_forwards_all_messages() {
    let mut f = Fixture::new("thread/attach", json!({})).await;
    let output = f
        .cli(&[
            "thread",
            "attach",
            "--thread",
            A,
            "--message-id",
            B,
            "--message-id",
            C,
        ])
        .await;
    assert!(output.status.success());
    assert_eq!(
        f.requests.recv().await.unwrap(),
        json!({"session_id":"caller-session","input":{"thread":A,"message_ids":[B,C]}})
    );
}

#[tokio::test]
async fn update_requires_changes_and_forwards_bot_settings() {
    let mut fixture = Fixture::new("update", json!({"bot":{"name":"Atlas"}})).await;
    let removed = ["set", "description"].join("-");
    for args in [
        &[removed.as_str(), "--description", "old"][..],
        &["update"],
        &["update", "--bot-id", "other", "--name", "Atlas"],
        &["update", "--description", "text", "--clear-description"],
        &[
            "update",
            "--reasoning-effort",
            "low",
            "--clear-reasoning-effort",
        ],
        &["update", "--avatar-color", "unknown"],
        &["update", "--avatar-shape", "unknown"],
    ] {
        let output = fixture.cli(args).await;
        assert_eq!(output.status.code(), Some(2), "{args:?}");
    }
    let output = fixture
        .cli(&[
            "update",
            "--name",
            "Atlas",
            "--description",
            "- Release planning",
            "--client-type",
            "pi",
            "--client-key",
            "default",
            "--model",
            "test",
            "--reasoning-effort",
            "low",
            "--avatar-shape",
            "mochi",
            "--avatar-color",
            "aqua",
        ])
        .await;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fixture.requests.recv().await.unwrap(),
        json!({
            "session_id":"caller-session","input":{"name":"Atlas","description":"- Release planning",
            "clear_description":false,"client_type":"pi","client_key":"default","model":"test",
            "reasoning_effort":"low","clear_reasoning_effort":false,"avatar_shape":"mochi","avatar_color":"aqua"}
        })
    );
    let output = fixture
        .cli(&["update", "--clear-description", "--clear-reasoning-effort"])
        .await;
    assert!(output.status.success());
    let request = fixture.requests.recv().await.unwrap();
    assert_eq!(request["input"]["clear_description"], true);
    assert_eq!(request["input"]["clear_reasoning_effort"], true);
}

#[tokio::test]
async fn create_bot_sends_configuration_and_prints_the_new_bot() {
    let data = json!({"bot":{"bot_id":"new-bot"}});
    let mut fixture = Fixture::new("create", data.clone()).await;
    let result = fixture
        .cli(&[
            "create",
            "--name",
            "Atlas",
            "--client-type",
            "pi",
            "--model",
            "test",
            "--json",
        ])
        .await;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&result.stdout).unwrap(),
        data
    );
    assert_eq!(
        fixture.requests.try_recv().unwrap(),
        json!({"session_id":"caller-session",
        "input":{"name":"Atlas","description":null,"client_type":"pi","client_key":"default","model":"test","reasoning_effort":null,"locale":"en"}})
    );
}

#[tokio::test]
async fn peer_list_and_send_accept_flags_or_multiline_stdin() {
    let mut list = Fixture::new("peer/list", json!({"bots":[]})).await;
    assert!(list.cli(&["peer", "list"]).await.status.success());
    assert_eq!(
        list.requests.try_recv().unwrap()["session_id"],
        "caller-session"
    );
    let mut send = Fixture::new("peer/send", json!({"id":"bpmsg_1"})).await;
    assert!(
        !send
            .cli(&["peer", "send", "--message", "missing target"])
            .await
            .status
            .success()
    );
    assert!(
        send.cli(&["peer", "send", "--bot-id", "b", "--message", "hello"])
            .await
            .status
            .success()
    );
    assert_eq!(
        send.requests.try_recv().unwrap()["input"],
        json!({"to_bot_id":"b","reply_to_id":null,"message":"hello"})
    );
    let literal = "answer\n`code` and $HOME\n";
    assert!(
        send.cli_with_stdin(&["peer", "send", "--reply-to", "bpmsg_1"], literal)
            .await
            .status
            .success()
    );
    assert_eq!(
        send.requests.try_recv().unwrap()["input"],
        json!({"to_bot_id":null,"reply_to_id":"bpmsg_1","message":literal})
    );
}

#[tokio::test]
async fn topic_commands_route_one_destination_and_preserve_stdin_and_reply() {
    let mut fixture = Fixture::new("topic/send", json!({"id":"msg"})).await;
    for args in [
        vec!["topic", "send"],
        vec!["topic", "send", "--topic-id", "t", "--to-main"],
    ] {
        assert!(!fixture.cli(&args).await.status.success());
    }
    for (flags, message, target, main) in [
        (
            vec!["--topic-id", "t", "--message", "instruction"],
            "instruction",
            Some("t"),
            false,
        ),
        (
            vec!["--to-main", "--reply-to", "msg"],
            "first\nsecond",
            None,
            true,
        ),
    ] {
        let args: Vec<_> = ["topic", "send"].into_iter().chain(flags).collect();
        assert!(
            fixture
                .cli_with_stdin(&args, message)
                .await
                .status
                .success()
        );
        assert_eq!(
            fixture.requests.try_recv().unwrap()["input"],
            json!({
                "topic_id": target,"to_main": main,"message":message,"reply_to_id":main.then_some("msg")
            })
        );
    }
    let mut command = fixture.command(&["topic", "send", "--topic-id", "other", "--message", "x"]);
    command.env("PONTIA_BOT_TOPIC_ID", "t");
    assert!(
        tokio::task::spawn_blocking(move || command.output().unwrap())
            .await
            .unwrap()
            .status
            .success()
    );
    assert_eq!(
        fixture.requests.try_recv().unwrap()["input"]["topic_id"],
        "other"
    );

    let mut history = Fixture::new("chat-history", json!({})).await;
    assert!(
        history
            .cli(&[
                "chat-history",
                "--topic-id",
                "t",
                "--before",
                "cursor",
                "--limit",
                "3"
            ])
            .await
            .status
            .success()
    );
    assert_eq!(
        history.requests.try_recv().unwrap()["input"],
        json!({"action":"topic","topic_id":"t","before":"cursor","limit":3})
    );
}

#[tokio::test]
async fn topic_management_serializes_changes_and_continues_filtered_pages() {
    let mut create = Fixture::new("topic/create", json!({"topic":{"id":"t"}})).await;
    let result = create
        .cli(&[
            "topic",
            "create",
            "--title",
            "Review",
            "--root-message-id",
            "m",
            "--include-context",
            "--json",
        ])
        .await;
    assert!(result.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&result.stdout).unwrap()["topic"]["id"],
        "t"
    );
    assert_eq!(
        create.requests.try_recv().unwrap()["input"],
        json!({"title":"Review","root_message_id":"m","include_context":true})
    );

    let mut update = Fixture::new("topic/update", json!({})).await;
    for flags in [
        vec![],
        vec!["--status", "todo"],
        vec!["--pinned", "sometimes"],
    ] {
        let args: Vec<_> = ["topic", "update", "--topic-id", "t"]
            .into_iter()
            .chain(flags)
            .collect();
        assert!(!update.cli(&args).await.status.success());
    }
    assert!(
        update
            .cli(&[
                "topic",
                "update",
                "--topic-id",
                "t",
                "--title",
                "Renamed",
                "--status",
                "open",
                "--pinned",
                "false"
            ])
            .await
            .status
            .success()
    );
    assert_eq!(
        update.requests.try_recv().unwrap()["input"],
        json!({"topic_id":"t","title":"Renamed","status":"open","pinned":false})
    );

    let mut scoped = update.command(&["topic", "update", "--topic-id", "t", "--pinned", "true"]);
    scoped.env("PONTIA_BOT_TOPIC_ID", "t");
    assert!(
        tokio::task::spawn_blocking(move || scoped.status().unwrap())
            .await
            .unwrap()
            .success()
    );
    assert_eq!(update.requests.try_recv().unwrap()["input"]["pinned"], true);

    let cursor = "opaque ' cursor";
    let mut list = Fixture::new("topic/list", json!({"topics":[],"next_before":cursor})).await;
    assert!(list.cli(&["topic", "list"]).await.status.success());
    assert_eq!(
        list.requests.try_recv().unwrap()["input"],
        json!({"all":false,"bot_id":null,"filter":"open","limit":30,"before":null})
    );
    assert!(
        !list
            .cli(&["topic", "list", "--all", "--bot-id", "other"])
            .await
            .status
            .success()
    );
    let mut scoped = list.command(&["topic", "list", "--bot-id", "other"]);
    scoped.env("PONTIA_BOT_TOPIC_ID", "source-topic");
    let scoped = tokio::task::spawn_blocking(move || scoped.output().unwrap())
        .await
        .unwrap();
    assert!(scoped.status.success());
    assert_eq!(
        list.requests.try_recv().unwrap()["input"]["bot_id"],
        "other"
    );
    assert!(list.continue_page(&scoped).await.status.success());
    assert_eq!(
        list.requests.try_recv().unwrap()["input"],
        json!({"all":false,"bot_id":"other","filter":"open","limit":30,"before":cursor})
    );
    let page = list
        .cli(&["topic", "list", "--all", "--filter", "todo", "--limit", "1"])
        .await;
    assert!(page.status.success());
    list.requests.try_recv().unwrap();
    assert!(list.continue_page(&page).await.status.success());
    assert_eq!(
        list.requests.try_recv().unwrap()["input"],
        json!({"all":true,"bot_id":null,"filter":"todo","limit":1,"before":cursor})
    );
}

#[tokio::test]
async fn topic_summary_commands_preserve_reply_and_summary_inputs() {
    let mut set = Fixture::new("topic/set-summary", json!({"updated":true})).await;
    let args = ["topic", "set-summary"];
    assert!(
        set.cli_with_stdin(&args, "等待结果\n")
            .await
            .status
            .success()
    );
    assert_eq!(
        set.requests.try_recv().unwrap()["input"],
        json!({"summary":"等待结果\n"})
    );
    assert!(
        set.cli(&["topic", "set-summary", "--summary", "结果已确认"])
            .await
            .status
            .success()
    );
    assert_eq!(
        set.requests.try_recv().unwrap()["input"],
        json!({"summary":"结果已确认"})
    );
    let mut reply = Fixture::new("send-to-user", json!({"sent":true})).await;
    assert!(
        reply
            .cli_with_stdin(
                &["send-to-user", "--no-thread", "--topic-summary", "已完成"],
                "详细答复"
            )
            .await
            .status
            .success()
    );
    assert_eq!(
        reply.requests.try_recv().unwrap()["input"],
        json!({"message":"详细答复","thread":null,"topic_summary":"已完成"})
    );
}

#[tokio::test]
async fn message_item_continues_utf8_chunks_and_all_includes_tools() {
    let mut f = Fixture::new("session-messages", json!({"content":"雪", "next_offset":3})).await;
    let first = f
        .cli(&[
            "session-messages",
            "item",
            "--session-id",
            "target",
            "--item-id",
            "odd ' id",
            "--max-bytes",
            "4",
        ])
        .await;
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let start = f.requests.recv().await.unwrap();
    assert_eq!(start["input"]["offset"], 0);
    let next = f.continue_page(&first).await;
    assert!(next.status.success());
    let request = f.requests.recv().await.unwrap();
    assert_eq!(request["input"]["offset"], 3);
    assert_eq!(request["input"]["item_id"], "odd ' id");
    let mut f = Fixture::new("session-messages", json!({})).await;
    for flag in ["--all", "--include-tools"] {
        assert!(
            f.cli(&["session-messages", "--session-id", "target", flag])
                .await
                .status
                .success()
        );
        let request = f.requests.recv().await.unwrap();
        assert_eq!(
            request["input"]["categories"],
            json!(["user", "assistant", "other", "tool_call", "tool_result"])
        );
    }
}
