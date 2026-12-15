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
    let control = pontia_agent_control::AgentControl::builder(db, root.path().into()).build();
    let app = pontia_application::AppState::builder(control.clone())
        .external_api_token(Some("admin".into()))
        .build();
    let bots = pontia_bot::conversation::ConversationService::new(
        control.clone(),
        Some(root.path().into()),
        vec![],
    );
    let router = pontia_http::local_router(pontia_http::trigger_local_router(
        app,
        pontia_trigger::TriggerService::new(control),
        bots,
        Dispatcher,
    ));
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
    let cli = async |topic: bool, args: &[&str]| -> Value {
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
        assert!(
            result.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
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
