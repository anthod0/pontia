use pontia_runtime::{GenericRuntimeManager, RuntimeStartRequest};
use std::{os::unix::fs::PermissionsExt, path::Path};

fn capture_command(root: &Path) -> String {
    let script = root.join("capture.sh");
    std::fs::write(
        &script,
        r#"printf '%s\n' "$@" > args.tmp
mv args.tmp args
exec sleep 10
"#,
    )
    .unwrap();
    format!("sh '{}' --approve", script.display())
}

fn captured_args(root: &Path, started: &pontia_runtime::RuntimeStartResult) -> String {
    let path = root.join("args");
    for _ in 0..200 {
        if path.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    GenericRuntimeManager
        .terminate_process(
            &serde_json::from_value(started.metadata["process_fingerprint"].clone()).unwrap(),
        )
        .unwrap();
    assert_eq!(started.runtime_kind, "process");
    assert!(started.metadata.get("tmux_pane_id").is_none());
    let args = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    args
}

#[test]
fn both_launch_modes_start_rpc_with_model_and_effort() {
    for mode in [
        pontia_core::LaunchMode::Foreground,
        pontia_core::LaunchMode::Background,
    ] {
        let root = tempfile::tempdir().unwrap();
        let command = capture_command(root.path());
        let mut runtime = launch_request(root.path(), Some(command.clone()));
        runtime.launch_mode = mode;
        runtime.model = Some("provider/model".into());
        runtime.reasoning_effort = Some("high".into());
        let started = start_session(root.path(), runtime).unwrap();
        let args = captured_args(root.path(), &started);
        assert_eq!(
            started.metadata["start_command"],
            format!("{command} --model 'provider/model'")
        );
        assert_eq!(
            args.lines().collect::<Vec<_>>(),
            [
                "--approve",
                "--model",
                "provider/model",
                "--mode",
                "rpc",
                "--session-id",
                "sess_launch",
                "--thinking",
                "high"
            ]
        );
    }
}

#[test]
fn session_mode_is_applied_on_initial_launch_and_resume_without_accumulating_flags() {
    use pontia_core::SessionMode;
    let root = tempfile::tempdir().unwrap();
    let native = root.path().join("session.jsonl");
    std::fs::write(&native, "{\"type\":\"session\",\"id\":\"native-policy\"}\n").unwrap();
    for (mode, expected) in [
        (SessionMode::Default, vec![]),
        (
            SessionMode::Bot,
            vec![
                "--tools",
                "read,bash,write,edit",
                "--no-mcp",
                "--no-skills",
                "--pontia-bot-write-root",
                root.path().to_str().unwrap(),
            ],
        ),
        (SessionMode::Yolo, vec![]),
        (
            SessionMode::Memory,
            vec!["--tools", "read,bash", "--no-mcp", "--no-skills"],
        ),
    ] {
        let mut runtime = launch_request(root.path(), Some(capture_command(root.path())));
        runtime.mode = mode;
        for resume in [false, true] {
            let result = launch_session(pontia_agent_control::clients::ClientLaunchRequest {
                root: root.path(),
                runtime: runtime.clone(),
                restart_count: i64::from(resume),
                reuse_pane: None,
                native_session_key: resume.then_some("native-policy"),
                native_session_file: resume.then_some(native.as_path()),
            })
            .unwrap();

            let args = captured_args(root.path(), &result);
            let args: Vec<_> = args.lines().collect();
            assert_eq!(&args[..3], ["--approve", "--mode", "rpc"]);
            assert_eq!(&args[3..args.len() - 2], expected.as_slice());
            runtime.start_command = result.metadata["start_command"].as_str().map(str::to_owned);
        }
    }
}

#[test]
fn repeated_resume_preserves_command_and_passes_exact_quoted_session_file() {
    let root = tempfile::tempdir().expect("test root");
    let native_dir = root.path().join("native sessions");
    std::fs::create_dir(&native_dir).unwrap();
    let native_file = native_dir.join("user's $(echo untouched) session.jsonl");
    std::fs::write(
        &native_file,
        "{\"type\":\"session\",\"id\":\"native-id\"}\n",
    )
    .unwrap();

    let command = format!(
        "{} --profile kept --session-dir '{}'",
        capture_command(root.path()),
        native_dir.display()
    );
    let mut persisted = command.clone();
    for restart_count in 1..=2 {
        let launched = launch_session(pontia_agent_control::clients::ClientLaunchRequest {
            root: root.path(),
            runtime: launch_request(root.path(), Some(persisted)),
            restart_count,
            reuse_pane: None,
            native_session_key: Some("native-id"),
            native_session_file: Some(&native_file),
        })
        .expect("resume");

        let args = captured_args(root.path(), &launched);
        assert_eq!(
            args.lines().collect::<Vec<_>>(),
            vec![
                "--approve",
                "--profile",
                "kept",
                "--session-dir",
                native_dir.to_str().unwrap(),
                "--mode",
                "rpc",
                "--session",
                native_file.to_str().unwrap(),
            ]
        );
        persisted = launched.metadata["start_command"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(persisted, command);
    }
}

#[test]
fn resume_rejects_missing_invalid_or_different_native_session_before_launch() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("session.jsonl");
    assert!(
        launch_session(pontia_agent_control::clients::ClientLaunchRequest {
            root: root.path(),
            runtime: launch_request(root.path(), Some("must-not-run".into())),
            restart_count: 1,
            reuse_pane: None,
            native_session_key: Some("native-id"),
            native_session_file: None,
        },)
        .is_err()
    );
    for contents in [
        None,
        Some(""),
        Some("not-json"),
        Some("{\"type\":\"session\",\"id\":\"other-id\"}\n"),
    ] {
        if let Some(contents) = contents {
            std::fs::write(&file, contents).unwrap();
        }
        let result = launch_session(pontia_agent_control::clients::ClientLaunchRequest {
            root: root.path(),
            runtime: launch_request(root.path(), Some("must-not-run".into())),
            restart_count: 1,
            reuse_pane: None,
            native_session_key: Some("native-id"),
            native_session_file: Some(&file),
        });
        assert!(
            matches!(
                result,
                Err(pontia_core::Error::Unavailable(_)) | Err(pontia_core::Error::StateConflict(_))
            ),
            "{result:?}"
        );
    }
    assert!(!root.path().join("state/launch").exists());
}

#[test]
fn creation_requires_an_enabled_pi_client() {
    let root = tempfile::tempdir().unwrap();

    let pi = root.path().join("pi");
    std::fs::write(&pi, "#!/bin/sh\nexec /bin/sleep 2\n").unwrap();
    std::fs::set_permissions(&pi, std::fs::Permissions::from_mode(0o755)).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        use pontia_agent_control::{
            AgentControl, agent_clients::AgentClientService, clients::ClientRegistry,
        };
        use pontia_storage_sqlite::{connect_sqlite, run_migrations};
        use serde_json::json;
        let pool = connect_sqlite(&format!("sqlite://{}", root.path().join("db").display()))
            .await
            .unwrap();
        run_migrations(&pool).await.unwrap();
        pontia_agent_control::workspaces::upsert_canonical_workspace(
            &pool,
            root.path().canonicalize().unwrap().to_str().unwrap(),
            None,
        )
        .await
        .unwrap();
        let mut clients = ClientRegistry::default();
        clients.register(pontia_client_pi::registration());
        let app = AgentControl::builder(pool.clone(), root.path().into())
            .clients(clients.clone())
            .build();
        let service = AgentClientService::new(pool.clone(), clients);
        service.save("pi", "default", true).await.unwrap();
        let create = || async {
            let mut request: pontia_agent_control::CreateSessionRequest =
                serde_json::from_value(json!({"client_type":"pi","workspace":root.path()}))
                    .unwrap();
            request.runtime_environment.insert(
                "PATH".into(),
                format!("{}:/usr/bin:/bin", root.path().display()),
            );
            let result = app
                .session_commands()
                .create_session(request)
                .await
                .unwrap();
            let session = result.session.session_id;
            let command: String =
                sqlx::query_scalar("SELECT start_command FROM session_runtimes WHERE session_id=?")
                    .bind(&session)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            (session, command)
        };
        assert_eq!(create().await.1, "pi --approve");
        service.save("pi", "default", false).await.unwrap();
        assert!(matches!(
            app.session_commands()
                .create_session(serde_json::from_value(json!({"client_type":"pi"})).unwrap())
                .await,
            Err(pontia_core::Error::Conflict {
                code: "client_disabled",
                ..
            })
        ));
        service.delete("pi", "default").await.unwrap();
        assert!(matches!(
            app.session_commands()
                .create_session(serde_json::from_value(json!({"client_type":"pi"})).unwrap())
                .await,
            Err(pontia_core::Error::Conflict {
                code: "client_disabled",
                ..
            })
        ));
        service.save("pi", "default", true).await.unwrap();
        assert_eq!(create().await.1, "pi --approve");
        service.delete("pi", "default").await.unwrap();
        app.shutdown().notify();
        pool.close().await;
    });
}

fn launch_request(root: &Path, start_command: Option<String>) -> RuntimeStartRequest {
    RuntimeStartRequest {
        reasoning_effort: None,
        launch_mode: Default::default(),
        mode: Default::default(),
        model: None,
        runtime_id: None,
        session_id: "sess_launch".into(),
        client_type: "pi".into(),
        workspace: Some(root.display().to_string()),
        workspace_name: None,
        handle: None,
        start_command,
        environment: Default::default(),
    }
}

fn start_session(
    root: &Path,
    runtime: RuntimeStartRequest,
) -> pontia_core::Result<pontia_runtime::RuntimeStartResult> {
    launch_session(pontia_agent_control::clients::ClientLaunchRequest {
        root,
        runtime,
        restart_count: 0,
        reuse_pane: None,
        native_session_key: None,
        native_session_file: None,
    })
}

fn launch_session(
    request: pontia_agent_control::clients::ClientLaunchRequest<'_>,
) -> pontia_core::Result<pontia_runtime::RuntimeStartResult> {
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async move {
        let pool = pontia_storage_sqlite::connect_sqlite("sqlite::memory:").await?;
        pontia_storage_sqlite::run_migrations(&pool).await?;
        let events = pontia_agent_control::EventIngestService::for_projection_tests(pool);
        let session = pontia_client_pi::registration()
            .session
            .expect("Pi ClientSession");
        let result = if request.restart_count == 0 {
            session
                .provision(events, request.root, request.runtime)
                .await?
        } else {
            let target = pontia_agent_control::runtime::ControlTarget {
                session_id: request.runtime.session_id.clone(),
                runtime_id: request.runtime.runtime_id.clone(),
                control_runtime_role: Some(
                    pontia_client_pi::SPEC.adapter.control_runtime_role.unwrap(),
                ),
            };
            session
                .resume_with_runtime(events, &target, request)
                .await?
        };
        result.ok_or_else(|| pontia_core::Error::Domain("Pi launch returned no runtime".into()))
    })
}

#[test]
fn persistent_launch_directory_reapplies_steering() {
    use pontia_agent_control::client_contract::ClientConfiguration;

    let root = tempfile::tempdir().unwrap();
    let config = pontia_client_pi::config::PiConfiguration;
    let initialize = || {
        for file in config.private_directory_files() {
            file.install(root.path()).unwrap();
        }
    };
    initialize();
    let settings = root.path().join(".pi/settings.json");
    assert_eq!(
        std::fs::read_to_string(&settings).unwrap(),
        r#"{"steeringMode":"all"}"#
    );
    std::fs::write(&settings, r#"{"steeringMode":"one-at-a-time"}"#).unwrap();
    initialize();
    assert_eq!(
        std::fs::read_to_string(&settings).unwrap(),
        r#"{"steeringMode":"all"}"#
    );
}
