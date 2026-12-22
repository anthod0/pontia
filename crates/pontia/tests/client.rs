use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    process::Command,
    thread,
    time::{Duration, Instant},
};

fn entry(client: &str, key: &str, id: &str, short: &str) -> Value {
    json!({"id":id,"client_type":client,"client_key":key,"name":"Editable display name","short_id":short,"enabled":true,"detection":{"status":"detected","detail":null},"setup_command":null,"has_record":false,"upgrade":{"supported":false,"active_session_count":null,"unavailable_reason":"fixture"},"update_check":{"status":"unsupported","update_available":false,"checked_at":null,"latest_version":null,"stale":false,"unavailable_reason":"fixture","error":null},"auth_supported":false,"quota_supported":false,"default_model_editable":true,"version":null,"version_checked_at":null,"created_at":null,"updated_at":null})
}

fn run(
    args: &[&str],
    entries: Vec<Value>,
    expected: Option<(&str, &str, Option<Value>)>,
) -> std::process::Output {
    let root = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    std::fs::write(
        root.path().join("config.toml"),
        format!("bind_addr = \"{addr}\"\nexternal_api_token = \"test-token\"\n"),
    )
    .unwrap();
    let expected =
        expected.map(|(method, path, body)| (method.to_string(), path.to_string(), body));
    let (finished, child_finished) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        let mut requests = vec![(
            "GET".to_string(),
            "/api/v1/agent-clients".to_string(),
            None,
            json!({"agent_clients":entries}),
        )];
        if let Some((method, path, body)) = expected {
            requests.push((method, path, body, json!({"saved":true})));
        }
        for (method, path, expected_body, response) in requests {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(error) => panic!("missing request: {error}"),
                }
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut bytes = Vec::new();
            loop {
                let mut buffer = [0; 4096];
                let count = stream.read(&mut buffer).unwrap();
                assert_ne!(count, 0);
                bytes.extend_from_slice(&buffer[..count]);
                let text = String::from_utf8_lossy(&bytes);
                if let Some((headers, body)) = text.split_once("\r\n\r\n") {
                    let length: usize = headers
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .map(str::to_owned)
                        })
                        .map(|length| length.parse().unwrap())
                        .unwrap_or(0);
                    if body.len() < length {
                        continue;
                    }
                    assert_eq!(
                        headers.lines().next().unwrap(),
                        format!("{method} {path} HTTP/1.1")
                    );
                    assert!(
                        headers
                            .to_ascii_lowercase()
                            .contains("authorization: bearer test-token")
                    );
                    if let Some(expected) = expected_body {
                        assert_eq!(serde_json::from_str::<Value>(body).unwrap(), expected);
                    }
                    break;
                }
            }
            let body = json!({"data":response,"meta":{},"error":null}).to_string();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
        // Keep accepting until the CLI has exited; no scheduling window may hide a mutation.
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(listener.accept().is_err(), "unexpected additional request");
            if child_finished.try_recv().is_ok() {
                break;
            }
            assert!(Instant::now() < deadline, "CLI did not exit");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(listener.accept().is_err(), "request queued before CLI exit");
    });
    let output = Command::new(env!("CARGO_BIN_EXE_pontia"))
        .arg("client")
        .args(args)
        .current_dir(root.path())
        .env("PONTIA_HOME", root.path())
        .output()
        .unwrap();
    let _ = finished.send(());
    server.join().unwrap();
    output
}

#[test]
fn list_prints_a_table_by_default_and_full_entries_with_json() {
    let mut disabled = entry("acp", "grok", "opaque-grok", "grok");
    disabled["name"] = json!("Grok Build");
    disabled["quota_supported"] = json!(true);
    disabled["setup"] = json!({"status":"not_required"});
    disabled["enabled"] = json!(false);
    let mut pi = entry("pi", "default", "opaque-pi", "pi");
    pi["detection"]["status"] = json!("not_detected");
    let mut kiro = entry("acp", "kiro", "opaque-kiro", "kiro");
    kiro["detection"] = json!({"status":"unknown","detail":"Cannot inspect executable"});
    let mut entries = vec![pi, disabled, kiro];

    let output = run(&["list"], entries.clone(), None);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "CLIENT  NAME                   TYPE  STATUS    INSTALLED  VERSION\n\
         pi      Editable display name  pi    enabled   no         -\n\
         grok    Grok Build             acp   disabled  yes        -\n\
         kiro    Editable display name  acp   enabled   no         -\n"
    );

    let output = run(&["list", "--json"], entries.clone(), None);
    assert!(output.status.success());
    entries[0]["installed"] = json!(false);
    entries[1]["installed"] = json!(true);
    entries[2]["installed"] = json!(false);
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        json!({"agent_clients": entries})
    );
}

#[test]
fn short_selector_locates_without_display_names() {
    let output = run(
        &["show", "grok"],
        vec![entry("acp", "grok", "opaque-key", "grok")],
        Some(("GET", "/api/v1/agent-clients/acp/grok", None)),
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        json!({"saved":true})
    );
}

#[test]
fn unknown_selectors_never_mutate() {
    for selector in ["missing", "Editable display name"] {
        let output = run(
            &["disable", selector],
            vec![
                entry("pi", "default", "native", "pi"),
                entry("acp", "grok", "peer", "grok"),
            ],
            None,
        );
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(!output.stderr.is_empty());
    }
}

#[test]
fn management_commands_send_only_the_requested_database_fields() {
    for (args, method, body) in [
        (vec!["enable", "pi"], "PATCH", Some(json!({"enabled":true}))),
        (
            vec!["disable", "pi"],
            "PATCH",
            Some(json!({"enabled":false})),
        ),
        (vec!["reset", "pi"], "DELETE", None),
    ] {
        assert!(
            run(
                &args,
                vec![entry("pi", "default", "opaque", "pi")],
                Some((method, "/api/v1/agent-clients/pi/default", body))
            )
            .status
            .success()
        );
    }
}

#[test]
fn missing_target_selector_is_rejected() {
    let output = Command::new(env!("CARGO_BIN_EXE_pontia"))
        .args(["client", "show"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
}

#[test]
fn install_discovery_and_unknown_selectors_work_offline() {
    let root = tempfile::tempdir().unwrap();
    let install = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_pontia"))
            .args(["client", "install"])
            .args(args)
            .env("PONTIA_HOME", root.path())
            .output()
            .unwrap()
    };
    let list = install(&["--list"]);
    assert!(
        list.status.success(),
        "{}",
        String::from_utf8_lossy(&list.stderr)
    );
    let entries: Vec<Value> = serde_json::from_slice(&list.stdout).unwrap();
    let codex = entries
        .iter()
        .find(|entry| entry["client"] == "codex")
        .unwrap();
    let auth = &codex["install"]["auth"];
    assert!(auth.get("status").is_none());
    assert!(auth["login_command"].as_str().unwrap().ends_with(" login"));
    assert!(
        auth["headless_login_command"]
            .as_str()
            .unwrap()
            .ends_with(" login --device-auth")
    );
    assert!(!install(&["no-such-client", "--yes"]).status.success());
    assert!(!install(&["--list", "no-such-client"]).status.success());
    assert!(!root.path().join("state/client-operations").exists());
}

#[test]
fn detached_upgrade_adopts_a_legacy_codex_install_and_reports_both_versions() {
    use pontia_runtime::client_operations::{self, Action, LaunchOptions, Status};
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
        path::Path,
    };
    fn script(path: &Path, body: &str) {
        fs::write(path, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    fs::write(home.join("config.toml"), "bind_addr = \"127.0.0.1:0\"\n").unwrap();
    let legacy = home.join("tools/codex/node_modules/.bin/codex");
    fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    fs::create_dir_all(home.join("tools/bin")).unwrap();
    script(&legacy, "echo 'codex-cli 1.0.0'");
    symlink(
        "../codex/node_modules/.bin/codex",
        home.join("tools/bin/codex"),
    )
    .unwrap();
    script(&home.join("node"), "echo v22.19.0");
    script(
        &home.join("npm"),
        r#"mkdir -p node_modules/.bin
printf '%s\n' '#!/bin/sh' 'echo codex-cli 2.0.0' > node_modules/.bin/codex
chmod +x node_modules/.bin/codex"#,
    );
    let worker = home.join("worker");
    symlink(env!("CARGO_BIN_EXE_pontia"), home.join("pontia")).unwrap();
    script(
        &worker,
        r#"export PATH="$PONTIA_HOME:$PONTIA_HOME/tools/bin:/usr/bin:/bin"
exec "$PONTIA_HOME/pontia" "$@""#,
    );
    let mut state = client_operations::start(
        home,
        &worker,
        "codex",
        Some("npm_managed"),
        LaunchOptions::Upgrade {
            restart_service: Default::default(),
            auto_setup: false,
        },
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while state.status == Status::Running {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(20));
        state = client_operations::state(home, state.id).unwrap();
    }
    assert_eq!(state.status, Status::Succeeded, "{:?}", state.error);
    assert_eq!(state.action, Action::Upgrade);
    assert_eq!(state.from_version.as_deref(), Some("1.0.0"));
    assert_eq!(state.to_version.as_deref(), Some("2.0.0"));
    assert!(!state.restart_required);
    assert!(!state.restart_pending);
    assert!(legacy.exists());
    assert_eq!(
        fs::read_link(home.join("tools/codex/current")).unwrap(),
        Path::new("releases").join(state.id.to_string())
    );
    let second = Command::new(&worker)
        .args(["client", "upgrade", "codex", "--yes"])
        .env("PONTIA_HOME", home)
        .output()
        .unwrap();
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert!(!legacy.exists());
    assert!(
        home.join("tools/codex/releases")
            .join(state.id.to_string())
            .exists()
    );
}

#[test]
fn global_codex_upgrades_use_the_detected_manager_without_requiring_a_restart() {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };
    for (program, location, args) in [
        (
            "npm",
            "lib/node_modules/@openai/codex/bin/codex",
            "install --global @openai/codex@latest",
        ),
        (
            "bun",
            "bun/install/global/node_modules/@openai/codex/bin/codex",
            "add --global @openai/codex@latest",
        ),
        (
            "pnpm",
            "pnpm/global/codex",
            "add --global @openai/codex@latest",
        ),
        (
            "brew",
            "brew/Caskroom/codex/1/codex",
            "upgrade --cask codex",
        ),
        (
            "brew",
            "brew/Cellar/codex/1/bin/codex",
            "upgrade --formula codex",
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let bin = root.path().join("global-bin");
        let binary = root.path().join(location);
        fs::create_dir_all(binary.parent().unwrap()).unwrap();
        fs::create_dir(&bin).unwrap();
        fs::write(
            root.path().join("config.toml"),
            "bind_addr = \"127.0.0.1:0\"\n",
        )
        .unwrap();
        fs::write(&binary,format!("#!/bin/sh\n[ \"$*\" = --version ] || exit 2\nif [ -e '{}' ]; then echo 'codex-cli 2.0.0'; else echo 'codex-cli 1.0.0'; fi\n",root.path().join("upgraded").display())).unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
        symlink(&binary, bin.join("codex")).unwrap();
        let manager = bin.join(program);
        fs::write(
            &manager,
            format!(
                "#!/bin/sh\ntest -z \"$OPENAI_API_KEY\" || exit 7\nprintf '%s' \"$*\" > '{}'\n",
                root.path().join("upgraded").display()
            ),
        )
        .unwrap();
        fs::set_permissions(&manager, fs::Permissions::from_mode(0o700)).unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_pontia"))
            .args([
                "client",
                "upgrade",
                "codex",
                "--yes",
                "--restart-service=never",
            ])
            .env("PONTIA_HOME", root.path())
            .env("PATH", &bin)
            .env("OPENAI_API_KEY", "fixture-secret")
            .env("BUN_INSTALL", root.path().join("bun"))
            .env("PNPM_HOME", root.path().join("pnpm"))
            .env("HOMEBREW_PREFIX", root.path().join("brew"))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{program}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            fs::read_to_string(root.path().join("upgraded")).unwrap(),
            args
        );
        let result: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(result["operation"]["from_version"], "1.0.0");
        assert_eq!(result["operation"]["to_version"], "2.0.0");
        assert_eq!(result["operation"]["restart_required"], false);
        assert_eq!(result["operation"]["restart_pending"], false);
    }
}

#[tokio::test]
async fn upgrades_the_selected_client_and_restarts_only_its_shared_service() {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
        path::Path,
    };
    fn executable(path: &Path, script: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("#!/bin/sh\nset -eu\n{script}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    for (client, name, location, manager, arguments, prefix, sessions) in [
        ("pi", "pi", "agent/bin/pi", "", "update --self", "", None),
        (
            "pi",
            "pi",
            "lib/node_modules/@earendil-works/pi-coding-agent/bin/pi",
            "npm",
            "install --global --ignore-scripts @earendil-works/pi-coding-agent@latest",
            "",
            None,
        ),
        (
            "grok",
            "grok",
            "lib/node_modules/@xai-official/grok/bin/grok",
            "npm",
            "install --global @xai-official/grok@latest",
            "grok ",
            None,
        ),
        (
            "kiro",
            "kiro-cli",
            "brew/Caskroom/kiro-cli/1/bin/kiro-cli",
            "brew",
            "upgrade --cask kiro-cli",
            "kiro-cli ",
            None,
        ),
        (
            "opencode",
            "opencode",
            "brew/Cellar/opencode-v2/1/bin/opencode",
            "brew",
            "upgrade --formula anomalyco/tap/opencode-v2",
            "",
            Some(2),
        ),
        (
            "opencode",
            "opencode",
            "bun/install/global/node_modules/@opencode/cli/bin/opencode",
            "bun",
            "add --global @opencode/cli@latest",
            "",
            Some(0),
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let bin = root.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        fs::write(
            root.path().join("config.toml"),
            format!("bind_addr = \"{addr}\"\n"),
        )
        .unwrap();
        let refresh_path = root.path().join("refreshed");
        let app = axum::Router::new()
            .route("/api/v1/agent-clients/opencode/default", axum::routing::get(move || async move {
                axum::Json(json!({"data":{"agent_client":{"upgrade":{"active_session_count":sessions}}}}))
            }))
            .route("/api/v1/agent-clients/{client}/{key}/refresh", axum::routing::post(move || async move {
                fs::write(refresh_path, "").unwrap();
                axum::Json(json!({"data":{}}))
            }));
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let binary = root.path().join(location);
        let mark_upgrade = format!(
            "test \"$*\" = '{arguments}' && echo done > '{}'",
            root.path().join("updated").display()
        );
        let native = if manager.is_empty() {
            &mark_upgrade
        } else {
            "exit 2"
        };
        executable(
            &binary,
            &format!(
                r#"case "$*" in
--version) if [ -e '{0}/updated' ]; then echo '{prefix}2.0.0'; else echo '{prefix}1.0.0'; fi ;;
'service start --help'|'service status --help') exit 0 ;;
list) exit 0 ;;
'install npm:@pontia/pi-client-plugin') echo done > '{0}/plugin-installed' ;;
'service restart') echo done > '{0}/restarted' ;;
*) {native} ;;
esac"#,
                root.path().display()
            ),
        );
        symlink(binary, bin.join(name)).unwrap();
        if !manager.is_empty() {
            executable(&bin.join(manager), &mark_upgrade);
        }
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_pontia"));
        command.args(["client", "upgrade", client, "--yes"]);
        if client == "pi" {
            #[cfg(target_os = "macos")]
            executable(&bin.join("id"), "echo 501");
            for program in ["systemctl", "launchctl"] {
                executable(&bin.join(program), "exit 1");
            }
        } else {
            command.arg("--no-setup");
        }
        let output = command
            .env("PONTIA_HOME", root.path())
            .env("PATH", &bin)
            .env("PI_CODING_AGENT_DIR", root.path().join("agent"))
            .env("HOMEBREW_PREFIX", root.path().join("brew"))
            .env("BUN_INSTALL", root.path().join("bun"))
            .output()
            .await
            .unwrap();
        server.abort();
        assert!(
            output.status.success(),
            "{client}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        let op = &result["operation"];
        assert!(root.path().join("refreshed").exists());
        assert_eq!(
            root.path().join("plugin-installed").exists(),
            client == "pi"
        );
        assert_eq!(op["from_version"], "1.0.0");
        assert_eq!(op["to_version"], "2.0.0");
        assert_eq!(op["restart_pending"], sessions.is_some_and(|n| n > 0));
        assert_eq!(op["restart_required"], sessions.is_some_and(|n| n > 0));
        assert_eq!(root.path().join("restarted").exists(), sessions == Some(0));
    }
}
