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
async fn execution_details_use_the_registered_client() -> pontia_core::Result<()> {
    let db = pontia_storage_sqlite::connect_sqlite("sqlite::memory:")
        .await
        .unwrap();
    pontia_storage_sqlite::run_migrations(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO sessions(session_id, client_type, state, metadata)
         VALUES ('s', 'acp', 'idle', ?)",
    )
    .bind(serde_json::json!({"acp_agent_id": "removed-agent", "model": "m"}).to_string())
    .execute(&db)
    .await
    .unwrap();

    let queries = pontia_agent_control::ControlQueryService::new(db);
    let details = queries.session_execution_details("s").await?.unwrap();
    assert_eq!(details.client_key, None);

    let mut clients = ClientRegistry::default();
    clients.register(registration());
    let queries = queries.with_clients(clients);
    let details = queries.session_execution_details("s").await?.unwrap();
    assert_eq!(details.client_key.as_deref(), Some("removed-agent"));
    assert_eq!(details.model.as_deref(), Some("m"));
    Ok(())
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
    assert_eq!(session.state, "error");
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

#[tokio::test]
async fn plain_acp_has_no_native_management_operations() {
    use crate::{AcpAgentDefinition, AcpAgents, AcpLaunch};
    use pontia_agent_control::client_contract::{
        DetectionContext,
        auth::{AuthContext, AuthState},
        quota::{ClientQuotaState, QuotaFetchOutcome},
    };
    let root = tempfile::tempdir().unwrap();
    let agent = AcpAgentDefinition {
        name: "Plain".into(),
        launch: AcpLaunch {
            command: "nonexistent".into(),
            args: vec![],
            env: Default::default(),
        },
        new_session_instructions_meta_key: None,
        capabilities: crate::ACP_MAX_CAPABILITIES,
        compaction: None,
        interjection: None,
        internal_execution: None,
    };
    let key = "plain";
    let entry = super::register(AcpAgents::new([(key.into(), agent)]), None);
    let auth = entry.auth.unwrap();
    let ctx = AuthContext {
        pontia_home: root.path().into(),
        vars: Default::default(),
    };
    assert!(!auth.supports_auth(key));
    assert_eq!(
        auth.status(key, &ctx).await.unwrap().state,
        AuthState::Unsupported
    );
    assert!(matches!(
        auth.logout(key, None, &ctx).await,
        Err(Error::Unsupported(_))
    ));
    let context = DetectionContext {
        vars: &ctx.vars,
        pontia_home: root.path(),
    };
    let quota = entry.quota.unwrap();
    assert!(!quota.supports_quota(key));
    assert!(
        matches!(quota.fetch(key,&context).await.unwrap(),QuotaFetchOutcome::Resolved(snapshot) if snapshot.state==ClientQuotaState::Unsupported)
    );
    let config = entry.configuration.unwrap();
    assert!(!config.supports_default_model(key));
    assert!(config.probe_version(key, &context).await.unwrap().is_none());
    config.trust_directory(key, root.path()).await.unwrap();
    assert!(
        config
            .native_efforts(
                key,
                &[],
                pontia_agent_control::client_contract::ModelContext::global(root.path(), &ctx.vars)
            )
            .await
            .unwrap()
            .is_empty()
    );
    assert!(!crate::install::installers().any(|installer| installer.client_key() == key));
    assert_eq!(
        config.presentation("unknown", &serde_json::Value::Null),
        ("unknown".into(), "unknown".into())
    );
}

#[tokio::test]
async fn antigravity_quota_strips_session_variables_from_context_and_launch() {
    use crate::AcpAgents;
    use pontia_agent_control::client_contract::quota::{
        ClientQuotaState, QuotaContext, QuotaFetchOutcome,
    };

    let root = tempfile::tempdir().unwrap();
    let program = root.path().join("agy");
    crate::test_executable::write_script(
        &program,
        r#"
[ "$*" = "usage --json" ] || exit 1
[ -z "${PONTIA_SESSION_ID+x}${PONTIA_SESSION_TOKEN+x}" ] || exit 1
[ "$HOME" = /agent ] || exit 1
echo 'not signed in'
"#,
    )
    .unwrap();
    let key = "antigravity";
    let mut agent = AcpAgents::builtin().get(key).unwrap().clone();
    agent.launch.command = program.display().to_string();
    agent.launch.env = [
        ("PONTIA_SESSION_TOKEN".into(), "override".into()),
        ("HOME".into(), "/agent".into()),
    ]
    .into();
    let quota = super::register(AcpAgents::new([(key.into(), agent)]), None)
        .quota
        .unwrap();
    let context = QuotaContext {
        pontia_home: root.path(),
        vars: &[
            ("PONTIA_SESSION_ID".into(), "parent".into()),
            ("HOME".into(), "/user".into()),
        ]
        .into(),
    };
    assert!(matches!(quota.fetch(key, &context).await.unwrap(),
        QuotaFetchOutcome::Resolved(snapshot) if snapshot.state == ClientQuotaState::Unauthenticated));
}

#[tokio::test]
async fn startup_rechecks_a_delayed_exit_for_an_error_session() {
    let root = tempfile::tempdir().unwrap();
    let mut child = std::process::Command::new("sleep")
        .arg("10")
        .spawn()
        .unwrap();
    let fingerprint = ProcessFingerprint::capture(child.id()).unwrap();
    let app = offline_session(root.path(), Some(&fingerprint)).await;
    sqlx::query("UPDATE sessions SET state='error' WHERE session_id='s'")
        .execute(&app.db())
        .await
        .unwrap();
    let tasks = app
        .clients()
        .start_services(app.clone(), ClientServicePhase::Transport)
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    assert_eq!(
        app.queries()
            .session_runtime("r")
            .await
            .unwrap()
            .unwrap()
            .state,
        "running"
    );
    child.kill().unwrap();
    child.wait().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(4), async {
        while app
            .queries()
            .session_runtime("r")
            .await
            .unwrap()
            .unwrap()
            .state
            != "exited"
        {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    app.shutdown().notify();
    tasks.join().await.unwrap();
}
