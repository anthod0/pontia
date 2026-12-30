use axum::{Json, Router, http::HeaderMap, routing::post};
use serde_json::{Value, json};
use std::process::Command;

#[tokio::test]
async fn profile_commands_use_the_local_bearer_token() {
    let root = tempfile::tempdir().unwrap();
    let (tx, mut requests) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().route(
        "/local/profiles",
        post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let tx = tx.clone();
            async move {
                assert_eq!(
                    headers["authorization"],
                    if body["session_id"].is_null() {
                        "Bearer local-token"
                    } else {
                        "Bearer bot-token"
                    }
                );
                tx.send(body).unwrap();
                Json(json!({"data":{"profiles":[{"profile_id":"review"}]}}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    std::fs::write(
        root.path().join("config.toml"),
        format!("bind_addr = '{addr}'\nexternal_api_token = 'local-token'\n"),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let cli = |args: &[&str], session: bool| {
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_pontia"));
        command
            .args(args)
            .env("PONTIA_HOME", root.path())
            .env_remove("PONTIA_EXTERNAL_API_TOKEN")
            .env_remove("PONTIA_SESSION_TOKEN")
            .env_remove("PONTIA_BOT_API_ADDR")
            .env_remove("PONTIA_SESSION_ID");
        if session {
            command
                .env("PONTIA_SESSION_TOKEN", "bot-token")
                .env("PONTIA_BOT_API_ADDR", addr.to_string())
                .env("PONTIA_SESSION_ID", "bot-session");
        }
        async move { command.output().await.unwrap() }
    };
    let target = json!({"profile_id":"review"});
    let client = json!({"client_type":"acp","client_key":"grok"});
    for (args, expected) in [
        (vec!["list"], json!({"action":"list"})),
        (vec!["clients"], json!({"action":"clients"})),
        (
            vec!["show", "--preset-id", "review"],
            json!({"action":"show","input":target}),
        ),
        (
            vec!["delete", "--preset-id", "review"],
            json!({"action":"delete","input":target}),
        ),
        (
            vec!["models", "--client", "acp/grok", "--refresh"],
            json!({"action":"models","input":{"client":client,"refresh":true}}),
        ),
        (
            vec!["models", "--client", "acp/grok"],
            json!({"action":"models","input":{"client":client}}),
        ),
        (
            vec![
                "create",
                "--preset-id",
                "review",
                "--name",
                "Review",
                "--description",
                "Check code",
                "--client",
                "acp/grok",
                "--model",
                "m",
                "--reasoning-effort",
                "high",
                "--system-prompt",
                "- Review changes",
                "--use-yolo",
            ],
            json!({"action":"create","input":{"profile_id":"review","name":"Review","description":"Check code","client":client,"model":"m","reasoning_effort":"high","system_prompt":"- Review changes","use_yolo":true}}),
        ),
        (
            vec![
                "update",
                "--preset-id",
                "review",
                "--clear-description",
                "--clear-system-prompt",
                "--clear-reasoning-effort",
                "--use-yolo",
                "false",
            ],
            json!({"action":"update","input":{"profile_id":"review","name":null,"description":null,"system_prompt":null,"client":null,"model":null,"clear_description":true,"clear_system_prompt":true,"reasoning_effort":null,"clear_reasoning_effort":true,"use_yolo":false}}),
        ),
    ] {
        let args = [&["preset"][..], &args[..]].concat();
        let output = cli(&args, false).await;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if args[1] == "list" {
            assert_eq!(
                String::from_utf8(output.stdout).unwrap(),
                "presets:\n  -\n    preset id: review\n"
            );
        }
        assert_eq!(
            requests.recv().await.unwrap(),
            json!({"session_id":null,"command":expected})
        );
    }
    for session in [false, true] {
        let output = cli(&["preset", "--json", "list"], session).await;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap(),
            json!({"profiles":[{"profile_id":"review"}]})
        );
        assert_eq!(
            requests.recv().await.unwrap(),
            json!({"session_id":session.then_some("bot-session"),"command":{"action":"list"}})
        );
    }
    server.abort();
}

#[test]
fn profile_templates_work_offline_without_a_session() {
    let root = tempfile::tempdir().unwrap();
    let cli = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_pontia"))
            .args(args)
            .env("PONTIA_HOME", root.path())
            .env_remove("PONTIA_SESSION_ID")
            .env_remove("PONTIA_EXTERNAL_API_TOKEN")
            .env("PONTIA_AUTH_ORIGIN", "https://127.0.0.1:1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stderr.is_empty());
        String::from_utf8(output.stdout).unwrap()
    };
    assert!(cli(&["preset", "templates"]).starts_with("# Agent Preset Templates\n"));
    assert_eq!(
        cli(&["preset", "templates", "--json"]),
        include_str!("../../../assets/agent-profile-templates.json")
    );
    for args in [vec!["preset", "-h"], vec!["preset", "create", "-h"]] {
        assert!(cli(&args).contains("pontia preset templates"));
    }
}
