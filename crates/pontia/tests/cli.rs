use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Command, Stdio},
    thread,
};

fn pontia() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pontia"));
    command.env_remove("PONTIA_SESSION_TOKEN");
    command
}

fn temp_dir(_name: &str) -> tempfile::TempDir {
    tempfile::tempdir().expect("create temp dir")
}

fn write_pontia_config(home: &Path, port: u16) {
    fs::write(
        home.join("config.toml"),
        format!("bind_addr = \"0.0.0.0:{port}\"\nexternal_api_token = \"cli-test-token\"\n"),
    )
    .expect("write pontia config");
}

fn capture_one_request(listener: TcpListener) -> thread::JoinHandle<String> {
    capture_one_request_with_response(
        listener,
        r#"{"data":{"completed":true},"meta":{},"error":null}"#,
    )
}

fn capture_one_request_with_response(
    listener: TcpListener,
    response_body: &'static str,
) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept request");
        capture_exchange(&mut stream, response_body)
    })
}

fn capture_exchange(stream: &mut TcpStream, response_body: &str) -> String {
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 4096];
    loop {
        let count = stream.read(&mut buffer).expect("read request");
        if count == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..count]);
        let text = String::from_utf8_lossy(&bytes);
        let Some((headers, body)) = text.split_once("\r\n\r\n") else {
            continue;
        };
        let content_length = headers
            .lines()
            .find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("content-length: ")
                    .and_then(|value| value.parse::<usize>().ok())
            })
            .unwrap_or(0);
        if body.len() >= content_length {
            break;
        }
    }
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        response_body.len(),
        response_body
    )
    .expect("write response");
    String::from_utf8(bytes).expect("request is utf-8")
}

fn capture_requests_with_responses(
    listener: TcpListener,
    response_bodies: Vec<&'static str>,
) -> thread::JoinHandle<Vec<String>> {
    thread::spawn(move || {
        let mut requests = Vec::with_capacity(response_bodies.len());
        for response_body in response_bodies {
            let (mut stream, _) = listener.accept().expect("accept request");
            requests.push(capture_exchange(&mut stream, response_body));
        }
        requests
    })
}

#[test]
fn rejects_a_missing_command() {
    let output = pontia().output().expect("run pontia");

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Usage: pontia <COMMAND>"));
}

#[test]
fn help_describes_the_cli() {
    let output = pontia().arg("--help").output().expect("run pontia");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("help is utf-8");
    assert!(stdout.contains("Control Pontia from the command line"));
    assert!(stdout.contains("Usage: pontia"));
    assert!(stdout.contains("init"));
    assert!(stdout.contains("Configure Pontia interactively"));
    assert!(stdout.contains("update"));
    assert!(stdout.contains("latest stable release"));
}

#[test]
fn help_lists_agent_tools_in_their_own_section() {
    let output = pontia().arg("--help").output().expect("run pontia");

    let stdout = String::from_utf8(output.stdout).expect("help is utf-8");
    let (commands, agent_tools) = stdout
        .split_once("Agent tools:\n")
        .expect("help has an Agent tools section");
    let agent_tools = agent_tools.split("\n\n").next().unwrap();
    for tool in ["workflow", "bot"] {
        assert!(agent_tools.contains(&format!("  {tool} ")), "{tool}");
        assert!(!commands.contains(&format!("  {tool} ")), "{tool}");
    }
    assert!(commands.contains("  init "));
    assert!(!agent_tools.contains("init"));
}

#[test]
fn bot_create_help_recommends_low_reasoning_effort() {
    let output = pontia().args(["bot", "create", "--help"]).output().unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("--reasoning-effort"));
    assert!(help.contains("Prefer 'low' to keep the main Bot responsive"));
}

#[test]
fn update_help_has_no_version_selection() {
    let output = pontia().args(["update", "--help"]).output().unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("Usage: pontia update"));
    assert!(!help.contains("--version"));
    let output = pontia()
        .args(["update", "--version", "v1.2.3"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unexpected argument"));
}

#[test]
fn version_reports_the_product_version() {
    let output = pontia().arg("--version").output().expect("run pontia");

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).expect("version is utf-8"),
        format!("pontia {}\n", pontia_version::version())
    );
}

#[test]
fn workflow_commands_reject_invalid_pontia_home_before_reading_inputs() {
    for (name, pontia_home) in [
        ("empty", ""),
        ("relative", "relative/pontia"),
        ("tilde", "~/.pontia"),
    ] {
        let mut command = pontia();
        command
            .args(["workflow", "run", "--steps", "invalid"])
            .env("PONTIA_HOME", pontia_home);
        let output = command.output().expect("run pontia");
        assert!(!output.status.success(), "{name}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.starts_with("pontia: "), "{name}: {stderr}");
        assert!(stderr.contains("PONTIA_HOME"), "{name}: {stderr}");
        assert!(!stderr.contains("Workflow JSON"), "{name}: {stderr}");
    }
}

#[test]
fn workflow_run_posts_inline_json() {
    assert_workflow_run(false);
}

#[test]
fn workflow_run_posts_multiline_json_from_stdin() {
    assert_workflow_run(true);
}

fn assert_workflow_run(from_stdin: bool) {
    let dir = temp_dir("run-success");
    let definition = r#"{
  "title": "Implement Workflow run",
  "cwd": ".",
  "nodes": [
    {
      "id": "research",
      "phase": "Discovery",
      "title": "Research",
      "instructions": "Research the implementation.",
      "execution_profile_id": "researcher"
    },
    {
      "id": "implement",
      "depends_on": ["research"],
      "phase": "Delivery",
      "title": "Implement",
      "instructions": "Implement the feature.",
      "execution_profile_id": "coder"
    }
  ]
}"#;
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let addr = listener.local_addr().expect("test server address");
    write_pontia_config(dir.path(), addr.port());
    let request = capture_one_request_with_response(
        listener,
        r#"{"data":{"workflow_id":"wf_created","started_nodes":[{"id":"research","node_id":"node_root","session_id":"sess_root"}]},"meta":{},"error":null}"#,
    );

    let mut command = pontia();
    command
        .args([
            "workflow",
            "run",
            "--steps",
            if from_stdin { "-" } else { definition },
        ])
        .current_dir(dir.path())
        .env("PONTIA_SESSION_ID", "origin")
        .env_remove("PONTIA_RUNTIME_INSTANCE_ID")
        .env("PONTIA_HOME", dir.path());
    let output = if from_stdin {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(definition.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    } else {
        command.output().expect("run workflow")
    };

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).expect("stdout"),
        "wf_created\n"
    );
    let request = request.join().expect("request capture thread");
    assert!(request.starts_with("POST /local/workflows HTTP/1.1"));
    assert!(request.contains("authorization: Bearer cli-test-token"));
    let (_, body) = request.split_once("\r\n\r\n").expect("request body");
    let body: serde_json::Value = serde_json::from_str(body).expect("JSON request");
    assert!(
        body["workflow_id"]
            .as_str()
            .is_some_and(|id| id.starts_with("wf_"))
    );
    assert_eq!(body["title"], "Implement Workflow run");
    assert_eq!(body["session_id"], "origin");
    assert!(body["runtime_id"].is_null());
    assert_eq!(
        body["cwd"],
        dir.path()
            .canonicalize()
            .expect("canonical dir")
            .display()
            .to_string()
    );
    assert_eq!(body["nodes"][0]["phase"], "Discovery");
    assert_eq!(body["nodes"][1]["phase"], "Delivery");
    assert_eq!(body["nodes"][0]["id"], "research");
    assert_eq!(
        body["nodes"][1]["depends_on"],
        serde_json::json!(["research"])
    );
    assert_eq!(body["nodes"][0]["execution_profile_id"], "researcher");
}

#[test]
fn workflow_run_rejects_invalid_definitions() {
    let dir = temp_dir("run-invalid-definition");
    for (name, node, expected) in [
        (
            "missing-phase",
            r#"{"id":"worker"}"#,
            "missing field `phase`",
        ),
        (
            "missing-profile",
            r#"{"id":"worker","phase":"Build","title":"Worker","instructions":"Work."}"#,
            "missing field `execution_profile_id`",
        ),
        (
            "unknown-field",
            r#"{"id":"worker","priority":1}"#,
            "unknown field `priority`",
        ),
    ] {
        let definition = format!(r#"{{"title":"Invalid","cwd":".","nodes":[{node}]}}"#);
        let output = pontia()
            .args(["workflow", "run", "--steps", &definition])
            .env("PONTIA_SESSION_ID", "origin")
            .env("PONTIA_RUNTIME_INSTANCE_ID", "origin_runtime")
            .env("PONTIA_HOME", dir.path())
            .output()
            .expect("run workflow");

        assert!(!output.status.success(), "{name}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn workflow_run_rejects_positional_files_and_toml_input() {
    let dir = temp_dir("run-obsolete-input");
    let path = dir.path().join("workflow.json");
    fs::write(&path, r#"{"title":"Test","cwd":".","nodes":[]}"#).unwrap();

    let positional = pontia()
        .args(["workflow", "run"])
        .arg(&path)
        .output()
        .unwrap();
    assert_eq!(positional.status.code(), Some(2));

    for steps in [
        path.to_str().unwrap(),
        r#"title = "Test"
cwd = "."
nodes = []"#,
    ] {
        let output = pontia()
            .args(["workflow", "run", "--steps", steps])
            .env("PONTIA_SESSION_ID", "origin")
            .env("PONTIA_HOME", dir.path())
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("failed to parse Workflow JSON"));
    }
}

#[test]
fn workflow_show_prints_compact_agent_readable_context() {
    let dir = temp_dir("show-success");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let addr = listener.local_addr().expect("test server address");
    write_pontia_config(dir.path(), addr.port());
    let request = capture_one_request_with_response(
        listener,
        r#"{"data":{"context":{"workflow":{"initiator_session_id":"origin","workflow_id":"wf_show","title":"Ship release","state":"running","failure_message":null,"cancelled_at":null,"definition_revision":1,"agent_completed_count":1,"agent_total_count":3,"active_node_ids":["node_build"],"nodes":[{"id":"plan","node_id":"node_plan","depends_on":[],"phase":"Plan","title":"Plan release","instructions":"Plan the release.","execution_profile_id":"planner","status":"completed","final_reply":"Use the compact plan."},{"id":"build","node_id":"node_build","depends_on":["plan"],"phase":"Build","title":"Build release","instructions":"Build the release.","execution_profile_id":"builder","status":"running"},{"id":"review","node_id":"node_review","depends_on":["build"],"phase":"Review","title":"Review release","instructions":"Review the release.","execution_profile_id":"reviewer","status":"pending"}]},"active_nodes":[{"id":"build","node_id":"node_build","phase":"Build","title":"Build release","status":"running","instructions":"Build the release."}]}},"meta":{},"error":null}"#,
    );

    let output = pontia()
        .args(["workflow", "show", "wf_show"])
        .env("PONTIA_HOME", dir.path())
        .output()
        .expect("run workflow show");

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("stdout");
    assert!(stdout.contains("# Ship release"));
    for value in [
        "plan",
        "Plan",
        "Plan release",
        "completed",
        "Use the compact plan.",
        "build",
        "Build",
        "Build release",
        "running",
        "Build the release.",
        "review",
        "Review",
        "Review release",
        "pending",
    ] {
        assert!(stdout.contains(value), "missing {value}");
    }

    let request = request.join().expect("request capture thread");
    assert!(request.starts_with("GET /local/workflows/wf_show/context HTTP/1.1"));
    assert!(request.contains("authorization: Bearer cli-test-token"));
}

#[test]
fn workflow_list_requests_filters_and_prints_workflow_summaries() {
    let dir = temp_dir("workflow-list");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    write_pontia_config(dir.path(), addr.port());
    let request = capture_one_request_with_response(
        listener,
        r#"{"data":{"workflows":[{"workflow_id":"wf_release","title":"Ship release","state":"running","agent_completed_count":1,"agent_active_count":1,"agent_total_count":3,"current_phase_name":"Build","node_statuses":[{"id":"build","node_id":"node_build","status":"running"}],"created_at":"2026-11-30T10:00:00Z"}]},"meta":{},"error":null}"#,
    );

    let output = pontia()
        .args([
            "workflow",
            "list",
            "--bot",
            "alpha",
            "--session",
            "session_a",
        ])
        .env("PONTIA_HOME", dir.path())
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let mut lines = stdout.lines();
    assert_eq!(lines.next().unwrap().split('\t').count(), 6);
    assert_eq!(
        lines.next().unwrap().split('\t').collect::<Vec<_>>(),
        [
            "wf_release",
            "Ship release",
            "running",
            "1/3",
            "Build",
            "2026-11-30T10:00:00Z"
        ]
    );
    assert!(lines.next().is_none());
    assert!(!stdout.contains("node_build"));
    let request = request.join().unwrap();
    assert!(request.starts_with("GET /local/workflows?bot_id=alpha&session_id=session_a HTTP/1.1"));
    assert!(request.contains("authorization: Bearer cli-test-token"));
}

#[test]
fn workflow_list_uses_bot_credentials_in_a_restricted_session() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let request = capture_one_request_with_response(
        listener,
        r#"{"data":{"workflows":[]},"meta":{},"error":null}"#,
    );

    let output = pontia()
        .args(["workflow", "list"])
        .env("PONTIA_SESSION_TOKEN", "bot-tool")
        .env("PONTIA_BOT_API_ADDR", addr.to_string())
        .env("PONTIA_SESSION_ID", "bot-session")
        .output()
        .unwrap();

    assert!(output.status.success());
    let request = request.join().unwrap();
    assert!(request.starts_with("GET /local/workflows HTTP/1.1"));
    assert!(request.contains("authorization: Bearer bot-tool"));
}

#[test]
fn workflow_show_uses_workflow_id_from_environment_when_argument_is_omitted() {
    let dir = temp_dir("show-environment");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let addr = listener.local_addr().expect("test server address");
    write_pontia_config(dir.path(), addr.port());
    let request = capture_one_request_with_response(
        listener,
        r#"{"data":{"context":{"workflow":{"initiator_session_id":"origin","workflow_id":"wf_environment","title":"Environment workflow","state":"running","failure_message":null,"cancelled_at":null,"definition_revision":1,"agent_completed_count":0,"agent_total_count":1,"active_node_ids":["node_current"],"nodes":[{"id":"build","node_id":"node_current","depends_on":[],"phase":"Build","title":"Build","instructions":"Build.","execution_profile_id":"builder","status":"running"}]},"active_nodes":[{"id":"build","node_id":"node_current","phase":"Build","title":"Build","status":"running","instructions":"Build."}]}},"meta":{},"error":null}"#,
    );

    let output = pontia()
        .args(["workflow", "show"])
        .env("PONTIA_HOME", dir.path())
        .env("PONTIA_WORKFLOW_ID", "wf_environment")
        .output()
        .expect("run workflow show");

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let request = request.join().expect("request capture thread");
    assert!(request.starts_with("GET /local/workflows/wf_environment/context HTTP/1.1"));
}

#[test]
fn workflow_show_requires_an_id_when_argument_and_environment_are_missing() {
    let dir = temp_dir("show-missing-id");
    write_pontia_config(dir.path(), 9);

    let output = pontia()
        .args(["workflow", "show"])
        .env("PONTIA_HOME", dir.path())
        .env_remove("PONTIA_WORKFLOW_ID")
        .output()
        .expect("run workflow show");

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("WORKFLOW_ID is required when PONTIA_WORKFLOW_ID is not set")
    );
}

#[test]
fn workflow_cancel_posts_command_and_prints_confirmation() {
    let dir = temp_dir("cancel-success");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let addr = listener.local_addr().expect("test server address");
    write_pontia_config(dir.path(), addr.port());
    let request = capture_one_request_with_response(
        listener,
        r#"{"data":{"workflow":{"workflow_id":"wf_cancel","state":"cancelled"},"control":{"exit_requested_session_ids":[],"exit_request_failed_session_ids":[]}},"meta":{},"error":null}"#,
    );

    let output = pontia()
        .args(["workflow", "cancel", "wf_cancel"])
        .env("PONTIA_HOME", dir.path())
        .output()
        .expect("run workflow cancel");

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let request = request.join().expect("request capture thread");
    assert!(request.starts_with("POST /local/workflows/wf_cancel/cancel HTTP/1.1"));
    assert!(request.contains("authorization: Bearer cli-test-token"));
}

#[test]
fn workflow_send_uses_environment_target_and_accepts_hyphenated_message() {
    let dir = temp_dir("workflow-send");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    write_pontia_config(dir.path(), listener.local_addr().unwrap().port());
    let request = capture_one_request_with_response(listener, r#"{"data":{"delivery":"queued"}}"#);
    let output = pontia()
        .args([
            "workflow",
            "send",
            "--node",
            "build",
            "--message",
            "--check first",
        ])
        .env("PONTIA_HOME", dir.path())
        .env("PONTIA_WORKFLOW_ID", "wf_send")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"queued\n");
    let request = request.join().unwrap();
    assert!(request.starts_with("POST /local/workflows/wf_send/nodes/build/messages HTTP/1.1"));
    let (_, body) = request.split_once("\r\n\r\n").unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body).unwrap(),
        serde_json::json!({"message": "--check first"})
    );
}

#[test]
fn workflow_edit_reads_revision_then_patches_operations() {
    let dir = temp_dir("edit-success");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let addr = listener.local_addr().expect("test server address");
    write_pontia_config(dir.path(), addr.port());
    let requests = capture_requests_with_responses(
        listener,
        vec![
            r#"{"data":{"context":{"workflow":{"initiator_session_id":"origin","workflow_id":"wf_edit","title":"Edit workflow","state":"paused","failure_message":null,"cancelled_at":null,"definition_revision":7,"agent_completed_count":0,"agent_total_count":1,"active_node_ids":[],"nodes":[{"id":"build","node_id":"node_build","depends_on":[],"phase":"Build","title":"Build","instructions":"Build.","execution_profile_id":"builder","status":"pending","final_reply":null}]},"active_nodes":[]}},"meta":{},"error":null}"#,
            r#"{"data":{"workflow":{"workflow_id":"wf_edit","state":"paused","definition_revision":8},"changes":{"updated":["build"],"added":[],"removed":[]}},"meta":{},"error":null}"#,
        ],
    );

    let output = pontia()
        .args([
            "workflow",
            "edit",
            "wf_edit",
            "--steps",
            r#"{"update_nodes":[{"id":"build","instructions":"Implement the revised API."}]}"#,
        ])
        .env("PONTIA_HOME", dir.path())
        .output()
        .expect("run workflow edit");

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let requests = requests.join().expect("request capture thread");
    assert!(requests[0].starts_with("GET /local/workflows/wf_edit/context HTTP/1.1"));
    assert!(requests[1].starts_with("PATCH /local/workflows/wf_edit/definition HTTP/1.1"));
    let (_, body) = requests[1].split_once("\r\n\r\n").unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body).unwrap(),
        serde_json::json!({
            "expected_revision": 7,
            "update_nodes": [{
                "id": "build",
                "instructions": "Implement the revised API."
            }],
            "add_nodes": [],
            "remove_nodes": []
        })
    );
}

#[test]
fn workflow_edit_rejects_revision_and_unknown_operation_fields() {
    let dir = temp_dir("edit-invalid-operations");
    write_pontia_config(dir.path(), 9);

    for (name, operations, field) in [
        (
            "caller-supplied-revision",
            r#"{"expected_revision":7}"#,
            "expected_revision",
        ),
        (
            "unknown-node-update",
            r#"{"update_nodes":[{"id":"build","priority":1}]}"#,
            "priority",
        ),
    ] {
        let output = pontia()
            .args(["workflow", "edit", "wf_edit", "--steps", operations])
            .env("PONTIA_HOME", dir.path())
            .output()
            .expect("run workflow edit");

        assert!(!output.status.success(), "{name}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("failed to parse Workflow edit JSON"),
            "{name}"
        );
        assert!(stderr.contains(field), "{name}: {stderr}");
    }
}

#[test]
fn workflow_block_posts_registered_session_identity() {
    let dir = temp_dir("block-success");
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let addr = listener.local_addr().expect("test server address");
    write_pontia_config(dir.path(), addr.port());
    let request = capture_one_request(listener);

    let output = pontia()
        .args(["workflow", "block", "--reason", "missing source"])
        .env("PONTIA_SESSION_ID", "sess_workflow_cli")
        .env("PONTIA_RUNTIME_INSTANCE_ID", "rtinst_workflow_cli")
        .env("PONTIA_HOME", dir.path())
        .output()
        .expect("run workflow block");

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let request = request.join().expect("request capture thread");
    assert!(request.starts_with("POST /local/workflows/block HTTP/1.1"));
    assert!(request.contains(&format!("host: 127.0.0.1:{}", addr.port())));
    assert!(request.contains("authorization: Bearer cli-test-token"));
    let (_, body) = request.split_once("\r\n\r\n").unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body).unwrap(),
        serde_json::json!({"session_id":"sess_workflow_cli","runtime_id":"rtinst_workflow_cli","reason":"missing source"})
    );
}

#[test]
fn login_rejects_plaintext_http_without_writing_a_credential() {
    let dir = temp_dir("login-http");
    let output = pontia()
        .arg("login")
        .env("PONTIA_HOME", dir.path())
        .env("PONTIA_AUTH_ORIGIN", "http://127.0.0.1:12345")
        .output()
        .expect("run login");

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("must use HTTPS"));
    assert!(!dir.path().join("auth.json").exists());
}

#[test]
fn removed_remote_status_is_rejected() {
    let output = pontia().args(["remote", "status"]).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn remote_edit_parameter_mode_validates_without_reading_terminal_input() {
    let dir = temp_dir("remote-edit-invalid");
    fs::write(
        dir.path().join("config.toml"),
        "[remote]\ndevice_id = '0195e7c1-1b22-7c33-9d44-123456789abc'\n",
    )
    .unwrap();

    let output = pontia()
        .args(["remote", "edit", "--handle", "api"])
        .env("PONTIA_HOME", dir.path())
        .output()
        .expect("run remote edit");

    assert!(!output.status.success());
    assert!(!output.stderr.is_empty());
    assert!(!dir.path().join("auth.json").exists());
}

#[test]
fn remote_enable_requires_login_before_creating_a_device_id() {
    let dir = temp_dir("remote-not-logged-in");
    let output = pontia()
        .args(["remote", "enable"])
        .env("PONTIA_HOME", dir.path())
        .output()
        .expect("run remote enable");

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("run `pontia login` before enabling remote access")
    );
    assert!(!dir.path().join("config.toml").exists());
}

#[test]
fn remote_disable_requires_login_without_removing_the_device_id() {
    let dir = temp_dir("remote-disable-not-logged-in");
    let original = "[remote]\ndevice_id = '0195e7c1-1b22-7c33-9d44-123456789abc'\n";
    fs::write(dir.path().join("config.toml"), original).expect("write config");
    let output = pontia()
        .args(["remote", "disable"])
        .env("PONTIA_HOME", dir.path())
        .output()
        .expect("run remote disable");

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("run `pontia login` before disabling remote access")
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("config.toml")).unwrap(),
        original
    );
}

#[test]
fn only_schedule_create_converts_single_node_steps_to_a_session() {
    use serde_json::{Value, json};

    let dir = temp_dir("schedule-steps");
    let node = json!({"id":"draft", "phase":"Write", "title":"Draft", "depends_on":[],
        "execution_profile_id":"writer", "instructions":"  Write a report.\n"});
    let single = json!({"title":"Daily", "nodes":[node]});
    let mut review = node.clone();
    review["id"] = json!("review");
    review["depends_on"] = json!(["draft"]);
    let multi = json!({"title":"Daily", "nodes":[node, review]});
    let create = &["create", "--cron", "* * * * *", "--workspace", "ws"][..];
    let update = &["update", "sch"][..];
    for (args, definition, kind, workflow) in [
        (create, &single, Some("session"), None),
        (create, &multi, Some("workflow"), Some(&multi)),
        (update, &single, None, Some(&single)),
        (update, &multi, None, Some(&multi)),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        write_pontia_config(dir.path(), listener.local_addr().unwrap().port());
        let server = capture_one_request_with_response(listener, r#"{"data":"sch"}"#);
        let mut child = pontia()
            .arg("schedule")
            .args(args)
            .args(["--steps", "-"])
            .env("PONTIA_BOT_ID", "bot")
            .env("PONTIA_HOME", dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        serde_json::to_writer(child.stdin.take().unwrap(), definition).unwrap();
        assert!(child.wait().unwrap().success());
        let request = server.join().unwrap();
        let (_, body) = request.split_once("\r\n\r\n").unwrap();
        let body: Value = serde_json::from_str(body).unwrap();
        assert_eq!(body["kind"], json!(kind));
        assert_eq!(body["workflow_spec"], json!(workflow));
        if workflow.is_none() {
            assert_eq!(body["profile_id"], "writer");
            assert_eq!(body["prompt"], "  Write a report.\n");
        } else {
            assert!(body["prompt"].is_null() && body["profile_id"].is_null());
        }
    }
}

#[test]
fn workflow_session_commands_reject_missing_identity() {
    let dir = temp_dir("unmanaged-session");
    for args in [
        &["workflow", "block", "--reason", "missing source"][..],
        &["workflow", "run", "--steps", "-"],
    ] {
        let output = pontia()
            .args(args)
            .env("PONTIA_HOME", dir.path())
            .env_remove("PONTIA_SESSION_ID")
            .env_remove("PONTIA_RUNTIME_INSTANCE_ID")
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("Missing PONTIA_SESSION_ID"));
    }
}

#[test]
fn setup_rejects_unknown_clients_and_extra_options_without_writing_configuration() {
    let root = tempfile::tempdir().unwrap();
    for args in [vec!["setup", "acp"], vec!["setup", "codex", "--unknown"]] {
        let output = pontia()
            .args(args)
            .env("PONTIA_HOME", root.path())
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(!root.path().join("config.toml").exists());
    }
}

#[test]
fn workflow_pause_uses_only_bot_credentials_in_a_restricted_session() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let request = capture_one_request(listener);
    let output = pontia()
        .args(["workflow", "pause", "wf_owned"])
        .env("PONTIA_SESSION_TOKEN", "bot-tool")
        .env("PONTIA_BOT_API_ADDR", addr.to_string())
        .env("PONTIA_SESSION_ID", "bot-session")
        .env_remove("PONTIA_RUNTIME_INSTANCE_ID")
        .env("PONTIA_HOME", dir.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let request = request.join().unwrap();
    assert!(request.starts_with("POST /local/workflows/wf_owned/pause HTTP/1.1"));
    assert!(request.contains("authorization: Bearer bot-tool"));
}
