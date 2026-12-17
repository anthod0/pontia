use super::*;
use axum::{
    Json as HttpJson, Router,
    body::Body,
    http::{HeaderMap, Uri},
    routing::get,
};
use futures_util::{StreamExt, stream};
use tokio::{
    net::TcpListener,
    sync::mpsc,
    time::{Instant, timeout},
};

#[test]
fn disconnect_delays() {
    let mut b = Backoff::default();
    assert_eq!(b.next(Disconnect::Operational), Duration::ZERO);
    for n in 1..=67 {
        assert_eq!(
            b.next(Disconnect::Tcp),
            Duration::from_millis((250 * n).min(16000))
        )
    }
    for seconds in [5, 10, 20, 40, 80, 160, 320, 320] {
        assert_eq!(b.next(Disconnect::Http), Duration::from_secs(seconds))
    }
    for (hint, seconds) in [(0, 60), (150, 150), (0, 240)] {
        assert_eq!(
            b.next(Disconnect::Limited(hint)),
            Duration::from_secs(seconds)
        )
    }
}

async fn server(router: Router) -> String {
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = socket.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(socket, router).await.unwrap() });
    format!("http://{addr}/stream")
}

async fn setup() -> (tempfile::TempDir, TriggerService, Rules) {
    let db = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    pontia_storage_sqlite::run_migrations(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES('b','B','c','k','m')",
    )
    .execute(&db)
    .await
    .unwrap();
    let root = tempfile::tempdir().unwrap();
    let secrets = FileSecrets::new(root.path());
    secrets.import("key", b"mock-token").unwrap();
    secrets.import("alias", b"mock-token").unwrap();
    let service = TriggerService::with_sampler(db, Arc::new(sampler::HostLoadSampler))
        .with_secrets(Arc::new(secrets));
    let mut rules = Rules::new();
    for rule in ["pontia", "lang:en", "from:someone"] {
        let cfg = Config {
            secret_name: if rule == "lang:en" { "alias" } else { "key" }.into(),
            rule: rule.into(),
        };
        let id = service
            .create_source(
                "x_stream",
                CreateTrigger {
                    name: "X".into(),
                    source_config: json!(cfg),
                    action_config: ActionConfig::default(),
                    target: DeliveryTarget::bot("b"),
                    disabled: false,
                    poll_interval_sec: None,
                    cooldown_sec: Some(60),
                },
            )
            .await
            .unwrap();
        rules.insert(id, cfg);
    }
    (root, service, rules)
}

#[tokio::test]
async fn idle_worker_waits_for_changes_and_shutdown() {
    struct MissingSecrets(mpsc::UnboundedSender<()>);
    impl TriggerSecretStore for MissingSecrets {
        fn read_secret(&self, _: &str) -> Result<Vec<u8>> {
            self.0.send(()).unwrap();
            Ok(Vec::new())
        }
        fn exists(&self, _: &str) -> Result<bool> {
            Ok(true)
        }
    }

    let (_root, service, rules) = setup().await;
    let (reads, mut scans) = mpsc::unbounded_channel();
    let service = service.with_secrets(Arc::new(MissingSecrets(reads)));
    let (shutdown, rx) = watch::channel(false);
    let worker = tokio::spawn(service.clone().run_x_streams(rx));
    let second = Duration::from_secs(1);
    for _ in &rules {
        timeout(second, scans.recv()).await.unwrap().unwrap();
    }
    assert!(
        timeout(Duration::from_millis(2200), scans.recv())
            .await
            .is_err()
    );
    let id = rules.keys().next().unwrap();
    service.disable(id).await.unwrap();
    for _ in 1..rules.len() {
        timeout(second, scans.recv()).await.unwrap().unwrap();
    }
    service.enable(id).await.unwrap();
    for _ in &rules {
        timeout(second, scans.recv()).await.unwrap().unwrap();
    }
    shutdown.send(true).unwrap();
    timeout(second, worker).await.unwrap().unwrap();
}

#[tokio::test]
async fn stream_sync_routing_and_reconnect() {
    let (_root, service, rules) = setup().await;
    let ids: Vec<_> = rules.keys().cloned().collect();
    let preview = service.dry_run(&ids[0]).await.unwrap();
    assert!(preview.message.contains("sample post"));
    let post = json!({"data":preview.evaluation["data"],"matching_rules":[{"tag":ids[0]},{"tag":ids[1]},{"tag":"outside"}]});
    let (requests, mut calls) = mpsc::unbounded_channel();
    let (writes, mut updates) = mpsc::unbounded_channel();
    let remote = Arc::new(Mutex::new(vec![
        json!({"id":"1","tag":ids[0],"value":rules[&ids[0]].rule}),
        json!({"id":"2","tag":"foreign","value":"other"}),
    ]));
    let current = remote.clone();
    let updated = remote.clone();
    let url = server(
        Router::new()
            .route(
                "/stream/rules",
                get(move || async move { HttpJson(json!({"data":*current.lock().unwrap()})) })
                    .post(move |HttpJson(body): HttpJson<Value>| async move {
                        let mut rules = updated.lock().unwrap();
                        if let Some(ids) = body["delete"]["ids"].as_array() {
                            rules.retain(|rule| !ids.contains(&rule["id"]));
                        } else {
                            let mut rule = body["add"][0].clone();
                            rule["id"] = rule["tag"].clone();
                            rules.push(rule);
                        }
                        writes.send(body).unwrap();
                        HttpJson(json!({}))
                    }),
            )
            .route(
                "/stream",
                get(move |headers: HeaderMap, uri: Uri| async move {
                    assert_eq!(headers["authorization"], "Bearer mock-token");
                    assert_eq!(uri.query(), Some("tweet.fields=created_at,author_id"));
                    let (tx, rx) = mpsc::unbounded_channel::<String>();
                    requests.send(tx).unwrap();
                    Body::from_stream(stream::unfold(rx, |mut rx| async move {
                        rx.recv()
                            .await
                            .map(|line| (Ok::<_, std::io::Error>(line), rx))
                    }))
                }),
            ),
    )
    .await;
    let (_shutdown, rx) = watch::channel(false);
    let task = service.clone().streams_at(&url, rx.clone());
    let overlapping = service.clone().streams_at(&url, rx);
    let exercise = async {
        let add = updates.recv().await.unwrap();
        assert_eq!(add["add"].as_array().unwrap().len(), 1);
        updates.recv().await.unwrap();
        let conn = calls.recv().await.unwrap();
        conn.send("\r\n{".into()).unwrap();
        conn.send(format!("{}\r\n{post}\n", &post.to_string()[1..]))
            .unwrap();
        while service.events(&ids[1], 1, None).await.unwrap().is_empty() {
            sleep(Duration::from_millis(10)).await;
        }
        let mut config = rules[&ids[0]].clone();
        config.rule = "new".into();
        service
            .update(
                &ids[0],
                UpdateTrigger {
                    source_config: Some(json!(config)),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(
            updates.recv().await.unwrap(),
            json!({"delete":{"ids":["1"]}})
        );
        assert_eq!(
            updates.recv().await.unwrap(),
            json!({"add":[{"tag":ids[0],"value":"new"}]})
        );
        assert!(calls.try_recv().is_err());
        conn.send(
            "{\"errors\":[{\"type\":\"https://api.x.com/2/problems/operational-disconnect\"}]}\n"
                .into(),
        )
        .unwrap();
        let _next = calls.recv().await.unwrap();
        for (i, id) in ids.iter().enumerate() {
            let events = service.events(id, 10, None).await.unwrap();
            assert_eq!(events.len(), usize::from(i < 2));
        }
        service.disable(&ids[0]).await.unwrap();
        service.delete(&ids[1]).await.unwrap();
        let mut removed = HashSet::new();
        while removed.len() < 2 {
            let update = updates.recv().await.unwrap();
            for id in update["delete"]["ids"].as_array().unwrap() {
                removed.insert(id.as_str().unwrap().to_string());
            }
        }
        assert_eq!(removed, HashSet::from([ids[0].clone(), ids[1].clone()]));
        assert_eq!(remote.lock().unwrap().len(), 2);
        assert!(calls.try_recv().is_err());
    };
    tokio::select! {
        _ = task => panic!("session ended"),
        _ = overlapping => panic!("overlapping session ended"),
        result = timeout(Duration::from_secs(10), exercise) => result.unwrap(),
    }
}

#[tokio::test]
async fn silence_after_heartbeat_reconnects() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let url = server(Router::new().route(
        "/stream",
        get(move || async move {
            tx.send(Instant::now()).unwrap();
            Body::from_stream(
                stream::once(async { Ok::<_, std::io::Error>("\r\n") }).chain(stream::pending()),
            )
        }),
    ))
    .await;
    let service = TriggerService::with_sampler(
        sqlx::SqlitePool::connect_lazy("sqlite::memory:").unwrap(),
        Arc::new(sampler::HostLoadSampler),
    );
    let api = Api {
        client: Client::builder()
            .read_timeout(Duration::from_millis(100))
            .build()
            .unwrap(),
        url: &url,
        token: "test",
    };
    let exercise = async {
        let start = rx.recv().await.unwrap();
        assert!(rx.recv().await.unwrap() - start >= Duration::from_millis(350));
    };
    tokio::select! {_=service.listen(&api,watch::channel(Rules::new()).1)=>panic!(),result=timeout(Duration::from_secs(4),exercise)=>result.unwrap()}
}

#[test]
fn rate_limit_headers_set_minimum_retry_delay() {
    let reset = Timestamp::now().as_second() + 300;
    let response: Response = axum::http::Response::builder()
        .status(429)
        .header("retry-after", "90")
        .header("x-rate-limit-reset", reset.to_string())
        .body("")
        .unwrap()
        .into();
    let delay = Backoff::default().next(http_error(&response));
    assert!((299..=300).contains(&delay.as_secs()));
}

#[tokio::test]
async fn replay_repairs_partial_failure() {
    replay(true).await;
}

#[tokio::test]
async fn replay_matches_additional_tag() {
    replay(false).await;
}

async fn replay(fail_first: bool) {
    let (_root, service, rules) = setup().await;
    let ids: Vec<_> = rules.keys().cloned().collect();
    let data = service.dry_run(&ids[0]).await.unwrap().evaluation["data"].clone();
    let replay = json!({"data":data,"matching_rules":[{"tag":ids[1]},{"tag":ids[0]}]});
    let first = if fail_first {
        sqlx::query(&format!(
            "CREATE TRIGGER fail_first BEFORE INSERT ON trigger_events
            WHEN NEW.trigger_id='{}' AND NOT EXISTS(SELECT 1 FROM trigger_events)
            BEGIN SELECT RAISE(ABORT,'temporary failure'); END",
            ids[0]
        ))
        .execute(&service.db)
        .await
        .unwrap();
        json!({"data":data,"matching_rules":[{"tag":ids[0]},{"tag":ids[1]}]})
    } else {
        json!({"data":data,"matching_rules":[{"tag":ids[1]}]})
    };
    let body = format!("{first}\n{replay}\n");
    let url = server(Router::new().route("/stream", get(move || async move { body }))).await;
    let api = Api {
        client: Client::new(),
        url: &url,
        token: "test",
    };
    let (_tx, rx) = watch::channel(rules);
    let check = async {
        loop {
            if !service.events(&ids[0], 1, None).await.unwrap().is_empty() {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        for id in &ids[..2] {
            let events = service.events(id, 10, None).await.unwrap();
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].occurrence_count, 1);
            assert_eq!(events[0].event_kind, "fired");
        }
    };
    tokio::select! {
        _ = service.listen(&api,rx) => panic!("stream stopped"),
        result = timeout(Duration::from_secs(3),check) => result.unwrap(),
    }
}

#[tokio::test]
async fn list_and_detail_leave_push_state_opaque() {
    let (_root, service, rules) = setup().await;
    let id = rules.keys().next().unwrap();
    sqlx::query(
        "UPDATE triggers SET source_state=json_object('phase','streaming') WHERE trigger_id=?",
    )
    .bind(id)
    .execute(&service.db)
    .await
    .unwrap();
    let view = service.describe(id).await.unwrap();
    assert_eq!(view.row.source_state["phase"], "streaming");
    assert!(view.load.is_none());
    assert_eq!(service.list().await.unwrap().len(), rules.len());
}
