use pontia_agent_control::{
    agent_clients::AgentClientService, client_contract::DetectionContext, clients::ClientRegistry,
};
use pontia_client_acp::install::installers;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use std::collections::HashMap;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

#[tokio::test]
async fn antigravity_manifest_version_is_compared_by_semver() {
    assert_manifest_update(
        "antigravity",
        "/manifests/linux_amd64.json",
        r#"{"version":"1.5.30","url":"https://example.com/cli.tar.gz","sha512":"abc"}"#,
        "1.5.30",
        [("1.5.9", true), ("1.5.30", false), ("1.5.31", false)],
    )
    .await;
}

#[tokio::test]
async fn kiro_stable_manifest_version_is_compared_by_semver() {
    assert_manifest_update(
        "kiro",
        "/stable/latest/manifest.json",
        r#"{"version":"3.10.2","packages":[{"channel":"stable","download":"3.10.2/kirocli.zip"}]}"#,
        "3.10.2",
        [("3.9.0", true), ("3.10.2", false), ("3.10.3", false)],
    )
    .await;
}

async fn assert_manifest_update(
    key: &str,
    path: &str,
    body: &str,
    expected: &str,
    cases: [(&str, bool); 3],
) {
    let installer = installers().find(|i| i.client_key() == key).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}{path}", listener.local_addr().unwrap());
    let server = async {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut lines = BufReader::new(&mut stream).lines();
        while lines
            .next_line()
            .await
            .unwrap()
            .is_some_and(|line| !line.is_empty())
        {}
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
    };
    let (result, ()) = tokio::join!(installer.latest(&url, None), server);
    let (version, _) = result.unwrap().unwrap();
    assert_eq!(version, expected);

    let root = tempfile::tempdir().unwrap();
    let vars = HashMap::from([("PATH".into(), root.path().display().to_string())]);
    let context = DetectionContext {
        vars: &vars,
        pontia_home: root.path(),
    };
    if key == "antigravity"
        && !cfg!(all(
            any(target_os = "macos", target_os = "linux"),
            any(target_arch = "x86_64", target_arch = "aarch64")
        ))
    {
        assert!(installer.latest_url(&context).is_none());
        return;
    }
    let feed = installer.latest_url(&context).unwrap();
    let db = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&db).await.unwrap();
    let mut clients = ClientRegistry::default();
    clients.register(pontia_client_acp::registration());
    clients.register_installer(installer);
    let service = AgentClientService::new(db.clone(), clients);
    sqlx::query(
        "INSERT INTO agent_client_version_cache(client_type, client_key, latest_version, release_url)
         VALUES('acp', ?, ?, ?)",
    )
        .bind(key).bind(version).bind(feed).execute(&db).await.unwrap();
    for (local, available) in cases {
        sqlx::query("UPDATE agent_client_version_cache SET local_version=?")
            .bind(local)
            .execute(&db)
            .await
            .unwrap();
        let entry = service
            .list(&context)
            .await
            .unwrap()
            .into_iter()
            .find(|e| e.client_key == key)
            .unwrap();
        assert_eq!(entry.update_check.update_available, available, "{local}");
        assert_eq!(
            entry.update_check.status,
            if available {
                "update_available"
            } else {
                "up_to_date"
            }
        );
        assert!(!entry.upgrade.supported);
    }
}
