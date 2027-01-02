use std::{
    fs,
    process::{Command, Stdio},
};

#[test]
fn incomplete_registration_parameters_are_rejected_before_configuration_changes() {
    for args in [
        vec![
            "remote",
            "enable",
            "--edge",
            "0195e7c1-1b22-7c33-9d44-123456789abc",
        ],
        vec!["remote", "enable", "--name", "Agent device"],
    ] {
        let root = tempfile::tempdir().unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_pontia"))
            .args(args)
            .env("PONTIA_HOME", root.path())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }
}

#[test]
fn noninteractive_remote_commands_require_login() {
    for args in [
        vec!["remote", "edges"],
        vec![
            "remote",
            "enable",
            "--edge",
            "0195e7c1-1b22-7c33-9d44-123456789abc",
            "--name",
            "Agent device",
        ],
    ] {
        let root = tempfile::tempdir().unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_pontia"))
            .args(args)
            .env("PONTIA_HOME", root.path())
            .env(
                "PONTIA_AUTH_ORIGIN",
                "https://must-not-be-requested.invalid",
            )
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }
}

#[test]
fn noninteractive_preflight_does_not_create_configuration() {
    let home = tempfile::tempdir().unwrap();
    let token =
        "ptr_v1_0199791c-6600-7000-8000-000000000001_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    fs::write(
        home.path().join("auth.json"),
        serde_json::json!({"token":token}).to_string(),
    )
    .unwrap();
    for command in ["edit", "enable"] {
        for json in [true, false] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_pontia"));
            cmd.args(["remote", command]);
            if json {
                cmd.arg("--json");
            }
            let output = cmd
                .env("PONTIA_HOME", home.path())
                .stdin(Stdio::null())
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(1));
            let error = if json {
                let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(value["saved"], false);
                value["error"].as_str().unwrap().to_owned()
            } else {
                String::from_utf8(output.stderr).unwrap()
            };
            assert!(
                error.contains("--edge") && error.contains("--name"),
                "{error}"
            );
            assert!(!home.path().join("config.toml").exists());
        }
    }
}

#[test]
fn disabled_status_and_noop_disable_return_one_json_object() {
    let home = tempfile::tempdir().unwrap();
    for args in [["--json", "status"], ["disable", "--json"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_pontia"))
            .arg("remote")
            .args(args)
            .env("PONTIA_HOME", home.path())
            .env_remove("PONTIA_EXTERNAL_API_TOKEN")
            .output()
            .unwrap();
        assert!(output.status.success());
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        if args[1] == "status" {
            assert_eq!(value["status"], "disabled");
            assert_eq!(value["home"], home.path().to_str().unwrap());
            assert_eq!(value["tunnel_protocol"], "unknown");
        } else {
            assert_eq!(value["result"], "unchanged");
            assert_eq!(value["restart"], "not_required");
        }
    }
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn status_reports_only_the_tunnel_for_the_selected_home() {
    use std::io::{Read, Write};
    let home = tempfile::tempdir().unwrap();
    for (matches, protocol) in [(true, "mux-v1"), (true, "h2-v1"), (false, "unknown")] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        fs::write(
            home.path().join("config.toml"),
            format!(
                "bind_addr = '{}'\nexternal_api_token = 'test-only'\n",
                listener.local_addr().unwrap()
            ),
        )
        .unwrap();
        let body = serde_json::json!({"home":if matches {home.path().to_str().unwrap()} else {"/other"}, "protocol":if matches {protocol} else {"mux-v1"}, "connected":true}).to_string();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 2048];
            let count = stream.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..count]);
            assert!(request.starts_with("GET /local/remote/status "));
            assert!(request.contains("Bearer test-only"));
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let output = Command::new(env!("CARGO_BIN_EXE_pontia"))
            .args(["remote", "status", "--json"])
            .env("PONTIA_HOME", home.path())
            .env_remove("PONTIA_EXTERNAL_API_TOKEN")
            .output()
            .unwrap();
        assert!(output.status.success());
        let status: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(status["tunnel_protocol"], protocol);
        assert_eq!(
            status["tunnel_state"],
            if matches { "connected" } else { "unknown" }
        );
        assert!(!status.to_string().contains("test-only"));
        server.join().unwrap();
    }
}
