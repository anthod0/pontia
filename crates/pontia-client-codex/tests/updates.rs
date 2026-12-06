use pontia_agent_control::{
    agent_clients::AgentClientService, client_contract::DetectionContext, clients::ClientRegistry,
};
use pontia_client_codex::install::CodexInstaller;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use std::{collections::HashMap, sync::Arc};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

#[tokio::test]
async fn registry_checks_coalesce_revalidate_and_preserve_stale_versions_on_backoff() {
    let root = tempfile::tempdir().unwrap();
    let db = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&db).await.unwrap();
    sqlx::query("INSERT INTO agent_client_version_cache(client_type,client_key,local_version) VALUES('codex','default','1.9.0')").execute(&db).await.unwrap();
    let registry = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let registry_url = format!("http://{}/registry/", registry.local_addr().unwrap());
    let vars = HashMap::from([
        ("NPM_CONFIG_REGISTRY".into(), registry_url),
        ("PATH".into(), root.path().display().to_string()),
    ]);
    let context = DetectionContext {
        vars: &vars,
        pontia_home: root.path(),
    };
    let mut clients = ClientRegistry::default();
    clients.register(pontia_client_codex::registration());
    clients.register_installer(Arc::new(CodexInstaller));
    let service = AgentClientService::new(db.clone(), clients);
    let server = tokio::spawn(async move {
        for (status, body, conditional) in [
            ("200 OK", r#"{"version":"1.10.0"}"#, false),
            ("304 Not Modified", "", true),
            ("429 Too Many Requests", "", true),
            ("503 Service Unavailable", "", true),
        ] {
            let (mut stream, _) = registry.accept().await.unwrap();
            let mut request = BufReader::new(&mut stream).lines();
            assert_eq!(
                request.next_line().await.unwrap().unwrap(),
                "GET /registry/@openai/codex/latest HTTP/1.1"
            );
            let mut has_etag = false;
            while let Some(line) = request.next_line().await.unwrap() {
                if line.is_empty() {
                    break;
                }
                has_etag |= line.eq_ignore_ascii_case("if-none-match: \"v1\"");
            }
            assert_eq!(has_etag, conditional);
            stream.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nETag: \"v1\"\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
        }
    });
    let check = |manual| service.check_update("codex", "default", &context, manual);
    let (a, b) = tokio::join!(check(true), check(true));
    a.unwrap();
    b.unwrap();
    check(true).await.unwrap();
    let entry = service.list(&context).await.unwrap().pop().unwrap();
    assert_eq!(entry.update_check.status, "update_available");
    assert!(entry.update_check.update_available);
    assert_eq!(entry.update_check.latest_version.as_deref(), Some("1.10.0"));
    for (i, delay) in [None, Some(60_i64), Some(120)].into_iter().enumerate() {
        sqlx::query("UPDATE agent_client_version_cache SET latest_checked_at=datetime('now','-7 hours'),next_retry_at=CASE WHEN next_retry_at IS NOT NULL THEN datetime('now','-7 hours','+60 seconds') END,local_version='2.0.0'").execute(&db).await.unwrap();
        check(false).await.unwrap();
        let entry = service.list(&context).await.unwrap().pop().unwrap();
        assert_eq!(entry.update_check.status, "up_to_date");
        assert!(!entry.update_check.update_available);
        assert_eq!(entry.update_check.latest_version.as_deref(), Some("1.10.0"));
        assert_eq!(entry.update_check.stale, i > 0);
        let actual:Option<i64>=sqlx::query_scalar("SELECT unixepoch(next_retry_at)-unixepoch(latest_checked_at) FROM agent_client_version_cache").fetch_one(&db).await.unwrap();
        assert_eq!(actual, delay);
        check(true).await.unwrap();
    }
    server.await.unwrap();
}

#[tokio::test]
async fn oversized_and_invalid_releases_are_rejected_before_comparison() {
    use pontia_agent_control::client_contract::install::ClientInstaller;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/codex", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        for body in [
            format!(
                r#"{{"version":"1.1.0","padding":"{}"}}"#,
                "x".repeat(256 * 1024)
            ),
            r#"{"version":"current"}"#.to_owned(),
        ] {
            let (mut conn, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(&mut conn).lines();
            while reader
                .next_line()
                .await
                .unwrap()
                .is_some_and(|line| !line.is_empty())
            {}
            conn.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        }
    });
    for _ in 0..2 {
        assert!(CodexInstaller.latest(&url, None).await.is_err());
    }
    server.await.unwrap();
}
