use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::get,
};
use pontia_agent_control::client_contract::{ClientOperation, ClientService};
use pontia_client_opencode::service::{
    OpenCodeBackgroundService, ServiceManager, ServiceStarter, discover, service_file, state_home,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

async fn server(response: Value) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/api/info", get(move || async move { Json(response) })),
        )
        .await
        .unwrap();
    });
    format!("http://{address}")
}

fn write_record_with_id(root: &Path, url: &str, pid: u32, version: Option<&str>, id: &str) {
    let path = service_file(root);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        path,
        serde_json::to_vec(&json!({
            "id": id,
            "url": url,
            "pid": pid,
            "version": version,
            "password": "secret"
        }))
        .unwrap(),
    )
    .unwrap();
}

fn write_record(root: &Path, url: &str, pid: u32, version: Option<&str>) {
    write_record_with_id(root, url, pid, version, "service-test");
}

#[tokio::test]
async fn discovers_a_healthy_service_and_builds_a_process_fence() {
    let root = tempfile::tempdir().unwrap();
    let pid = std::process::id();
    let url = server(json!({"pid": pid, "version": "2.4.3", "urls": ["local"]})).await;
    write_record(root.path(), &url, pid, Some("2.4.3"));

    let service = discover(root.path()).await.unwrap().unwrap();

    assert_eq!(service.record.pid, pid);
    assert_eq!(service.info.version, "2.4.3");
    assert_eq!(service.process.pid, pid);
    assert!(service.instance_id.starts_with("opencode_"));
}

#[tokio::test]
async fn probe_authenticates_with_the_discovery_file_password() {
    let root = tempfile::tempdir().unwrap();
    let pid = std::process::id();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route(
                "/api/info",
                get(move |headers: HeaderMap| async move {
                    if headers
                        .get("authorization")
                        .and_then(|value| value.to_str().ok())
                        == Some("Basic b3BlbmNvZGU6c2VjcmV0")
                    {
                        (
                            StatusCode::OK,
                            Json(json!({"pid": pid, "version": "2.4.3"})),
                        )
                    } else {
                        (
                            StatusCode::UNAUTHORIZED,
                            Json(json!({"error": "unauthorized"})),
                        )
                    }
                }),
            ),
        )
        .await
        .unwrap();
    });
    write_record(
        root.path(),
        &format!("http://{address}"),
        pid,
        Some("2.4.3"),
    );

    assert!(discover(root.path()).await.unwrap().is_some());
}

#[tokio::test]
async fn missing_or_damaged_discovery_files_mean_the_service_is_not_running() {
    let root = tempfile::tempdir().unwrap();
    assert!(discover(root.path()).await.unwrap().is_none());

    let path = service_file(root.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"not json").unwrap();
    assert!(discover(root.path()).await.unwrap().is_none());
}

#[test]
fn state_directory_honors_an_absolute_xdg_override_and_defaults_under_the_user_home() {
    let root = tempfile::tempdir().unwrap();
    let custom = root.path().join("state");
    let vars = HashMap::from([("XDG_STATE_HOME".to_string(), custom.display().to_string())]);
    assert_eq!(state_home(&vars, root.path()).unwrap(), custom);
    assert_eq!(
        state_home(&HashMap::new(), root.path()).unwrap(),
        root.path().join(".local/state")
    );
    assert!(
        state_home(
            &HashMap::from([("XDG_STATE_HOME".into(), "relative".into())]),
            root.path()
        )
        .is_err()
    );
}

#[tokio::test]
async fn probe_rejects_pid_version_and_http_contract_mismatches() {
    let root = tempfile::tempdir().unwrap();
    let pid = std::process::id();

    let url = server(json!({"pid": pid + 1, "version": "2.4.3"})).await;
    write_record(root.path(), &url, pid, Some("2.4.3"));
    assert!(discover(root.path()).await.unwrap().is_none());

    let url = server(json!({"pid": pid, "version": "2.5.0"})).await;
    write_record(root.path(), &url, pid, Some("2.4.3"));
    assert!(discover(root.path()).await.unwrap().is_none());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().fallback(|| async { StatusCode::NOT_FOUND }),
        )
        .await
        .unwrap();
    });
    write_record(root.path(), &format!("http://{address}"), pid, None);
    assert!(discover(root.path()).await.unwrap().is_none());
}

#[tokio::test]
async fn probe_rejects_a_timeout() {
    let root = tempfile::tempdir().unwrap();
    let pid = std::process::id();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route(
                "/api/info",
                get(move || async move {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    Json(json!({"pid": pid, "version": "2.4.3"}))
                }),
            ),
        )
        .await
        .unwrap();
    });
    write_record(root.path(), &format!("http://{address}"), pid, None);

    assert!(discover(root.path()).await.unwrap().is_none());
}

struct RecordingStarter {
    calls: AtomicUsize,
    root: PathBuf,
    url: String,
}

impl ServiceStarter for RecordingStarter {
    fn start<'a>(&'a self) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(50)).await;
            write_record(&self.root, &self.url, std::process::id(), Some("2.4.3"));
            Ok(())
        })
    }
}

#[tokio::test]
async fn concurrent_ensure_starts_the_service_once() {
    let root = tempfile::tempdir().unwrap();
    let pid = std::process::id();
    let url = server(json!({"pid": pid, "version": "2.4.3"})).await;
    let starter = Arc::new(RecordingStarter {
        calls: AtomicUsize::new(0),
        root: root.path().to_path_buf(),
        url,
    });
    let manager = ServiceManager::new(root.path().to_path_buf(), starter.clone());

    let attempts = (0..8)
        .map(|_| {
            let manager = manager.clone();
            tokio::spawn(async move { manager.ensure().await.unwrap().instance_id })
        })
        .collect::<Vec<_>>();
    let mut instances = Vec::new();
    for attempt in attempts {
        instances.push(attempt.await.unwrap());
    }

    assert_eq!(starter.calls.load(Ordering::SeqCst), 1);
    assert!(instances.iter().all(|id| id == &instances[0]));
    assert_eq!(manager.instance_id(), Some(instances[0].clone()));
}

#[tokio::test]
async fn health_refresh_detects_a_replaced_service_registration() {
    struct NeverStart;
    impl ServiceStarter for NeverStart {
        fn start<'a>(&'a self) -> ClientOperation<'a, ()> {
            Box::pin(async { panic!("healthy service must not start") })
        }
    }

    let root = tempfile::tempdir().unwrap();
    let pid = std::process::id();
    let url = server(json!({"pid": pid, "version": "2.4.3"})).await;
    write_record_with_id(root.path(), &url, pid, Some("2.4.3"), "first");
    let manager = ServiceManager::new(root.path().to_path_buf(), Arc::new(NeverStart));
    manager.discover().await.unwrap().unwrap();
    assert!(!manager.take_replacement_detected());

    write_record_with_id(root.path(), &url, pid, Some("2.4.3"), "second");
    manager.discover().await.unwrap().unwrap();

    assert!(manager.take_replacement_detected());
    assert!(!manager.take_replacement_detected());
}

#[tokio::test]
async fn shutdown_inspection_never_claims_the_user_service() {
    let shutdown = OpenCodeBackgroundService::default()
        .inspect_shutdown(Path::new("/unused"), None)
        .await
        .unwrap();
    assert!(shutdown.is_none());
}
