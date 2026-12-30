use pontia_core::delivery::{DeliveryOutcome, DeliveryTarget, TargetDispatcher};
use serde_json::{Value, json};
use std::net::SocketAddr;

#[derive(Clone)]
struct Dispatcher;
impl TargetDispatcher for Dispatcher {
    async fn dispatch(&self, target: &DeliveryTarget, input: &str) -> DeliveryOutcome {
        assert_eq!(target, &DeliveryTarget::bot_topic("b", "t"));
        assert!(input.contains(r#"event="test""#));
        DeliveryOutcome::Delivered
    }
}

#[tokio::test]
async fn manages_topic_rules_and_transfers_to_a_session() {
    let root = tempfile::tempdir().unwrap();
    let db = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
        .await
        .unwrap();
    pontia_storage_sqlite::run_migrations(&db).await.unwrap();
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref,session_token) VALUES
 ('s','pi','idle',NULL,NULL,'pst_v1_s'),
 ('topic','pi','busy','bot','topic:b:t:00000000-0000-0000-0000-000000000002','pst_v1_topic');
 INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('b','Bot','pi','default','test');
 INSERT INTO bot_topics(id,bot_id,title,session_ref) VALUES ('t','b','Topic','topic:b:t:00000000-0000-0000-0000-000000000002');").execute(&db).await.unwrap();
    let control =
        pontia_agent_control::AgentControl::builder(db.clone(), root.path().into()).build();
    let app = pontia_application::AppState::builder(control.clone())
        .external_api_token(Some("admin".into()))
        .build();
    let bots = pontia_bot::conversation::ConversationService::new(
        control.clone(),
        Some(root.path().into()),
        vec![],
    );
    let service = pontia_trigger::TriggerService::new(control.clone())
        .with_secrets(std::sync::Arc::new(pontia_trigger::FileSecrets::new(
            root.path(),
        )))
        .with_webhooks(
            std::sync::Arc::new(TestRoutes),
            tokio::sync::watch::channel(false).1,
        );
    let router = pontia_http::HttpEntrypoints::new(
        app.clone().into(),
        pontia_http::trigger_dashboard_router(
            1234,
            app.clone(),
            service.clone(),
            bots.clone(),
            Dispatcher,
        ),
        pontia_http::trigger_local_router(app, service, bots.clone(), Dispatcher),
        pontia_schedule::ScheduleService::new(control),
        bots,
    )
    .local_http();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    std::fs::write(
        root.path().join("config.toml"),
        format!("bind_addr = '{addr}'\nexternal_api_token = 'admin'\n"),
    )
    .unwrap();
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    let catalog = tokio::process::Command::new(env!("CARGO_BIN_EXE_pontia"))
        .args(["trigger", "catalog"])
        .env("PONTIA_HOME", root.path())
        .env("PONTIA_SESSION_TOKEN", "pst_v1_topic")
        .env("PONTIA_BOT_API_ADDR", addr.to_string())
        .output()
        .await
        .unwrap();
    assert_eq!(catalog.stdout, b"trigger:load available\ntrigger:path_watch available\ntrigger:rss available\ntrigger:webhook available\ntrigger:github available\ntrigger:stripe available\ntrigger:linear available\ntrigger:paddle available\ntrigger:sentry available\ntrigger:shopify available\ntrigger:x_stream available\n");
    let run = async |topic: bool, args: &[&str]| {
        let mut cmd = tokio::process::Command::new(env!("CARGO_BIN_EXE_pontia"));
        cmd.arg("trigger")
            .args(args)
            .arg("--json")
            .env("PONTIA_HOME", root.path())
            .env_remove("PONTIA_EXTERNAL_API_TOKEN")
            .env_remove("PONTIA_SESSION_TOKEN")
            .env_remove("PONTIA_BOT_API_ADDR");
        if topic {
            cmd.env("PONTIA_SESSION_TOKEN", "pst_v1_topic")
                .env("PONTIA_BOT_API_ADDR", addr.to_string())
                .env("PONTIA_BOT_ID", "b")
                .env("PONTIA_SESSION_ID", "topic")
                .env("PONTIA_BOT_TOPIC_ID", "t");
        }
        let result = cmd.output().await.unwrap();
        for output in [&result.stdout, &result.stderr] {
            assert!(!String::from_utf8_lossy(output).contains("private-file-token"));
        }
        result
    };
    let cli = async |topic: bool, args: &[&str]| -> Value {
        let result = run(topic, args).await;
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        if let Ok(secret) = std::fs::read_to_string(root.path().join("trigger-secrets/deploy")) {
            for output in [&result.stdout, &result.stderr] {
                assert!(!String::from_utf8_lossy(output).contains(&secret));
            }
        }
        serde_json::from_slice(&result.stdout).unwrap()
    };
    let created = cli(
        true,
        &[
            "create",
            "--name",
            "Load",
            "--source",
            "system-load",
            "--cpu",
            "90",
            "--memory",
            "80",
            "--notify-on-recovery",
        ],
    )
    .await;
    let id = created.as_str().unwrap();
    assert_eq!(
        cli(
            true,
            &["list", "--topic-id", "t", "--source", "system-load"]
        )
        .await[0]["trigger_id"],
        id
    );
    cli(
        true,
        &["update", id, "--cpu", "95", "--notify-on-recovery", "false"],
    )
    .await;
    let row = cli(true, &["show", id]).await;
    assert_eq!(row["source_config"]["memory_percent"], 80.);
    assert_eq!(row["source_config"]["cpu_percent"], 95.);
    assert_eq!(row["source_config"]["notify_on_recovery"], false);
    sqlx::query(
        "UPDATE triggers SET source_state=json_object('phase','pending') WHERE trigger_id=?",
    )
    .bind(id)
    .execute(&db)
    .await
    .unwrap();
    cli(true, &["update", id, "--interval", "30"]).await;
    let updated = cli(true, &["show", id]).await;
    assert_eq!(updated["phase"], "pending");
    assert_eq!(updated["poll_interval_sec"], 30);
    cli(true, &["disable", id]).await;
    assert_eq!(cli(true, &["test", id]).await["dry_run"], true);
    assert_eq!(cli(true, &["events", id]).await, json!([]));
    let sent = cli(true, &["test", id, "--send"]).await;
    assert_eq!(sent["event"]["delivery_status"], "delivered");
    assert_eq!(
        cli(true, &["events", id, "--limit", "1"]).await[0],
        sent["event"]
    );
    cli(false, &["update", id, "--session-id", "s", "--enable"]).await;
    assert_eq!(cli(true, &["list"]).await, json!([]));
    assert_eq!(cli(false, &["show", id]).await["enabled"], true);
    cli(false, &["disable", id]).await;
    cli(false, &["enable", id]).await;
    cli(false, &["delete", id]).await;
    assert_eq!(cli(false, &["list"]).await, json!([]));
    let list_names = async || {
        let result = tokio::process::Command::new(env!("CARGO_BIN_EXE_pontia"))
            .args(["trigger", "secret", "list"])
            .env("PONTIA_HOME", root.path())
            .env("PONTIA_SESSION_TOKEN", "pst_v1_s")
            .env("PONTIA_BOT_API_ADDR", addr.to_string())
            .output()
            .await
            .unwrap();
        assert!(result.status.success());
        assert!(result.stderr.is_empty());
        String::from_utf8(result.stdout).unwrap()
    };
    assert_eq!(list_names().await, "");
    assert_eq!(cli(true, &["secret", "list"]).await, json!([]));
    let file = root.path().join("X_Bearer.secret.txt");
    std::fs::write(&file, "private-file-token \r\n\n").unwrap();
    let path = file.to_str().unwrap();
    let created = cli(
        true,
        &[
            "create",
            "--source",
            "webhook",
            "--name",
            "Imported",
            "--secret-file",
            path,
        ],
    )
    .await;
    let id = created.as_str().unwrap();
    let row = cli(true, &["show", id]).await;
    let name = row["source_config"]["auth"]["secret_name"]
        .as_str()
        .unwrap();
    assert_generated_name(name, "x-bearer");
    let store = root.path().join("trigger-secrets");
    assert_eq!(
        std::fs::read_to_string(store.join(name)).unwrap(),
        "private-file-token "
    );
    cli(
        true,
        &["update", id, "--secret-file", path, "--secret", "manual"],
    )
    .await;
    let row = cli(true, &["show", id]).await;
    assert_eq!(row["source_config"]["auth"]["secret_name"], "manual");
    assert_eq!(
        std::fs::read_to_string(store.join("manual")).unwrap(),
        "private-file-token "
    );
    assert_eq!(list_names().await, format!("manual\n{name}\n"));
    assert_eq!(
        cli(true, &["secret", "list"]).await,
        json!(["manual", name])
    );
    for invalid in [
        None,
        Some(&b"\r\n"[..]),
        Some(&b"private-file-token\xff"[..]),
    ] {
        let bad = root.path().join("invalid");
        if let Some(bytes) = invalid {
            std::fs::write(&bad, bytes).unwrap();
        }
        let result = run(
            true,
            &[
                "update",
                id,
                "--secret-file",
                bad.to_str().unwrap(),
                "--secret",
                "bad",
            ],
        )
        .await;
        assert!(!result.status.success());
        assert!(!store.join("bad").exists());
    }
    assert!(
        !run(
            true,
            &["update", id, "--secret-file", path, "--secret", "manual"]
        )
        .await
        .status
        .success()
    );
    assert_eq!(
        cli(true, &["show", id]).await["source_config"],
        row["source_config"]
    );
    cli(true, &["delete", id]).await;
    let created = cli(
        false,
        &[
            "create",
            "--name",
            "Deploy",
            "--source",
            "webhook",
            "--preset",
            "generic",
            "--auth-mode",
            "hmac-sha256",
            "--generate-secret",
            "deploy",
            "--bot-id",
            "b",
            "--topic-id",
            "t",
        ],
    )
    .await;
    let id = created.as_str().unwrap();
    let basic = cli(
        false,
        &[
            "create",
            "--name",
            "Build",
            "--source",
            "webhook",
            "--auth-mode",
            "basic-auth",
            "--basic-username",
            "ci",
            "--secret",
            "deploy",
            "--bot-id",
            "b",
        ],
    )
    .await;
    let basic_id = basic.as_str().unwrap();
    assert_eq!(
        cli(false, &["show", basic_id]).await["source_config"]["auth"],
        json!({"mode":"basic_auth","secret_name":"deploy","username":"ci"})
    );
    cli(false, &["delete", basic_id]).await;
    let token = cli(
        false,
        &[
            "create",
            "--name",
            "Release",
            "--source",
            "webhook",
            "--auth-mode",
            "header-token",
            "--token-header",
            "Authorization",
            "--token-prefix",
            "Bearer ",
            "--secret",
            "deploy",
            "--bot-id",
            "b",
        ],
    )
    .await;
    let token_id = token.as_str().unwrap();
    assert_eq!(
        cli(false, &["show", token_id]).await["source_config"]["auth"],
        json!({"mode":"header_token","secret_name":"deploy","header":"Authorization","prefix":"Bearer "})
    );
    cli(false, &["delete", token_id]).await;
    let secret = std::fs::read_to_string(root.path().join("trigger-secrets/deploy")).unwrap();
    pontia_trigger::FileSecrets::new(root.path())
        .generate("linear-key")
        .unwrap();
    let linear = cli(
        false,
        &[
            "create", "--name", "Issues", "--source", "linear", "--secret", "deploy", "--bot-id",
            "b",
        ],
    )
    .await;
    let linear_id = linear.as_str().unwrap();
    assert_eq!(
        cli(false, &["list", "--source", "linear"]).await[0]["trigger_id"],
        linear_id
    );
    cli(
        false,
        &[
            "update",
            linear_id,
            "--secret",
            "linear-key",
            "--name",
            "Linear",
        ],
    )
    .await;
    let shown = cli(false, &["show", linear_id]).await;
    assert_eq!(shown["name"], "Linear");
    assert_eq!(shown["source_config"], json!({"secret_name":"linear-key"}));
    assert!(shown["webhook"]["hook_url"].is_string());
    assert!(
        cli(false, &["test", linear_id]).await["preview"]["message"]
            .as_str()
            .unwrap()
            .contains("ENG-42")
    );
    for (filename, prefix) in [
        ("secret.txt", "linear"),
        ("my_token", "my-token"),
        ("X_API.Key", "x-api-key"),
        ("apisecret.txt", "api"),
    ] {
        let file = root.path().join(filename);
        std::fs::write(&file, "private-file-token").unwrap();
        cli(
            false,
            &["update", linear_id, "--secret-file", file.to_str().unwrap()],
        )
        .await;
        let row = cli(false, &["show", linear_id]).await;
        let name = row["source_config"]["secret_name"].as_str().unwrap();
        assert_generated_name(name, prefix);
        assert_eq!(
            std::fs::read_to_string(store.join(name)).unwrap(),
            "private-file-token"
        );
    }
    cli(false, &["delete", linear_id]).await;
    let plain = tokio::process::Command::new(env!("CARGO_BIN_EXE_pontia"))
        .args(["trigger", "show", id])
        .env("PONTIA_HOME", root.path())
        .env_remove("PONTIA_EXTERNAL_API_TOKEN")
        .env_remove("PONTIA_SESSION_TOKEN")
        .output()
        .await
        .unwrap();
    assert!(plain.status.success());
    assert!(String::from_utf8_lossy(&plain.stdout).contains("curl -i"));
    assert!(!String::from_utf8_lossy(&plain.stdout).contains(&secret));
    let row = cli(true, &["show", id]).await;
    assert_eq!(row["source_config"]["auth"]["secret_name"], "deploy");
    let sample = root.path().join("sample.json");
    std::fs::write(&sample, r#"{"env":"production"}"#).unwrap();
    let preview = cli(
        true,
        &[
            "test",
            id,
            "--event",
            "deploy.failed",
            "--payload-file",
            sample.to_str().unwrap(),
        ],
    )
    .await;
    assert!(
        preview["preview"]["evaluation"]["text"]
            .as_str()
            .unwrap()
            .contains("Event: deploy.failed")
    );
    assert_eq!(
        cli(true, &["test", id, "--send"]).await["event"]["event_kind"],
        "test"
    );
    let sentry = cli(
        true,
        &[
            "create", "--name", "Errors", "--source", "sentry", "--secret", "deploy",
        ],
    )
    .await;
    let sentry_id = sentry.as_str().unwrap();
    let sentry_row = cli(true, &["show", sentry_id]).await;
    assert_eq!(sentry_row["enabled"], true);
    assert_eq!(sentry_row["source_config"], json!({"secret_name":"deploy"}));
    let key = root.path().join("sentry.secret.txt");
    std::fs::write(&key, "private-file-token").unwrap();
    cli(
        false,
        &["update", sentry_id, "--secret-file", key.to_str().unwrap()],
    )
    .await;
    let listed = cli(true, &["list", "--source", "sentry"]).await;
    assert_eq!(listed[0]["trigger_id"], sentry_id);
    assert_generated_name(
        listed[0]["source_config"]["secret_name"].as_str().unwrap(),
        "sentry",
    );
    let preview = cli(true, &["test", sentry_id]).await;
    assert!(
        preview["preview"]["evaluation"]["text"]
            .as_str()
            .unwrap()
            .contains("Sentry webhook")
    );
    let comment = root.path().join("comment.json");
    std::fs::write(
        &comment,
        r#"{"action":"updated","data":{"comment":"Investigating"}}"#,
    )
    .unwrap();
    let sent = cli(
        true,
        &[
            "test",
            sentry_id,
            "--event",
            "comment",
            "--payload-file",
            comment.to_str().unwrap(),
            "--send",
        ],
    )
    .await;
    assert_eq!(sent["event"]["delivery_status"], "delivered");
    let text = sent["event"]["payload"]["text"].as_str().unwrap();
    for field in [
        "Resource: comment",
        "Action: updated",
        "Comment: Investigating",
    ] {
        assert!(text.contains(field), "{text}");
    }
    let rotated = cli(true, &["webhook", "rotate", sentry_id]).await;
    let old_url = sentry_row["webhook"]["hook_url"].as_str().unwrap();
    let new_url = rotated["webhook"]["hook_url"].as_str().unwrap();
    assert_ne!(old_url, new_url);
    assert_eq!(
        cli(true, &["show", sentry_id]).await["webhook"]["hook_url"],
        new_url
    );
    cli(true, &["delete", sentry_id]).await;
    assert_eq!(cli(true, &["list", "--source", "sentry"]).await, json!([]));
    let shopify = cli(
        true,
        &[
            "create", "--name", "Store", "--source", "shopify", "--secret", "deploy",
        ],
    )
    .await;
    let shopify_id = shopify.as_str().unwrap();
    let product = root.path().join("product.json");
    std::fs::write(&product, r#"{"title":"Bag"}"#).unwrap();
    let preview = cli(
        true,
        &[
            "test",
            shopify_id,
            "--event",
            "products/create",
            "--payload-file",
            product.to_str().unwrap(),
        ],
    )
    .await;
    let text = preview["preview"]["evaluation"]["text"].as_str().unwrap();
    assert!(text.contains("products/create") && text.contains("Title: Bag"));
    cli(true, &["delete", shopify_id]).await;
    let paddle = cli(
        true,
        &[
            "create", "--name", "Billing", "--source", "paddle", "--secret", "deploy",
        ],
    )
    .await;
    let pid = paddle.as_str().unwrap();
    assert!(cli(true, &["show", pid]).await["webhook"]["hook_url"].is_string());
    pontia_trigger::FileSecrets::new(root.path())
        .import("billing", b"test")
        .unwrap();
    cli(true, &["update", pid, "--secret", "billing"]).await;
    assert_eq!(
        cli(true, &["list", "--source", "paddle"]).await[0]["source_config"],
        json!({"secret_name":"billing"})
    );
    let preview = cli(true, &["test", pid]).await;
    let text = preview["preview"]["evaluation"]["text"].as_str().unwrap();
    for field in [
        "transaction.completed",
        "evt_example",
        "occurred_at",
        "txn_example",
        "completed",
        "2500",
        "USD",
        "ctm_example",
    ] {
        assert!(text.contains(field));
    }
    let paddle_sample = root.path().join("paddle.json");
    std::fs::write(
        &paddle_sample,
        r#"{"event_type":"customer.created","data":{"id":"ctm_123"}}"#,
    )
    .unwrap();
    let sent = cli(
        true,
        &[
            "test",
            pid,
            "--payload-file",
            paddle_sample.to_str().unwrap(),
            "--send",
        ],
    )
    .await;
    assert_eq!(sent["event"]["delivery_status"], "delivered");
    assert!(
        sent["event"]["payload"]["text"]
            .as_str()
            .unwrap()
            .contains("ctm_123")
    );
    cli(true, &["delete", pid]).await;
    for source in ["webhook", "linear", "paddle", "sentry", "shopify"] {
        let pending = cli(true, &["create", "--name", "Pending", "--source", source]).await;
        let id = pending.as_str().unwrap();
        let row = cli(true, &["show", id]).await;
        assert_eq!(row["enabled"], false);
        assert!(row["webhook"]["hook_url"].is_string());
        cli(true, &["update", id, "--secret", "deploy", "--enable"]).await;
        assert_eq!(cli(true, &["show", id]).await["enabled"], true);
        cli(true, &["delete", id]).await;
    }
    let stripe = cli(
        true,
        &[
            "create",
            "--name",
            "Payments",
            "--source",
            "stripe",
            "--disabled",
        ],
    )
    .await;
    let sid = stripe.as_str().unwrap();
    assert!(cli(true, &["show", sid]).await["webhook"]["hook_url"].is_string());
    cli(true, &["update", sid, "--secret", "deploy", "--enable"]).await;
    assert_eq!(
        cli(true, &["list", "--source", "stripe"]).await[0]["source_config"],
        json!({"secret_name":"deploy"})
    );
    assert!(
        cli(true, &["test", sid]).await["preview"]["evaluation"]["text"]
            .as_str()
            .unwrap()
            .contains("payment_intent.succeeded")
    );
    std::fs::write(
        &sample,
        r#"{"type":"arbitrary.new","id":"evt_1","livemode":true}"#,
    )
    .unwrap();
    assert!(
        cli(
            true,
            &["test", sid, "--payload-file", sample.to_str().unwrap()]
        )
        .await["preview"]["evaluation"]["text"]
            .as_str()
            .unwrap()
            .contains("arbitrary.new")
    );
    cli(true, &["delete", sid]).await;
    let stream = cli(
        true,
        &[
            "create", "--name", "X", "--source", "x-stream", "--secret", "deploy", "--rule",
            "pontia",
        ],
    )
    .await;
    let stream_id = stream.as_str().unwrap();
    cli(
        true,
        &["update", stream_id, "--rule", "from:username -is:retweet"],
    )
    .await;
    let streams = cli(true, &["list", "--source", "x-stream"]).await;
    assert_eq!(
        streams[0]["source_config"],
        json!({"secret_name":"deploy","rule":"from:username -is:retweet"})
    );
    assert_eq!(
        cli(true, &["test", stream_id, "--send"]).await["event"]["delivery_status"],
        "delivered"
    );
    let file = root.path().join("secret.txt");
    cli(
        false,
        &["update", stream_id, "--secret-file", file.to_str().unwrap()],
    )
    .await;
    let stream = cli(false, &["show", stream_id]).await;
    assert_generated_name(
        stream["source_config"]["secret_name"].as_str().unwrap(),
        "x-stream",
    );
    assert_eq!(stream["source_config"]["rule"], "from:username -is:retweet");
    cli(true, &["delete", stream_id]).await;
    let rotated = cli(true, &["webhook", "rotate", id]).await;
    assert_ne!(rotated["webhook"]["hook_id"], row["webhook"]["hook_id"]);
    assert_eq!(cli(true, &["github", "apps"]).await, json!([]));
    sqlx::query("INSERT INTO github_apps(app_record_id,github_app_id,slug,name,owner_login,owner_type,html_url,secret_name,hook_id,hook_url)
        VALUES ('demo',1,'demo','Demo','org','Organization','https://github.com/apps/demo','demo',?,'https://cloud.test/api/hooks/route-secret')")
        .bind(uuid::Uuid::now_v7().to_string()).execute(&db).await.unwrap();
    let store = pontia_trigger::FileSecrets::github_apps(root.path());
    store.import("demo", b"hook").unwrap();
    store.import("demo.pem", b"test-key").unwrap();
    let apps = cli(true, &["github", "apps"]).await;
    assert_eq!(apps[0]["app_record_id"], "demo");
    assert!(!apps.to_string().contains("route-secret"));
    let created = cli(
        true,
        &[
            "create",
            "--source",
            "github",
            "--name",
            "CI",
            "--event",
            "workflow_run",
            "--repo",
            "org/project",
            "--branch",
            "main",
            "--conclusion",
            "failure",
        ],
    )
    .await;
    let id = created.as_str().unwrap();
    assert_eq!(
        cli(true, &["list", "--source", "github"]).await[0]["trigger_id"],
        id
    );
    cli(
        true,
        &[
            "update",
            id,
            "--branch",
            "dev",
            "--match",
            "any",
            "--ignore-bots",
            "false",
        ],
    )
    .await;
    let rule = cli(true, &["show", id]).await;
    assert_eq!(
        rule["source_config"],
        json!({"app_id":"demo","events":["workflow_run"],"filters":{"repos":["org/project"],"branches":["dev"],"conclusions":["failure"],"match_mode":"any","ignore_bots":false}})
    );
    let preview = cli(
        true,
        &[
            "test",
            id,
            "--event",
            "workflow_run",
            "--payload-file",
            sample.to_str().unwrap(),
        ],
    )
    .await;
    assert_eq!(preview["preview"]["evaluation"]["matched"], false);
    assert!(cli(false, &["github", "rotate", "demo"]).await["webhook"]["hook_url"].is_string());
    for (args, reason) in [
        (vec!["catalog", "--query", "github"], "unexpected argument"),
        (vec!["github", "unlink", "demo"], "app_in_use"),
        (vec!["github", "rotate", "demo"], "administrator"),
        (vec!["github", "refresh", "demo"], "administrator"),
        (
            vec![
                "create", "--name", "bad", "--source", "github", "--cpu", "70", "--bot-id", "b",
            ],
            "Load options",
        ),
        (
            vec![
                "create", "--name", "bad", "--source", "github", "--bot-id", "b",
            ],
            "--event",
        ),
        (
            vec!["create", "--name", "bad", "--event", "push"],
            "--source github",
        ),
    ] {
        let mut cmd = tokio::process::Command::new(env!("CARGO_BIN_EXE_pontia"));
        cmd.arg("trigger")
            .args(args)
            .env("PONTIA_HOME", root.path())
            .env_remove("PONTIA_SESSION_TOKEN")
            .env_remove("PONTIA_EXTERNAL_API_TOKEN");
        if reason == "administrator" {
            cmd.env("PONTIA_SESSION_TOKEN", "pst_v1_topic")
                .env("PONTIA_BOT_API_ADDR", addr.to_string());
        }
        let result = cmd.output().await.unwrap();
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(reason),
            "{result:?}"
        );
    }
    cli(false, &["github", "unlink", "demo", "--force"]).await;
    assert_eq!(cli(true, &["show", id]).await["enabled"], false);
    let feed = cli(
        true,
        &[
            "create",
            "--name",
            "News",
            "--source",
            "rss",
            "--url",
            "https://example.org/feed",
            "--keyword",
            "Release",
        ],
    )
    .await;
    let feed = feed.as_str().unwrap();
    let shown = cli(true, &["show", feed]).await;
    assert_eq!(shown["poll_interval_sec"], 900);
    assert_eq!(shown["source_config"]["keyword"], "Release");
    assert!(
        !run(true, &["update", feed, "--interval", "299"])
            .await
            .status
            .success()
    );
    cli(
        true,
        &["update", feed, "--interval", "300", "--keyword", ""],
    )
    .await;
    let shown = cli(true, &["show", feed]).await;
    assert_eq!(shown["source_config"]["url"], "https://example.org/feed");
    assert!(shown["source_config"]["keyword"].is_null());
    assert_eq!(shown["poll_interval_sec"], 300);
    let watch = cli(
        true,
        &[
            "create",
            "--name",
            "Reports",
            "--source",
            "path-watch",
            "--path",
            root.path().to_str().unwrap(),
            "--extension",
            ".csv",
        ],
    )
    .await;
    let watch = watch.as_str().unwrap();
    cli(
        true,
        &[
            "update",
            watch,
            "--filename",
            "report.csv",
            "--interval",
            "10",
        ],
    )
    .await;
    let shown = cli(true, &["show", watch]).await;
    assert_eq!(
        shown["source_config"],
        json!({"path":root.path(),"extension":"csv","filename":"report.csv"})
    );
    assert_eq!(shown["poll_interval_sec"], 10);
    server.abort();
}

#[test]
fn invalid_thresholds_are_rejected_before_sending_a_partial_rule() {
    for threshold in ["NaN", "inf", "0", "101"] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_pontia"))
            .args([
                "trigger", "create", "--name", "Invalid", "--memory", "80", "--cpu", threshold,
            ])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2));
    }
}

struct TestRoutes;
impl pontia_trigger::WebhookRoutes for TestRoutes {
    fn create_route(&self, hook: uuid::Uuid) -> pontia_trigger::sampler::Task<'_, String> {
        Box::pin(async move { Ok(format!("https://cloud.test/api/hooks/route-{hook}")) })
    }
    fn delete_route(&self, _: uuid::Uuid) -> pontia_trigger::sampler::Task<'_, ()> {
        Box::pin(async { Ok(()) })
    }
}

fn assert_generated_name(name: &str, prefix: &str) {
    let (stem, suffix) = name.rsplit_once('-').unwrap();
    assert_eq!(stem, prefix);
    assert_eq!(suffix.len(), 4);
    assert!(
        suffix
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
}

#[test]
fn sentry_help_covers_setup_samples_and_rotation() {
    for (command, examples) in [
        ("create", &["--source sentry --secret sentry-key"][..]),
        (
            "test",
            &[
                "sentry-hook-resource",
                "--event issue --payload-file issue.json",
            ],
        ),
        ("webhook rotate", &["Sentry"]),
    ] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_pontia"))
            .arg("trigger")
            .args(command.split_whitespace())
            .arg("--help")
            .output()
            .unwrap();
        assert!(result.status.success());
        let help = String::from_utf8(result.stdout).unwrap();
        for example in examples {
            assert!(help.contains(example), "{command}: {help}");
        }
    }
}
