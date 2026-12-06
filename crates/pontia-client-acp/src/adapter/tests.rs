use std::path::Path;

use super::registration;
use pontia_agent_control::client_contract::ClientServicePhase;
use pontia_agent_control::{AgentControl, clients::ClientRegistry};
use pontia_core::Error;
use pontia_runtime::ProcessFingerprint;

async fn offline_session(root: &Path, fingerprint: Option<&ProcessFingerprint>) -> AgentControl {
    let db = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
        .await
        .unwrap();
    pontia_storage_sqlite::run_migrations(&db).await.unwrap();
    sqlx::query("INSERT INTO sessions(session_id,client_type,state) VALUES ('s','acp','idle')")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO session_runtimes(session_id,runtime_id,role,state,created_at,process_fingerprint) VALUES ('s','r','acp','running','2026-01-01T00:00:00Z',?)")
        .bind(fingerprint.map(|process| serde_json::to_string(process).unwrap()))
        .execute(&db).await.unwrap();
    let mut clients = ClientRegistry::default();
    clients.register(registration());
    AgentControl::builder(db, root.into())
        .clients(clients)
        .build()
}

fn previous_boot() -> ProcessFingerprint {
    let mut fingerprint = ProcessFingerprint::capture(std::process::id()).unwrap();
    fingerprint.boot_time_seconds -= 1;
    fingerprint
}

#[tokio::test]
async fn idle_exit_retires_a_relay_from_a_previous_boot() {
    let root = tempfile::tempdir().unwrap();
    let app = offline_session(root.path(), Some(&previous_boot())).await;
    assert!(app.session_commands().exit_if_idle("s").await.unwrap());
    let session = app.queries().session_snapshot("s").await.unwrap().unwrap();
    assert_eq!(session.state, "exited");
    assert_eq!(session.runtimes[0].state, "exited");
}

#[tokio::test]
async fn startup_reconciles_a_running_runtime_from_a_previous_boot() {
    let root = tempfile::tempdir().unwrap();
    let app = offline_session(root.path(), Some(&previous_boot())).await;
    let tasks = app
        .clients()
        .start_services(app.clone(), ClientServicePhase::Transport)
        .await
        .unwrap();
    let session = app.queries().session_snapshot("s").await.unwrap().unwrap();
    assert_eq!(session.state, "exited");
    assert_eq!(session.runtimes[0].state, "exited");
    app.shutdown().notify();
    tasks.join().await.unwrap();
}

#[tokio::test]
async fn disconnected_relay_needs_exit_evidence() {
    let root = tempfile::tempdir().unwrap();
    let live = ProcessFingerprint::capture(std::process::id()).unwrap();
    for fingerprint in [Some(&live), None] {
        let app = offline_session(root.path(), fingerprint).await;
        assert!(matches!(
            app.session_commands().exit_if_idle("s").await,
            Err(Error::Unavailable(_))
        ));
        let session = app.queries().session_snapshot("s").await.unwrap().unwrap();
        assert_eq!(session.state, "idle");
        assert_eq!(session.runtimes[0].state, "running");
    }
}
