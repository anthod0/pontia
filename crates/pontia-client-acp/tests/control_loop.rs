use pontia_agent_control::client_contract::conformance::{self, CapabilityDenial};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use pontia_agent_control::{
    AgentControl, CreateSessionRequest, InputPayload, SendMode, SendOutcome,
    client_contract::ClientServicePhase,
    clients::{ClientRegistry, ClientServiceTasks},
    interactions::InteractionResponse,
};
use pontia_client_acp::identity;
use pontia_client_acp::{ACP_MAX_CAPABILITIES, AcpAgentDefinition, AcpAgents, AcpLaunch};
use pontia_core::{Error, Result};
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use pontia_workflow::{
    ProfileSessionConfig, SessionCreator, WorkflowRuntime,
    repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord, WorkflowState},
};
use serde_json::{Value, json};

#[path = "control_loop/configuration.rs"]
mod configuration;

#[path = "control_loop/compaction.rs"]
mod compaction;

#[path = "control_loop/live_output.rs"]
mod live_output;

#[path = "control_loop/report_keys.rs"]
mod report_keys;

#[path = "control_loop/models.rs"]
mod models;

#[path = "control_loop/permission_blocking.rs"]
mod permission_blocking;

#[path = "control_loop/steering.rs"]
mod steering;

#[path = "control_loop/session_environment.rs"]
mod session_environment;

#[path = "control_loop/profiles.rs"]
mod instructions;

struct Harness {
    app: AgentControl,
    tasks: Option<ClientServiceTasks>,
    root: tempfile::TempDir,
    config: AcpAgents,
}

#[derive(Clone, Default)]
struct WorkflowSessionCreator {
    requests: Arc<Mutex<Vec<CreateSessionRequest>>>,
}

impl SessionCreator for WorkflowSessionCreator {
    async fn resolve_profile(&self, id: &str) -> pontia_workflow::Result<ProfileSessionConfig> {
        assert_eq!(id, "writer");
        Ok(ProfileSessionConfig {
            mode: Default::default(),
            client_type: "acp".into(),
            model: None,
            reasoning_effort: None,
            metadata: json!({"acp_agent_id":"first"}),
            system_instructions: None,
        })
    }

    async fn create_session(
        &self,
        request: CreateSessionRequest,
    ) -> pontia_workflow::Result<String> {
        self.requests.lock().unwrap().push(request);
        Ok("downstream-session".into())
    }
}

impl Harness {
    async fn new(flags: &[(&str, &str)]) -> Self {
        Self::with_command(flags, "python3").await
    }

    async fn with_command(flags: &[(&str, &str)], command: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let mut env = BTreeMap::from([
            ("ACP_FIXTURE_ROOT".into(), root.path().display().to_string()),
            ("ACP_LITERAL".into(), "${NOT_EXPANDED} ~ *".into()),
        ]);
        env.extend(
            flags
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string())),
        );
        let kiro = flags.iter().any(|(key, _)| *key == "ACP_KIRO");
        let config = AcpAgentDefinition {
            name: "Controlled Agent".into(),
            capabilities: ACP_MAX_CAPABILITIES,
            compaction: if kiro {
                Some(pontia_client_acp::CompactionProtocol::Kiro)
            } else {
                flags
                    .iter()
                    .any(|(key, _)| *key == "ACP_COMPACT")
                    .then_some(pontia_client_acp::CompactionProtocol::Grok)
            },
            interjection: flags
                .iter()
                .any(|(key, _)| *key == "ACP_INTERJECT")
                .then(|| {
                    AcpAgents::builtin()
                        .get("grok")
                        .unwrap()
                        .interjection
                        .unwrap()
                }),
            internal_execution: if kiro {
                Some(&pontia_client_acp::InternalExecution::Kiro)
            } else {
                flags
                    .iter()
                    .any(|(key, _)| *key == "ACP_ANTIGRAVITY")
                    .then_some(&pontia_client_acp::InternalExecution::Antigravity)
            },
            new_session_instructions_meta_key: None,
            launch: AcpLaunch {
                command: command.into(),
                args: vec![
                    format!("{}/tests/fixtures/agent.py", env!("CARGO_MANIFEST_DIR")),
                    "argument with spaces; not a shell".into(),
                ],
                env,
            },
        };
        let mut clients = ClientRegistry::default();
        let second = AcpAgentDefinition {
            internal_execution: AcpAgents::builtin().get("grok").unwrap().internal_execution,
            new_session_instructions_meta_key: AcpAgents::builtin()
                .get("grok")
                .unwrap()
                .new_session_instructions_meta_key
                .clone(),
            ..config.clone()
        };
        let first = if kiro {
            "kiro"
        } else if flags.iter().any(|(key, _)| *key == "ACP_COMPACT") {
            "grok"
        } else if flags.iter().any(|(key, _)| *key == "ACP_ANTIGRAVITY") {
            "antigravity"
        } else {
            "first"
        };
        let config = AcpAgents::new([(first.into(), config), ("second".into(), second)]);
        clients.register(pontia_client_acp::registration_with_relay(
            config.clone(),
            env!("CARGO_BIN_EXE_pontia-acp-test-relay").into(),
        ));
        let db = connect_sqlite(&format!(
            "sqlite://{}",
            root.path().join("test.db").display()
        ))
        .await
        .unwrap();
        run_migrations(&db).await.unwrap();
        pontia_agent_control::workspaces::upsert_canonical_workspace(
            &db,
            root.path().canonicalize().unwrap().to_str().unwrap(),
            None,
        )
        .await
        .unwrap();
        let app = AgentControl::builder(db, root.path().into())
            .managed_private_root(root.path().join("bot"))
            .clients(clients.clone())
            .build();
        let management =
            pontia_agent_control::agent_clients::AgentClientService::new(app.db(), app.clients());
        for key in [first, "second"] {
            management.save("acp", key, true).await.unwrap();
        }
        let tasks = clients
            .start_services(app.clone(), ClientServicePhase::Transport)
            .await
            .unwrap();
        Self {
            app,
            root,
            tasks: Some(tasks),
            config,
        }
    }

    async fn create(&self, agent: &str) -> Result<String> {
        let request: CreateSessionRequest = serde_json::from_value(json!({
            "client_type":"acp", "workspace":self.root.path(), "metadata":{"acp_agent_id":agent}
        }))
        .unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            self.app.session_commands().create_session(request),
        )
        .await
        .expect("Session creation must not hang")?;
        Ok(result.session.session_id)
    }

    fn release(&self, marker: &str) {
        std::fs::write(self.root.path().join(marker), b"").unwrap();
    }

    fn wire(&self) -> Vec<Value> {
        std::fs::read_to_string(self.root.path().join("wire.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    fn requests(&self, method: &str) -> usize {
        self.wire()
            .iter()
            .filter(|item| item["method"] == method)
            .count()
    }

    async fn events(&self, session: &str, kind: &str) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM events WHERE session_id=? AND event_type=?")
            .bind(session)
            .bind(kind)
            .fetch_one(&self.app.db())
            .await
            .unwrap()
    }

    async fn report_runtime_exit(&self, session: &str) {
        let runtime = self
            .app
            .queries()
            .session_snapshot(session)
            .await
            .unwrap()
            .unwrap()
            .runtimes[0]
            .runtime_id
            .clone();
        self.app
            .event_ingest_service()
            .ingest_pontia_event(pontia_agent_control::PontiaEvent::new(
                session,
                None,
                pontia_agent_control::PontiaEventSource::RuntimeManager,
                "acp",
                pontia_agent_control::PontiaEventType::RuntimeExited,
                json!({"reason":"test_runtime_exit", "runtime_id":runtime, "role":"acp"}),
            ))
            .await
            .unwrap();
    }

    async fn wait_turn(&self, session: &str, turn: &str, state: &str) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if self
                    .app
                    .queries()
                    .get_turn(session, turn)
                    .await
                    .unwrap()
                    .is_some_and(|view| view.state == state)
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("Turn did not become {state}"));
    }

    async fn wait_runtime_exited(&self, session: &str) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if self.events(session, "runtime.exited").await > 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    }

    async fn wait_interactions(
        &self,
        session: &str,
        count: usize,
    ) -> Vec<pontia_agent_control::interactions::Interaction> {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let interactions = self
                    .app
                    .interactions()
                    .list(session, None, 50, None)
                    .await
                    .unwrap()
                    .interactions;
                if interactions.len() == count {
                    return interactions;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("permission registration must not block the reader")
    }

    async fn wait_interaction_state(
        &self,
        session: &str,
        id: &str,
        expected: pontia_agent_control::interactions::InteractionState,
    ) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if self
                    .app
                    .interactions()
                    .get(session, id)
                    .await
                    .unwrap()
                    .state
                    == expected
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    }

    fn crash_agent(&self, session: &str) {
        let pid = self
            .wire()
            .iter()
            .rev()
            .find_map(|frame| {
                (frame["startup"]["session"] == session)
                    .then(|| frame["startup"]["pid"].as_u64())
                    .flatten()
            })
            .unwrap() as u32;
        let process = pontia_runtime::ProcessFingerprint::capture(pid).unwrap();
        pontia_runtime::GenericRuntimeManager
            .terminate_process(&process)
            .unwrap();
    }

    async fn stop_transport(&mut self) {
        self.app.shutdown().notify();
        tokio::time::timeout(Duration::from_secs(5), self.tasks.take().unwrap().join())
            .await
            .unwrap()
            .unwrap();
    }

    async fn start_transport(&mut self) {
        let mut clients = ClientRegistry::default();
        clients.register(pontia_client_acp::registration_with_relay(
            self.config.clone(),
            env!("CARGO_BIN_EXE_pontia-acp-test-relay").into(),
        ));
        let old_db = self.app.db();
        let options = old_db.connect_options();
        old_db.close().await;
        let db = sqlx::SqlitePool::connect_with((*options).clone())
            .await
            .unwrap();
        self.app = AgentControl::builder(db, self.root.path().into())
            .managed_private_root(self.root.path().join("bot"))
            .clients(clients.clone())
            .build();
        self.app.interactions().recover_pending().await.unwrap();
        self.tasks = Some(
            clients
                .start_services(self.app.clone(), ClientServicePhase::Transport)
                .await
                .unwrap(),
        );
    }

    async fn restart(&mut self) {
        self.stop_transport().await;
        self.start_transport().await;
    }

    async fn wait_requests(&self, method: &str, count: usize) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while self.requests(method) < count {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    }

    async fn wait_ready(&self, session: &str, count: i64) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if self
                    .wire()
                    .iter()
                    .filter(|frame| frame["method"] == "session/load")
                    .count()
                    >= count as usize
                    && self
                        .app
                        .queries()
                        .get_session(session)
                        .await
                        .unwrap()
                        .unwrap()
                        .capabilities
                        .stream_output
                    && self.history(session).await.is_ok()
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("Session did not recover: wire={:?}", self.wire()));
    }

    async fn evict_history_cache(&self, session: &str) {
        let db = connect_sqlite(&format!(
            "sqlite://{}",
            self.root.path().join("cache/session-timeline.db").display()
        ))
        .await
        .unwrap();
        sqlx::query("DELETE FROM cached_sessions WHERE session_id=?")
            .bind(session)
            .execute(&db)
            .await
            .unwrap();
    }

    async fn history(
        &self,
        session: &str,
    ) -> std::result::Result<
        pontia_agent_control::TurnTimelinePage,
        pontia_agent_control::TurnTimelineServiceError,
    > {
        pontia_agent_control::TurnTimelineService::new(self.app.event_ingest_service())
            .page(
                session.into(),
                pontia_agent_control::TurnTimelineDirection::Forward,
                None,
                50,
            )
            .await
    }

    async fn stop(mut self) {
        self.app.shutdown().notify();
        tokio::time::timeout(Duration::from_secs(5), self.tasks.take().unwrap().join())
            .await
            .unwrap()
            .unwrap();
        let processes: Vec<String> = sqlx::query_scalar("SELECT process_fingerprint FROM session_runtimes WHERE process_fingerprint IS NOT NULL").fetch_all(&self.app.db()).await.unwrap();
        for process in processes {
            let process: pontia_runtime::ProcessFingerprint =
                serde_json::from_str(&process).unwrap();
            pontia_runtime::GenericRuntimeManager
                .terminate_process(&process)
                .unwrap();
            tokio::time::timeout(Duration::from_secs(10), async {
                while process.observe() != pontia_runtime::ProcessObservation::Exited {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
        }
        self.app.db().close().await;
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.app.shutdown().notify();
    }
}

#[cfg(unix)]
#[tokio::test]
async fn directly_executes_the_selected_symlink_instead_of_its_canonical_target() {
    let root = tempfile::tempdir().unwrap();
    let python = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|path| path.join("python3"))
        .find(|path| path.is_file())
        .unwrap()
        .canonicalize()
        .unwrap();
    let selected = root.path().join("environment-python");
    std::os::unix::fs::symlink(python, &selected).unwrap();
    let h = Harness::with_command(&[], selected.to_str().unwrap()).await;
    h.create("first").await.unwrap();
    let startup = h
        .wire()
        .into_iter()
        .find(|frame| frame.get("startup").is_some())
        .unwrap();
    assert_eq!(startup["startup"]["executable"], selected.to_str().unwrap());
    h.stop().await;
}

#[tokio::test]
async fn explicit_retry_after_rejected_initialization_reuses_the_only_runtime() {
    let h = Harness::new(&[("ACP_NO_LOAD", "1")]).await;
    assert!(h.create("first").await.is_err());
    let session: String = sqlx::query_scalar("SELECT session_id FROM sessions")
        .fetch_one(&h.app.db())
        .await
        .unwrap();
    h.wait_runtime_exited(&session).await;
    let runtime: String =
        sqlx::query_scalar("SELECT runtime_id FROM session_runtimes WHERE session_id=?")
            .bind(&session)
            .fetch_one(&h.app.db())
            .await
            .unwrap();
    let entry = h.app.clients().get("acp").unwrap().clone();
    let retry = entry
        .session
        .unwrap()
        .provision(
            h.app.event_ingest_service(),
            h.root.path(),
            pontia_runtime::RuntimeStartRequest {
                reasoning_effort: None,
                launch_mode: Default::default(),
                mode: Default::default(),
                model: None,
                session_id: session.clone(),
                runtime_id: Some("must-not-create-another-runtime".into()),
                client_type: "acp".into(),
                workspace: Some(h.root.path().display().to_string()),
                workspace_name: None,
                handle: None,
                start_command: None,
                environment: BTreeMap::new(),
            },
        )
        .await;
    assert!(matches!(retry, Err(Error::Unsupported(_))));
    let runtimes: Vec<String> =
        sqlx::query_scalar("SELECT runtime_id FROM session_runtimes WHERE session_id=?")
            .bind(&session)
            .fetch_all(&h.app.db())
            .await
            .unwrap();
    assert_eq!(runtimes, [runtime]);
    assert_eq!(h.requests("initialize"), 2);
    h.stop().await;
}

#[tokio::test]
async fn session_details_report_startup_failure_reason() {
    let h = Harness::with_command(&[], "/missing/acp-agent").await;
    assert!(h.create("first").await.is_err());
    let session: String = sqlx::query_scalar("SELECT session_id FROM sessions")
        .fetch_one(&h.app.db())
        .await
        .unwrap();

    let view = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(view.client_details["acp"]["connection"], "failed");
    assert!(
        view.client_details["acp"]["connection_error"]
            .as_str()
            .unwrap()
            .contains("ACP executable not found")
    );
    h.stop().await;
}

#[tokio::test]
async fn session_details_report_controller_reconnection() {
    let mut h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();

    h.stop_transport().await;
    let view = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(view.client_details["acp"]["connection"], "reconnecting");
    assert!(view.client_details["acp"]["connection_error"].is_null());
    h.start_transport().await;
    h.wait_ready(&session, 2).await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(h.requests("initialize"), 1);
    assert_eq!(h.events(&session, "session.error").await, 0);
    assert_eq!(h.events(&session, "session.resuming").await, 0);
    h.stop().await;
}

#[tokio::test]
async fn confirmed_prompt_failure_releases_the_session_and_history() {
    let h = Harness::new(&[("ACP_PROMPT_ERROR", "1"), ("ACP_NO_UPDATES", "1")]).await;
    let session = h.create("first").await.unwrap();
    h.release("hold-load");
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.release("release-1");

    h.wait_turn(&session, &turn.turn_id, "failed").await;
    let view = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let view = h
                .app
                .queries()
                .get_session(&session)
                .await
                .unwrap()
                .unwrap();
            if view.capabilities.accept_task {
                break view;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the failed prompt must release the session");
    assert_eq!(view.state, "idle");
    assert_eq!(view.current_turn_id.as_deref(), Some(turn.turn_id.as_str()));
    assert_eq!(view.client_details["acp"]["connection"], "connected");
    assert!(view.client_details["acp"]["connection_error"].is_null());
    assert_eq!(h.events(&session, "runtime.exited").await, 0);
    let failure = h
        .app
        .queries()
        .get_turn(&session, &turn.turn_id)
        .await
        .unwrap()
        .unwrap()
        .failure
        .unwrap();
    assert_eq!(failure.category, pontia_core::domain::FailureCategory::Auth);
    assert_eq!(failure.code.as_deref(), Some("-32000"));
    let detail: Value = serde_json::from_str(failure.detail.as_deref().unwrap()).unwrap();
    assert_eq!(detail["data"], json!({"provider":"test"}));
    assert!(failure.summary.contains("model unavailable"));
    let history = h.history(&session).await.unwrap();
    assert_eq!(history.items.len(), 1);
    assert_eq!(
        history.items[0].turn_id.as_deref(),
        Some(turn.turn_id.as_str())
    );
    assert_eq!(history.items[0].item.content_preview, "end_turn");
    h.stop().await;
}

#[tokio::test]
async fn close_fences_late_updates_without_fabricating_an_active_turn_result() {
    let h = Harness::new(&[("ACP_UPDATE_AFTER_CLOSE", "1")]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.app
        .session_commands()
        .terminate_session(&session)
        .await
        .unwrap();
    for event in [
        "turn.started",
        "turn.completed",
        "turn.failed",
        "turn.interrupted",
    ] {
        assert_eq!(
            h.events(&session, event).await,
            0,
            "unexpected {event} after close"
        );
    }
    assert!(
        h.app
            .live_output()
            .snapshot(&session, &turn.turn_id)
            .is_none()
    );
    assert!(
        !h.app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .unwrap()
            .capabilities
            .accept_task
    );
    h.stop().await;
}

#[tokio::test]
async fn capabilities_remain_unavailable_until_session_setup_finishes() {
    let h = Harness::new(&[("ACP_HOLD_NEW", "1")]).await;
    let app = h.app.clone();
    let request: CreateSessionRequest = serde_json::from_value(
        json!({"client_type":"acp","workspace":h.root.path(),"metadata":{"acp_agent_id":"first"}}),
    )
    .unwrap();
    let creating =
        tokio::spawn(async move { app.session_commands().create_session(request).await });
    tokio::time::timeout(Duration::from_secs(5), async {
        while h.requests("session/new") == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let session: String = sqlx::query_scalar("SELECT session_id FROM sessions")
        .fetch_one(&h.app.db())
        .await
        .unwrap();
    let before = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    assert!(!before.capabilities.accept_task);
    assert!(!before.capabilities.stream_output);
    assert!(before.capabilities.timeline);
    assert_eq!(before.client_details["acp"]["agent_id"], "first");
    assert!(matches!(
        h.history(&session).await,
        Err(pontia_agent_control::TurnTimelineServiceError::Pending(_))
    ));
    assert_eq!(h.events(&session, "session.ready").await, 0);
    h.release("release-new");
    creating.await.unwrap().unwrap();
    assert!(
        h.app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .unwrap()
            .capabilities
            .accept_task
    );
    h.stop().await;
}

#[tokio::test]
async fn unknown_extension_update_cannot_invent_started_or_break_the_connection() {
    let h = Harness::new(&[("ACP_EXTENSION_UPDATE", "1"), ("ACP_NO_UPDATES", "1")]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    tokio::time::timeout(Duration::from_secs(3), async {
        while !h
            .wire()
            .iter()
            .any(|frame| frame["id"] == "extension-barrier" && frame.get("error").is_some())
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(h.events(&session, "turn.started").await, 0);
    assert!(matches!(
        h.history(&session).await,
        Err(pontia_agent_control::TurnTimelineServiceError::Pending(_))
    ));
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    assert!(
        h.app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .unwrap()
            .capabilities
            .accept_task
    );
    sqlx::query("UPDATE turns SET head_cursor=NULL WHERE turn_id=?")
        .bind(&turn.turn_id)
        .execute(&h.app.db())
        .await
        .unwrap();
    assert!(
        matches!(h.history(&session).await, Err(pontia_agent_control::TurnTimelineServiceError::TurnUnavailable { turn_id }) if turn_id == turn.turn_id)
    );
    h.stop().await;
}

#[tokio::test]
async fn confirmed_final_response_is_not_lost_when_peer_exits_immediately_after_it() {
    let h = Harness::new(&[("ACP_EXIT_AFTER_RESULT", "1")]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    h.wait_runtime_exited(&session).await;
    assert_eq!(h.events(&session, "session.exited").await, 0);
    h.stop().await;
}

#[tokio::test]
async fn successful_close_response_remains_authoritative_after_immediate_eof() {
    let h = Harness::new(&[("ACP_EXIT_AFTER_CLOSE", "1")]).await;
    let session = h.create("first").await.unwrap();
    h.app
        .session_commands()
        .terminate_session(&session)
        .await
        .unwrap();
    assert_eq!(h.events(&session, "session.exited").await, 1);
    h.stop().await;
}

#[tokio::test]
async fn partial_prompt_write_returns_unknown_and_closes_the_queued_turn_without_retry() {
    let h = Harness::new(&[("ACP_BREAK_INPUT", "1")]).await;
    let session = h.create("first").await.unwrap();
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        h.app
            .turn_commands()
            .start_turn(&session, "x".repeat(262144).into(), json!({})),
    )
    .await
    .unwrap();
    assert!(
        matches!(result, Err(Error::ControlUnknown(_))),
        "{result:?}"
    );
    h.wait_runtime_exited(&session).await;
    assert_eq!(h.events(&session, "turn.dispatch_failed").await, 1);
    let turns = h.app.queries().list_turns(&session).await.unwrap();
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].state, "failed");
    assert!(turns[0].completed_at.is_some());
    for event in ["turn.started", "turn.failed", "turn.completed"] {
        assert_eq!(h.events(&session, event).await, 0);
    }
    assert_eq!(h.requests("session/new"), 1);
    h.stop().await;
}

#[tokio::test]
async fn missing_or_invalid_selection_is_rejected_without_starting_a_peer() {
    let h = Harness::new(&[]).await;
    for selection in [Value::Null, json!(""), json!(123), json!("unknown")] {
        let request: CreateSessionRequest = serde_json::from_value(json!({"client_type":"acp","workspace":h.root.path(),"metadata":{"acp_agent_id":selection}})).unwrap();
        assert!(
            h.app
                .session_commands()
                .create_session(request)
                .await
                .is_err()
        );
    }
    assert_eq!(h.requests("initialize"), 0);
    h.stop().await;
}

#[tokio::test]
async fn reprovisioning_a_bound_session_cannot_replace_native_identity_or_add_runtime() {
    let h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    let view = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    let entry = h.app.clients().get("acp").unwrap().clone();
    let result = entry
        .session
        .unwrap()
        .provision(
            h.app.event_ingest_service(),
            h.root.path(),
            pontia_runtime::RuntimeStartRequest {
                reasoning_effort: None,
                launch_mode: Default::default(),
                mode: Default::default(),
                model: None,
                session_id: session.clone(),
                runtime_id: Some("another-runtime".into()),
                client_type: "acp".into(),
                workspace: Some(h.root.path().display().to_string()),
                workspace_name: None,
                handle: None,
                start_command: None,
                environment: BTreeMap::new(),
            },
        )
        .await;
    assert!(matches!(result, Err(Error::StateConflict(_))));
    let after = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after.runtimes, view.runtimes);
    assert_eq!(h.requests("session/new"), 1);
    h.stop().await;
}

#[test]
fn composite_identity_is_reversible_and_namespaces_native_ids() {
    let key = identity::encode("a\"\\雪", " s\n\t ").unwrap();
    assert_eq!(identity::decode(&key).unwrap(), ["a\"\\雪", " s\n\t "]);
    assert_ne!(
        identity::encode("first", "same").unwrap(),
        identity::encode("second", "same").unwrap()
    );
    assert_eq!(
        identity::encode("first", "native").unwrap(),
        r#"["first","native"]"#
    );
    for invalid in [
        r#"["a", "b"]"#,
        r#"["a","b"]
"#,
        r#"["a"]"#,
        r#"["a","b","c"]"#,
        r#"["a",1]"#,
        r#"["","b"]"#,
        r#"["a",""]"#,
        r#"["\u0061","b"]"#,
    ] {
        assert!(identity::decode(invalid).is_err(), "accepted {invalid}");
    }
}

#[tokio::test]
async fn creation_immediately_initializes_peer_and_persists_one_identity_and_runtime() {
    let h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    let view = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view.state, "idle");
    assert!(view.capabilities.accept_task);
    assert!(!view.capabilities.interrupt);
    assert!(view.capabilities.timeline);
    assert_eq!(view.runtimes.len(), 1);
    assert_eq!(view.runtimes[0].role, "acp");
    assert_eq!(view.runtimes[0].state, "running");
    assert!(
        view.runtimes[0]
            .start_command
            .as_ref()
            .unwrap()
            .contains("argument with spaces; not a shell")
    );
    let binding = pontia_agent_control::AgentBindingService::new(h.app.db())
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(binding.client_session_key, r#"["first","native-id"]"#);
    assert_eq!(
        binding.metadata,
        json!({"agent_info":{"name":"fixture","title":"Test Agent","version":"arbitrary-release","_meta":{"build":"fixture-build"}},"system_prompt_injected":false})
    );
    let startup = h
        .wire()
        .into_iter()
        .find(|value| value.get("startup").is_some())
        .unwrap();
    assert_eq!(startup["startup"]["cwd"], h.root.path().to_str().unwrap());
    assert_eq!(
        startup["startup"]["argv"],
        json!(["argument with spaces; not a shell"])
    );
    assert_eq!(startup["startup"]["literal"], "${NOT_EXPANDED} ~ *");
    assert_eq!(h.requests("session/new"), 1);
    assert_eq!(h.requests("session/prompt"), 0);
    h.app
        .session_commands()
        .terminate_session(&session)
        .await
        .unwrap();
    assert_eq!(
        h.app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .unwrap()
            .state,
        "exited"
    );
    assert_eq!(h.events(&session, "turn.completed").await, 0);
    h.stop().await;
}

#[tokio::test]
async fn rejects_relay_attachment_with_an_unbound_native_identity() {
    use pontia_agent_control::ipc::{
        control_socket_path,
        rpc::{MAX_FRAME_BYTES, PROTOCOL_VERSION, RpcPeer},
    };
    use tokio::net::UnixStream;

    let h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    let runtime: String =
        sqlx::query_scalar("SELECT runtime_id FROM session_runtimes WHERE session_id=?")
            .bind(&session)
            .fetch_one(&h.app.db())
            .await
            .unwrap();
    let stream = UnixStream::connect(control_socket_path(h.root.path()).unwrap())
        .await
        .unwrap();
    let (peer, _requests) = RpcPeer::new(stream);

    let response = peer
        .request(
            "runtime.attach",
            json!({
                "version": PROTOCOL_VERSION,
                "session_id": session,
                "runtime_id": runtime,
                "client_session_key": identity::encode("first", "other-native").unwrap(),
            }),
            MAX_FRAME_BYTES,
            false,
        )
        .await
        .unwrap();

    assert_eq!(response["error"]["code"], -32009);
    h.stop().await;
}

#[tokio::test]
async fn missing_minimum_capabilities_rejects_before_new_and_cleans_peer() {
    for flag in ["ACP_NO_LOAD", "ACP_NO_CLOSE"] {
        let h = Harness::new(&[(flag, "1")]).await;
        assert!(matches!(
            h.create("first").await,
            Err(Error::Unsupported(_))
        ));
        assert_eq!(h.requests("session/new"), 0);
        let session: String = sqlx::query_scalar("SELECT session_id FROM sessions")
            .fetch_one(&h.app.db())
            .await
            .unwrap();
        assert!(
            pontia_agent_control::AgentBindingService::new(h.app.db())
                .binding_for_session(&session)
                .await
                .unwrap()
                .is_none()
        );
        h.wait_runtime_exited(&session).await;
        assert!(
            !h.app
                .queries()
                .get_session(&session)
                .await
                .unwrap()
                .unwrap()
                .capabilities
                .accept_task
        );
        assert_eq!(h.events(&session, "session.ready").await, 0);
        h.stop().await;
    }
}

#[tokio::test]
async fn input_is_async_streams_without_persisting_output_and_uses_standard_stop_results() {
    let h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    for (index, reason, expected) in [
        (1, "end_turn", "completed"),
        (2, "max_tokens", "failed"),
        (3, "max_turn_requests", "failed"),
        (4, "refusal", "failed"),
        (5, "cancelled", "interrupted"),
    ] {
        let turn = tokio::time::timeout(
            Duration::from_secs(3),
            h.app
                .turn_commands()
                .start_turn(&session, reason.into(), json!({})),
        )
        .await
        .unwrap()
        .unwrap()
        .unwrap();
        assert_eq!(h.events(&session, "turn.started").await, index - 1);
        h.release(&format!("update-{index}"));
        h.wait_turn(&session, &turn.turn_id, "running").await;
        assert!(
            h.app
                .queries()
                .get_session(&session)
                .await
                .unwrap()
                .unwrap()
                .capabilities
                .interrupt
        );
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if h.app
                    .live_output()
                    .snapshot(&session, &turn.turn_id)
                    .is_some()
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        let snapshot = h
            .app
            .live_output()
            .snapshot(&session, &turn.turn_id)
            .unwrap();
        assert!(
            matches!(&snapshot.items[0], pontia_agent_control::LiveOutputItem::AssistantText { text, .. } if text == "streamed answer")
        );
        h.release(&format!("release-{index}"));
        h.wait_turn(&session, &turn.turn_id, expected).await;
        let stop_reason: String = sqlx::query_scalar("SELECT json_extract(payload, '$.stopReason') FROM events WHERE turn_id=? AND event_type=?")
            .bind(&turn.turn_id).bind(format!("turn.{expected}")).fetch_one(&h.app.db()).await.unwrap();
        assert_eq!(stop_reason, reason);
        for kind in ["turn.started".to_string(), format!("turn.{expected}")] {
            let report_key: String = sqlx::query_scalar(
                "SELECT report_key FROM events WHERE turn_id=? AND event_type=?",
            )
            .bind(&turn.turn_id)
            .bind(&kind)
            .fetch_one(&h.app.db())
            .await
            .unwrap();
            assert_eq!(report_key, format!("acp:{}:{kind}", turn.turn_id));
        }
        assert!(
            !h.app
                .queries()
                .get_session(&session)
                .await
                .unwrap()
                .unwrap()
                .capabilities
                .interrupt
        );
    }
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM events WHERE payload LIKE '%streamed answer%'")
            .fetch_one(&h.app.db())
            .await
            .unwrap();
    assert_eq!(count, 0);
    assert_eq!(h.requests("session/prompt"), 5);
    assert!(!h.wire().iter().any(|item| item["overlap"] == true));
    h.stop().await;
}

#[tokio::test]
async fn cancel_keeps_prompt_active_and_inbox_queued_until_final_response() {
    let h = Harness::new(&[("ACP_CANCEL_UPDATE", "1")]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.wait_turn(&session, &turn.turn_id, "running").await;
    h.app
        .turn_commands()
        .interrupt_turn(&session, &turn.turn_id)
        .await
        .unwrap();
    h.app
        .inbox_commands()
        .send(&session, "end_turn".into(), SendMode::Queue)
        .await
        .unwrap();
    assert_eq!(h.events(&session, "turn.interrupted").await, 0);
    assert_eq!(h.requests("session/prompt"), 1);
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let snapshot = h.app.live_output().snapshot(&session, &turn.turn_id);
            if snapshot.is_some_and(|snapshot| matches!(&snapshot.items[0], pontia_agent_control::LiveOutputItem::AssistantText { text, .. } if text.ends_with(" after cancel"))) { break; }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }).await.unwrap();
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "interrupted").await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while h.requests("session/prompt") != 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert!(
        h.app
            .turn_commands()
            .interrupt_turn(&session, &turn.turn_id)
            .await
            .is_err()
    );
    assert_eq!(h.requests("session/cancel"), 1);
    h.release("update-2");
    h.release("release-2");
    tokio::time::timeout(Duration::from_secs(5), async {
        while h.events(&session, "turn.completed").await != 1 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert!(!h.wire().iter().any(|item| item["overlap"] == true));
    h.stop().await;
}

#[tokio::test]
async fn interrupt_after_prompt_completion_reports_state_changed() {
    let h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;

    let clients = h.app.clients();
    let target = pontia_agent_control::runtime::ControlTarget::resolve(
        &h.app.db(),
        &clients,
        &session,
        None,
    )
    .await
    .unwrap();
    let client = clients.get("acp").unwrap().session.as_ref().unwrap();
    let error = client
        .interrupt(h.app.event_ingest_service(), &target)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        pontia_agent_control::DeliveryError::StateChanged(_)
    ));
    assert_eq!(h.requests("session/cancel"), 0);
    h.stop().await;
}

#[tokio::test]
async fn final_response_without_updates_confirms_started_before_terminal() {
    let h = Harness::new(&[("ACP_NO_UPDATES", "1")]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    conformance::assert_first_ready(&h.app, &session).await;
    conformance::assert_completed_turn_boundaries(&h.app, &session, &turn.turn_id).await;
    h.stop().await;
}

#[tokio::test]
async fn crash_reports_turn_and_session_failure_while_shutdown_preserves_the_turn() {
    for flags in [vec![("ACP_DROP_PROMPT", "1")], vec![]] {
        let h = Harness::new(&flags).await;
        let session = h.create("first").await.unwrap();
        let turn = h
            .app
            .turn_commands()
            .start_turn(&session, "end_turn".into(), json!({}))
            .await
            .unwrap()
            .unwrap();
        h.release("update-1");
        h.wait_turn(&session, &turn.turn_id, "running").await;
        if !flags.is_empty() {
            h.release("release-1");
        } else {
            h.app.shutdown().notify();
        }
        if !flags.is_empty() {
            h.wait_runtime_exited(&session).await;
            h.wait_turn(&session, &turn.turn_id, "failed").await;
            let payload: String = sqlx::query_scalar("SELECT payload FROM events WHERE session_id=? AND event_type='session.error' ORDER BY rowid LIMIT 1")
                .bind(&session).fetch_one(&h.app.db()).await.unwrap();
            let payload: Value = serde_json::from_str(&payload).unwrap();
            assert_eq!(payload["exit_code"], 23);
            assert_eq!(payload["failure"]["category"], "client_process");
            assert!(
                payload["stderr_tail"]
                    .as_str()
                    .unwrap()
                    .contains("fixture crash diagnostic")
            );
            assert_eq!(h.events(&session, "turn.failed").await, 1);
            h.stop().await;
            continue;
        } else {
            tokio::time::timeout(Duration::from_secs(5), async {
                while h
                    .app
                    .queries()
                    .get_session(&session)
                    .await
                    .unwrap()
                    .unwrap()
                    .capabilities
                    .accept_task
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap();
            assert_eq!(h.events(&session, "runtime.exited").await, 0);
        }
        let view = h
            .app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .unwrap();
        assert!(!view.capabilities.accept_task);
        assert_eq!(view.state, "busy");
        for event in [
            "session.exited",
            "turn.failed",
            "turn.interrupted",
            "turn.completed",
        ] {
            assert_eq!(h.events(&session, event).await, 0);
        }
        assert_eq!(h.requests("session/prompt"), 1);
        h.stop().await;
    }
}

#[tokio::test]
async fn unknown_stop_reason_fails_the_turn_with_the_native_code() {
    let h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "extension_completed".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.wait_turn(&session, &turn.turn_id, "running").await;
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "failed").await;
    let failure = h
        .app
        .queries()
        .get_turn(&session, &turn.turn_id)
        .await
        .unwrap()
        .unwrap()
        .failure
        .unwrap();
    assert_eq!(failure.code.as_deref(), Some("extension_completed"));
    assert_eq!(
        failure.category,
        pontia_core::domain::FailureCategory::Protocol
    );
    assert_eq!(h.events(&session, "runtime.exited").await, 0);
    h.stop().await;
}

#[tokio::test]
async fn conditional_exit_preserves_an_active_prompt_and_pending_permissions() {
    use pontia_agent_control::{
        client_contract::{ClientExitMode, ClientExitOutcome},
        runtime::ControlTarget,
    };
    let h = Harness::new(&[("ACP_PERMISSION", "1")]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    let clients = h.app.clients();
    let adapter = clients.get("acp").unwrap().session.as_ref().unwrap();
    let target = ControlTarget::resolve(&h.app.db(), &clients, &session, None)
        .await
        .unwrap();
    for permissions_pending in [false, true] {
        if permissions_pending {
            h.release("update-1");
            h.wait_interactions(&session, 3).await;
        }
        assert_eq!(
            adapter
                .exit(
                    h.app.event_ingest_service(),
                    &target,
                    ClientExitMode::IfIdle
                )
                .await
                .unwrap(),
            ClientExitOutcome::Busy
        );
    }
    assert_eq!(h.requests("session/close"), 0);
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    let commands = h.app.session_commands();
    assert!(commands.exit_if_idle(&session).await.unwrap());
    assert_eq!(h.events(&session, "session.exited").await, 1);
    assert!(commands.exit_if_idle(&session).await.unwrap());
    assert_eq!(h.requests("session/close"), 1);
    h.stop().await;
}

#[tokio::test]
async fn conditional_exit_reports_unknown_when_the_close_receipt_is_lost() {
    let h = Harness::new(&[("ACP_DROP_CLOSE", "1")]).await;
    let session = h.create("first").await.unwrap();
    assert!(matches!(
        h.app.session_commands().exit_if_idle(&session).await,
        Err(Error::ControlUnknown(_))
    ));
    tokio::time::timeout(Duration::from_secs(5), async {
        while h.events(&session, "session.exited").await == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    h.stop().await;
}

#[tokio::test]
async fn abandoned_close_with_lost_receipt_retires_the_active_turn() {
    abandoned_close("1").await;
}

#[tokio::test]
async fn abandoned_close_with_successful_receipt_retires_the_active_turn() {
    abandoned_close("0").await;
}

async fn abandoned_close(drop_receipt: &str) {
    let h = Harness::new(&[("ACP_HOLD_CLOSE", "1"), ("ACP_DROP_CLOSE", drop_receipt)]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.wait_turn(&session, &turn.turn_id, "running").await;
    let commands = h.app.session_commands();
    let target = session.clone();
    let close = tokio::spawn(async move { commands.terminate_session(&target).await });
    h.wait_requests("session/close", 1).await;
    close.abort();
    assert!(close.await.unwrap_err().is_cancelled());
    assert_eq!(h.events(&session, "session.exited").await, 0);
    h.release("release-close");
    h.wait_turn(&session, &turn.turn_id, "interrupted").await;
    let view = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view.state, "exited");
    assert_eq!(view.runtimes[0].state, "exited");
    assert_eq!(h.events(&session, "session.exited").await, 1);
    h.stop().await;
}

#[tokio::test]
async fn conditional_exit_reports_unknown_when_a_connected_agent_withholds_the_receipt() {
    let h = Harness::new(&[("ACP_HOLD_CLOSE", "1")]).await;
    let session = h.create("first").await.unwrap();
    let commands = h.app.session_commands();
    let target = session.clone();
    let exit = tokio::spawn(async move { commands.exit_if_idle(&target).await });
    h.wait_requests("session/close", 1).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(31)).await;
    let result = exit.await.unwrap();
    tokio::time::resume();
    assert!(matches!(result, Err(Error::ControlUnknown(_))));
    assert_eq!(h.events(&session, "session.exited").await, 0);
    h.release("release-close");
    tokio::time::timeout(Duration::from_secs(5), async {
        while h.events(&session, "session.exited").await == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert!(
        h.app
            .session_commands()
            .exit_if_idle(&session)
            .await
            .unwrap()
    );
    assert_eq!(h.requests("session/close"), 1);
    h.stop().await;
}

#[tokio::test]
async fn failed_close_does_not_exit_session_or_terminate_peer() {
    let h = Harness::new(&[("ACP_HOLD_CLOSE", "1"), ("ACP_CLOSE_FAIL", "1")]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    let commands = h.app.session_commands();
    let target = session.clone();
    let close = tokio::spawn(async move { commands.terminate_session(&target).await });
    h.wait_requests("session/close", 1).await;

    h.release("update-1");
    h.wait_turn(&session, &turn.turn_id, "running").await;
    h.release("release-close");
    assert!(close.await.unwrap().is_err());
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    assert_eq!(h.events(&session, "session.exited").await, 0);
    let view = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view.runtimes[0].state, "running");
    assert!(view.capabilities.accept_task);
    h.stop().await;
}

#[tokio::test]
async fn agent_namespaces_isolate_equal_native_ids_and_duplicate_binding_is_rejected() {
    let h = Harness::new(&[]).await;
    let first = h.create("first").await.unwrap();
    let second = h.create("second").await.unwrap();
    assert_ne!(first, second);
    assert!(h.create("first").await.is_err());
    let bindings: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM agent_bindings")
        .fetch_one(&h.app.db())
        .await
        .unwrap();
    assert_eq!(bindings, 2);
    for session in [&first, &second] {
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM session_runtimes WHERE session_id=?")
                .bind(session)
                .fetch_one(&h.app.db())
                .await
                .unwrap();
        assert_eq!(count, 1);
    }
    h.stop().await;
}

#[tokio::test]
async fn permission_choices_preserve_all_scopes_and_native_ids_without_blocking_prompt_messages() {
    use pontia_agent_control::interactions::{
        InteractionError, InteractionIntent, InteractionState,
    };
    let h = Harness::new(&[("ACP_PERMISSION", "1")]).await;
    let session = h.create("first").await.unwrap();
    for (ordinal, selected) in [
        (1, "once:原"),
        (2, "always:原"),
        (3, "reject-once"),
        (4, "reject-always"),
    ] {
        let turn = h
            .app
            .turn_commands()
            .start_turn(&session, "end_turn".into(), json!({}))
            .await
            .unwrap()
            .unwrap();
        h.release(&format!("update-{ordinal}"));
        let records = h.wait_interactions(&session, ordinal * 3).await;
        let records: Vec<_> = records
            .into_iter()
            .filter(|i| i.turn_id.as_deref() == Some(&turn.turn_id))
            .collect();
        assert_eq!(records.len(), 3);
        h.wait_turn(&session, &turn.turn_id, "running").await;
        let expected_id = if ordinal % 2 == 0 {
            json!(format!("permission-{ordinal}"))
        } else {
            json!(700 + ordinal)
        };
        let locator = format!(
            "request:{}",
            expected_id
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| expected_id.to_string())
        );
        let record = records
            .iter()
            .find(|record| {
                record
                    .description
                    .as_ref()
                    .is_some_and(|text| text.contains(&locator))
            })
            .unwrap();
        assert_eq!(
            record
                .options
                .iter()
                .map(|o| (o.key.as_str(), &o.intent))
                .collect::<Vec<_>>(),
            vec![
                ("once:原", &InteractionIntent::Positive),
                ("always:原", &InteractionIntent::Positive),
                ("reject-once", &InteractionIntent::Negative),
                ("reject-always", &InteractionIntent::Negative),
            ]
        );
        let public = serde_json::to_string(record).unwrap();
        assert!(!public.contains("requestId"));
        assert!(public.contains("cargo test -p pontia-client-acp"));
        assert!(public.contains("/workspace/src/main.rs:42"));
        assert!(public.contains("\\\"cwd\\\": \\\"/workspace\\\""));
        assert!(matches!(
            h.app
                .interactions()
                .respond(&h.app, &session, &record.interaction_id, "not-offered")
                .await,
            Err(InteractionError::InvalidOption)
        ));
        let service = h.app.interactions();
        let (first, concurrent) = tokio::join!(
            service.respond(&h.app, &session, &record.interaction_id, selected),
            service.respond(&h.app, &session, &record.interaction_id, selected)
        );
        assert!(first.is_ok() || concurrent.is_ok());
        for result in [&first, &concurrent] {
            if let Err(error) = result {
                assert!(matches!(error, InteractionError::Resolving));
            }
        }
        let repeated = h
            .app
            .interactions()
            .respond(&h.app, &session, &record.interaction_id, "different")
            .await
            .unwrap();
        assert_eq!(
            repeated.response.unwrap(),
            InteractionResponse::choice(selected)
        );
        // Leave the other two requests pending: the final prompt response must still be read.
        h.release(&format!("release-{ordinal}"));
        h.wait_turn(&session, &turn.turn_id, "completed").await;
        for other in records
            .iter()
            .filter(|other| other.interaction_id != record.interaction_id)
        {
            h.wait_interaction_state(&session, &other.interaction_id, InteractionState::Expired)
                .await;
        }
        assert_eq!(
            h.app
                .interactions()
                .get(&session, &record.interaction_id)
                .await
                .unwrap()
                .state,
            InteractionState::Resolved
        );
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let responses: Vec<_> = h
                    .wire()
                    .into_iter()
                    .filter(|r| {
                        r["result"]["outcome"]["outcome"] == "selected"
                            && r["result"]["outcome"]["optionId"] == selected
                    })
                    .collect();
                if responses.len() == 1 {
                    assert_eq!(responses[0]["id"], expected_id);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    }
    assert_eq!(h.requests("session/prompt"), 4);
    h.stop().await;
}

#[tokio::test]
async fn prompt_cancel_replies_cancelled_to_every_pending_request_without_finishing_turn() {
    use pontia_agent_control::interactions::{InteractionError, InteractionState};
    let h = Harness::new(&[("ACP_PERMISSION", "1")]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    let records = h.wait_interactions(&session, 3).await;
    h.wait_turn(&session, &turn.turn_id, "running").await;
    h.app
        .turn_commands()
        .interrupt_turn(&session, &turn.turn_id)
        .await
        .unwrap();
    for record in records {
        h.wait_interaction_state(&session, &record.interaction_id, InteractionState::Expired)
            .await;
        assert!(matches!(
            h.app
                .interactions()
                .respond(&h.app, &session, &record.interaction_id, "once:原")
                .await,
            Err(InteractionError::Expired)
        ));
    }
    tokio::time::timeout(Duration::from_secs(3), async {
        while h
            .wire()
            .iter()
            .filter(|r| r["result"]["outcome"]["outcome"] == "cancelled")
            .count()
            != 3
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let replies: Vec<_> = h
        .wire()
        .into_iter()
        .filter(|r| r.get("result").is_some())
        .collect();
    for id in [json!(701), json!("permission-1"), json!("unanswered-1")] {
        assert_eq!(
            replies
                .iter()
                .filter(
                    |r| r["id"] == id && r["result"] == json!({"outcome":{"outcome":"cancelled"}})
                )
                .count(),
            1
        );
    }
    assert_eq!(h.events(&session, "turn.interrupted").await, 0);
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "interrupted").await;
    h.stop().await;
}

#[tokio::test]
async fn native_request_cancellation_expires_only_its_own_interaction() {
    use pontia_agent_control::interactions::{InteractionError, InteractionState};
    let h = Harness::new(&[("ACP_PERMISSION", "1"), ("ACP_NATIVE_CANCEL", "1")]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    let records = h.wait_interactions(&session, 3).await;
    h.release("native-cancel-1");
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let page = h
                .app
                .interactions()
                .list(&session, None, 50, None)
                .await
                .unwrap();
            if page
                .interactions
                .iter()
                .filter(|i| i.state == InteractionState::Expired)
                .count()
                == 1
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    for record in records {
        let current = h
            .app
            .interactions()
            .get(&session, &record.interaction_id)
            .await
            .unwrap();
        let result = h
            .app
            .interactions()
            .respond(&h.app, &session, &record.interaction_id, "always:原")
            .await;
        if current.state == InteractionState::Expired {
            assert!(matches!(result, Err(InteractionError::Expired)));
        } else {
            assert_eq!(result.unwrap().state, InteractionState::Resolved);
        }
    }
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    assert!(
        !h.wire()
            .iter()
            .any(|r| r["id"] == "unanswered-1" && r.get("result").is_some())
    );
    h.stop().await;
}

#[tokio::test]
async fn disconnect_and_close_expire_pending_permissions_without_replaying_on_another_peer() {
    use pontia_agent_control::interactions::{InteractionError, InteractionState};
    for close in [false, true] {
        let h = Harness::new(&[("ACP_PERMISSION", "1"), ("ACP_DROP_PROMPT", "1")]).await;
        let session = h.create("first").await.unwrap();
        let turn = h
            .app
            .turn_commands()
            .start_turn(&session, "end_turn".into(), json!({}))
            .await
            .unwrap()
            .unwrap();
        h.release("update-1");
        let records = h.wait_interactions(&session, 3).await;
        h.wait_turn(&session, &turn.turn_id, "running").await;
        if close {
            h.app
                .session_commands()
                .terminate_session(&session)
                .await
                .unwrap();
        } else {
            h.release("release-1");
        }
        h.wait_runtime_exited(&session).await;
        if close {
            h.wait_turn(&session, &turn.turn_id, "interrupted").await;
        } else {
            h.wait_ready(&session, 2).await;
        }
        let other = h.create("second").await.unwrap();
        for record in records {
            h.wait_interaction_state(&session, &record.interaction_id, InteractionState::Expired)
                .await;
            assert!(matches!(
                h.app
                    .interactions()
                    .respond(&h.app, &session, &record.interaction_id, "once:原")
                    .await,
                Err(InteractionError::Expired)
            ));
            assert!(matches!(
                h.app
                    .interactions()
                    .respond(&h.app, &other, &record.interaction_id, "once:原")
                    .await,
                Err(InteractionError::NotFound)
            ));
        }
        assert!(!h.wire().iter().any(|r| r.get("result").is_some()));
        assert_eq!(h.events(&session, "turn.completed").await, 0);
        assert_eq!(h.events(&session, "turn.interrupted").await, 0);
        h.stop().await;
    }
}

#[tokio::test]
async fn permission_response_flush_does_not_block_incoming_updates_under_pipe_backpressure() {
    use pontia_agent_control::interactions::InteractionState;
    let h = Harness::new(&[("ACP_PERMISSION", "1"), ("ACP_REPLY_BACKPRESSURE", "1")]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    let record = h.wait_interactions(&session, 1).await.remove(0);
    h.wait_turn(&session, &turn.turn_id, "running").await;
    let app = h.app.clone();
    let response_session = session.clone();
    let response_id = record.interaction_id.clone();
    let responding = tokio::spawn(async move {
        app.interactions()
            .respond(&app, &response_session, &response_id, &"x".repeat(262144))
            .await
    });
    h.wait_interaction_state(
        &session,
        &record.interaction_id,
        InteractionState::Resolving,
    )
    .await;
    h.wait_session_state(&session, "waiting_for_interaction")
        .await;
    assert_eq!(h.events(&session, "interaction.unblocked").await, 0);
    h.release("backpressure-1");
    let result = tokio::time::timeout(Duration::from_secs(5), responding)
        .await
        .expect("incoming updates must drain while the response waits for stdin capacity")
        .unwrap()
        .unwrap();
    assert_eq!(result.state, InteractionState::Resolved);
    h.wait_session_state(&session, "busy").await;
    assert_eq!(h.events(&session, "interaction.unblocked").await, 1);
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    h.stop().await;
}

#[tokio::test]
async fn load_replay_reads_user_and_agent_history_without_creating_execution_facts() {
    let h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    assert!(h.history(&session).await.unwrap().items.is_empty());
    let mut turns = Vec::new();
    for ordinal in 1..=2 {
        let turn = h
            .app
            .turn_commands()
            .start_turn(&session, "end_turn".into(), json!({}))
            .await
            .unwrap()
            .unwrap();
        h.release(&format!("update-{ordinal}"));
        h.wait_turn(&session, &turn.turn_id, "running").await;
        // A live read must not issue session/load into the active prompt.
        let loads = h.requests("session/load");
        let live = h.history(&session).await.unwrap();
        assert_eq!(h.requests("session/load"), loads);
        assert!(
            live.items
                .iter()
                .any(|item| item.turn_id.as_deref() == Some(&turn.turn_id)
                    && item.item.role == "assistant")
        );
        h.release(&format!("release-{ordinal}"));
        h.wait_turn(&session, &turn.turn_id, "completed").await;
        turns.push(turn.turn_id);
    }
    let page = h.history(&session).await.unwrap();
    // The existing chat consumer orders untimestamped native items by item ID.
    assert!(
        page.items
            .windows(2)
            .all(|pair| pair[0].item.item_id < pair[1].item.item_id)
    );
    let messages: Vec<_> = page
        .items
        .iter()
        .map(|item| {
            (
                item.turn_id.as_deref().unwrap(),
                item.item.role.as_str(),
                item.item.content_preview.as_str(),
            )
        })
        .collect();
    assert_eq!(
        messages,
        vec![
            (turns[0].as_str(), "user", "end_turn"),
            (turns[0].as_str(), "assistant", "streamed answer"),
            (turns[1].as_str(), "user", "end_turn"),
            (turns[1].as_str(), "assistant", "streamed answer")
        ]
    );
    assert_eq!(h.events(&session, "turn.started").await, 2);
    assert_eq!(h.events(&session, "turn.completed").await, 2);
    let copied: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM events WHERE payload LIKE '%streamed answer%'")
            .fetch_one(&h.app.db())
            .await
            .unwrap();
    assert_eq!(copied, 0);
    h.stop().await;
}

#[tokio::test]
async fn service_restart_loads_the_bound_agent_identity_and_preserves_runtime_and_history() {
    let mut h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    let before = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    let binding = pontia_agent_control::AgentBindingService::new(h.app.db())
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    // Selection metadata is not the authority for an already-bound Session.
    sqlx::query("UPDATE sessions SET metadata=? WHERE session_id=?")
        .bind(r#"{"acp_agent_id":"second"}"#)
        .bind(&session)
        .execute(&h.app.db())
        .await
        .unwrap();
    h.restart().await;
    h.wait_ready(&session, 2).await;
    let after = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    let restored = pontia_agent_control::AgentBindingService::new(h.app.db())
        .binding_for_session(&session)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(restored.id, binding.id);
    assert_eq!(restored.client_session_key, binding.client_session_key);
    assert_eq!(after.runtimes.len(), 1);
    assert_eq!(after.runtimes[0].runtime_id, before.runtimes[0].runtime_id);
    assert_eq!(
        after.runtimes[0].process_fingerprint,
        before.runtimes[0].process_fingerprint
    );
    assert_eq!(h.requests("session/new"), 1);
    assert_eq!(h.requests("session/prompt"), 1);
    let history = h.history(&session).await.unwrap();
    assert_eq!(history.items.len(), 2);
    assert!(
        history
            .items
            .iter()
            .all(|item| item.turn_id.as_deref() == Some(&turn.turn_id))
    );
    assert_eq!(history.items[1].item.content_preview, "streamed answer");
    assert_eq!(h.events(&session, "turn.completed").await, 1);
    h.stop().await;
}

#[tokio::test]
async fn lost_prompt_reconnect_expires_permissions_and_fails_the_turn_without_replay() {
    use pontia_agent_control::interactions::InteractionState;
    let h = Harness::new(&[("ACP_PERMISSION", "1"), ("ACP_DROP_PROMPT", "1")]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    let records = h.wait_interactions(&session, 3).await;
    h.wait_turn(&session, &turn.turn_id, "running").await;
    h.release("release-1");
    h.wait_ready(&session, 2).await;
    for record in records {
        h.wait_interaction_state(&session, &record.interaction_id, InteractionState::Expired)
            .await;
    }
    let view = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view.runtimes.len(), 1);
    assert_eq!(view.state, "idle");
    assert!(view.capabilities.accept_task);
    assert!(!view.capabilities.interrupt);
    assert!(view.capabilities.timeline);
    assert_eq!(h.history(&session).await.unwrap().items.len(), 2);
    assert_eq!(h.requests("initialize"), 2);
    assert_eq!(h.requests("session/new"), 1);
    assert_eq!(h.requests("session/prompt"), 1);
    assert!(!h.wire().iter().any(|frame| frame.get("result").is_some()));
    assert_eq!(h.events(&session, "turn.failed").await, 1);
    for kind in ["session.exited", "turn.completed", "turn.interrupted"] {
        assert_eq!(h.events(&session, kind).await, 0);
    }
    h.stop().await;
}

#[tokio::test]
async fn backpressured_prompt_writes_do_not_report_a_live_history_source_as_unavailable() {
    let h = Harness::new(&[("ACP_PAUSE_INPUT_AFTER_LOAD", "1")]).await;
    let session = h.create("first").await.unwrap();
    assert!(
        h.app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .unwrap()
            .capabilities
            .timeline
    );
    tokio::time::timeout(Duration::from_secs(5), async {
        while !h.root.path().join("input-paused").exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let submission = tokio::spawn({
        let app = h.app.clone();
        let session = session.clone();
        async move {
            app.inbox_commands()
                .send(
                    &session,
                    InputPayload::new("x".repeat(2 * 1024 * 1024)),
                    SendMode::Queue,
                )
                .await
        }
    });
    let detail = tokio::spawn({
        let app = h.app.clone();
        let session = session.clone();
        async move { app.queries().get_session(&session).await.unwrap().unwrap() }
    });
    assert_eq!(h.requests("session/prompt"), 0);
    h.release("resume-input");
    tokio::time::timeout(Duration::from_secs(5), submission)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    h.wait_requests("session/prompt", 1).await;
    let view = detail.await.unwrap();
    assert!(view.capabilities.timeline);
    assert!(view.timeline_unavailable_reason.is_none());
    h.stop().await;
}

#[tokio::test]
async fn failed_history_load_is_not_empty_success_and_can_be_reprobed() {
    let h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    h.release("load-fail");
    assert!(h.history(&session).await.is_err());
    let failed = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    assert!(failed.capabilities.timeline);
    assert!(failed.timeline_unavailable_reason.is_none());
    std::fs::remove_file(h.root.path().join("load-fail")).unwrap();
    let restored = h.history(&session).await.unwrap();
    assert_eq!(restored.items.len(), 2);
    assert_eq!(h.requests("session/new"), 1);
    h.stop().await;
}

#[tokio::test]
async fn invalid_terminal_replay_keeps_the_observed_completed_turn_readable() {
    let h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    std::fs::write(
        h.root.path().join("history.jsonl"),
        concat!(
            "{\"sessionUpdate\":\"user_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\"different input\"}}\n",
            "{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\"different answer\"}}\n"
        ),
    )
    .unwrap();

    let workflows = WorkflowState::new(h.app.db(), &h.app).await.unwrap();
    workflows
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("origin".into()),
                workflow_id: "wf_invalid_replay".into(),
                title: "Invalid replay".into(),
                cwd: h.root.path().display().to_string(),
                state: "running".into(),
            },
            vec![
                CreateWorkflowNodeRecord {
                    node_id: "node_root".into(),
                    workflow_id: "wf_invalid_replay".into(),
                    node_key: "root".into(),
                    depends_on: vec![],
                    step_index: 0,
                    phase: "Research".into(),
                    title: "Root".into(),
                    instructions: "Produce output".into(),
                    execution_profile_id: Some("writer".into()),
                },
                CreateWorkflowNodeRecord {
                    node_id: "node_child".into(),
                    workflow_id: "wf_invalid_replay".into(),
                    node_key: "child".into(),
                    depends_on: vec!["root".into()],
                    step_index: 1,
                    phase: "Writing".into(),
                    title: "Child".into(),
                    instructions: "Use the root output".into(),
                    execution_profile_id: Some("writer".into()),
                },
            ],
        )
        .await
        .unwrap();
    workflows
        .bind_node_session("node_root", &session)
        .await
        .unwrap();
    let sessions = WorkflowSessionCreator::default();
    WorkflowRuntime::with_services(workflows.clone(), &h.app, sessions.clone())
        .reconcile("wf_invalid_replay")
        .await
        .unwrap();

    let root = workflows.get_node("node_root").await.unwrap().unwrap();
    assert_eq!(root.final_reply.as_deref(), Some("streamed answer"));
    assert!(root.completed_at.is_some());
    let child = workflows.get_node("node_child").await.unwrap().unwrap();
    assert_eq!(child.session_id.as_deref(), Some("downstream-session"));
    {
        let requests = sessions.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(
            requests[0]
                .initial_task
                .as_ref()
                .unwrap()
                .input
                .contains("streamed answer")
        );
    }
    h.stop().await;
}

#[tokio::test]
async fn empty_history_is_distinct_from_a_failed_or_unassociated_replay() {
    let mut h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    assert!(h.history(&session).await.unwrap().items.is_empty());
    for marker in ["load-fail", "orphan-replay"] {
        let loads = h.requests("session/load");
        h.release(marker);
        h.restart().await;
        h.wait_requests("session/load", loads + 1).await;
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match h.history(&session).await {
                    Err(pontia_agent_control::TurnTimelineServiceError::Pending(_)) => {
                        tokio::task::yield_now().await
                    }
                    Err(_) => break,
                    Ok(page) => panic!("invalid replay returned {page:?}"),
                }
            }
        })
        .await
        .unwrap();
        std::fs::remove_file(h.root.path().join(marker)).unwrap();
        assert!(h.history(&session).await.unwrap().items.is_empty());
    }
    assert_eq!(h.events(&session, "turn.started").await, 0);
    h.stop().await;
}

#[tokio::test]
async fn replay_for_another_native_session_is_unavailable_not_empty_history() {
    let h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    h.release("wrong-replay");
    assert!(h.history(&session).await.is_err());
    let view = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    assert!(view.capabilities.timeline);
    assert!(view.timeline_unavailable_reason.is_none());
    assert_eq!(h.events(&session, "turn.started").await, 1);
    assert_eq!(h.events(&session, "turn.completed").await, 1);
    h.stop().await;
}

#[tokio::test]
async fn shutdown_lock_prevents_automatic_replacement_of_an_exited_agent() {
    let h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    let prior_loads = h.requests("session/load");
    let lock = pontia_runtime::launch_lock::shutdown(h.app.pontia_home()).unwrap();
    h.crash_agent(&session);
    h.wait_runtime_exited(&session).await;
    let recovered = tokio::time::timeout(
        Duration::from_secs(2),
        h.wait_requests("session/load", prior_loads + 1),
    )
    .await;
    assert!(
        recovered.is_err(),
        "ACP created a replacement during shutdown"
    );
    assert_eq!(h.events(&session, "runtime.starting").await, 1);
    drop(lock);
    h.stop().await;
}

#[tokio::test]
async fn shutdown_during_recovery_cancels_held_load_and_leaves_identity_and_lifecycle_intact() {
    let mut h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    h.release("hold-load");
    h.restart().await;
    h.wait_requests("session/load", 2).await;
    let view = h
        .app
        .queries()
        .get_session(&session)
        .await
        .unwrap()
        .unwrap();
    assert!(!view.capabilities.accept_task);
    assert!(view.capabilities.timeline);
    assert_eq!(view.runtimes.len(), 1);
    assert_eq!(h.requests("session/new"), 1);
    assert_eq!(h.events(&session, "session.exited").await, 0);
    assert_eq!(h.events(&session, "session.ready").await, 1);
    h.stop().await;
}

#[tokio::test]
async fn startup_recovers_an_error_session_only_after_its_old_relay_exits() {
    let mut h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    h.stop_transport().await;
    let previous = h
        .app
        .queries()
        .session_runtimes(&session)
        .await
        .unwrap()
        .remove(0);
    let process: pontia_runtime::ProcessFingerprint =
        serde_json::from_str(previous.process_fingerprint.as_ref().unwrap()).unwrap();
    h.app
        .event_ingest_service()
        .ingest_pontia_event(pontia_agent_control::PontiaEvent::new(
            &session,
            None,
            pontia_agent_control::PontiaEventSource::RuntimeManager,
            "acp",
            pontia_agent_control::PontiaEventType::SessionError,
            json!({"runtime_id":previous.runtime_id,"reason":"acp_transport_disconnected"}),
        ))
        .await
        .unwrap();
    assert_eq!(process.observe(), pontia_runtime::ProcessObservation::Alive);
    h.start_transport().await;
    h.wait_ready(&session, 2).await;
    assert_eq!(
        process.observe(),
        pontia_runtime::ProcessObservation::Exited
    );
    let current = h.app.queries().session_runtimes(&session).await.unwrap();
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].runtime_id, previous.runtime_id);
    assert_eq!(h.events(&session, "session.error").await, 1);
    assert_eq!(h.events(&session, "session.resuming").await, 1);
    assert_eq!(h.requests("session/new"), 1);
    h.stop().await;
}

#[tokio::test]
async fn startup_recovers_a_bound_session_whose_runtime_exited_while_transport_was_down() {
    let mut h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    h.stop_transport().await;
    h.crash_agent(&session);
    h.report_runtime_exit(&session).await;
    assert_eq!(
        h.app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .unwrap()
            .state,
        "idle"
    );

    h.start_transport().await;

    h.wait_ready(&session, 2).await;
    assert_eq!(h.events(&session, "session.error").await, 1);
    assert_eq!(h.events(&session, "session.resuming").await, 1);
    assert_eq!(h.requests("session/new"), 1);
    assert_eq!(h.requests("initialize"), 2);
    h.stop().await;
}

#[tokio::test]
async fn idle_exit_is_confirmed_when_the_runtime_exited_without_a_peer() {
    let mut h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    h.stop_transport().await;
    h.crash_agent(&session);
    h.report_runtime_exit(&session).await;

    assert!(
        h.app
            .session_commands()
            .exit_if_idle(&session)
            .await
            .unwrap()
    );
    assert_eq!(
        h.app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .unwrap()
            .state,
        "exited"
    );
    h.start_transport().await;
    h.stop().await;
}

#[tokio::test]
async fn rechunked_history_preserves_no_output_prompt_boundaries_across_restart() {
    let mut h = Harness::new(&[
        ("ACP_SILENT_FIRST", "1"),
        ("ACP_RECHUNK", "1"),
        ("ACP_STOP_REASON", "end_turn"),
    ])
    .await;
    let session = h.create("first").await.unwrap();
    let mut turns = Vec::new();
    for (ordinal, input) in [(1, "first:雪"), (2, "second:🌊")] {
        let turn = h
            .app
            .turn_commands()
            .start_turn(&session, input.into(), json!({}))
            .await
            .unwrap()
            .unwrap();
        h.release(&format!("update-{ordinal}"));
        h.release(&format!("release-{ordinal}"));
        h.wait_turn(&session, &turn.turn_id, "completed").await;
        turns.push(turn.turn_id);
    }
    for restart in [false, true] {
        if restart {
            h.restart().await;
            h.wait_ready(&session, 2).await;
        }
        let page = h.history(&session).await.unwrap();
        assert_eq!(page.items.len(), 3);
        assert_eq!(page.items[0].turn_id.as_deref(), Some(turns[0].as_str()));
        assert_eq!(page.items[0].item.content_preview, "first:雪");
        assert_eq!(page.items[1].turn_id.as_deref(), Some(turns[1].as_str()));
        assert_eq!(page.items[1].item.content_preview, "second:🌊");
        assert_eq!(page.items[2].turn_id.as_deref(), Some(turns[1].as_str()));
        assert_eq!(page.items[2].item.content_preview, "streamed answer");
    }
    assert_eq!(h.events(&session, "turn.completed").await, 2);
    h.stop().await;
}

#[tokio::test]
async fn cancelling_a_history_reader_does_not_strand_replay_or_misclassify_late_history() {
    let mut h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    h.release("hold-load");
    h.restart().await;
    h.wait_requests("session/load", 2).await;
    let app = h.app.clone();
    let read_session = session.clone();
    let read = tokio::spawn(async move {
        pontia_agent_control::TurnTimelineService::new(app.event_ingest_service())
            .page(
                read_session,
                pontia_agent_control::TurnTimelineDirection::Forward,
                None,
                50,
            )
            .await
    });
    h.wait_requests("session/load", 2).await;
    assert!(
        !h.app
            .session_commands()
            .exit_if_idle(&session)
            .await
            .unwrap()
    );
    assert_eq!(h.requests("session/close"), 0);
    read.abort();
    assert!(read.await.unwrap_err().is_cancelled());
    assert!(matches!(
        h.history(&session).await,
        Err(pontia_agent_control::TurnTimelineServiceError::Pending(_))
    ));
    assert_eq!(h.requests("session/load"), 2);
    let ((), read) = tokio::join!(
        async {
            tokio::task::yield_now().await;
            h.release("release-load");
        },
        h.history(&session)
    );
    assert!(read.unwrap().items.is_empty());
    h.wait_ready(&session, 2).await;
    assert!(h.history(&session).await.unwrap().items.is_empty());
    assert_eq!(h.requests("session/load"), 2);
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.release("release-1");
    h.wait_turn(&session, &turn.turn_id, "completed").await;
    assert_eq!(h.events(&session, "turn.started").await, 1);
    h.stop().await;
}

#[tokio::test]
async fn a_stalled_peer_does_not_block_other_session_recovery_or_shutdown() {
    let mut h = Harness::new(&[]).await;
    let first = h.create("first").await.unwrap();
    let second = h.create("second").await.unwrap();
    h.release(&format!("hold-load-{first}"));
    h.restart().await;
    h.wait_ready(&second, 2).await;
    h.wait_requests("session/load", 4).await;
    assert!(!h.app.session_commands().exit_if_idle(&first).await.unwrap());
    let stalled = h.app.queries().get_session(&first).await.unwrap().unwrap();
    assert!(!stalled.capabilities.accept_task);
    assert!(stalled.capabilities.timeline);
    assert_eq!(h.events(&first, "session.ready").await, 1);
    assert_eq!(h.requests("session/new"), 2);
    h.stop().await;
}

#[tokio::test]
async fn native_history_without_pontia_turns_is_visible_without_inventing_turns() {
    let h = Harness::new(&[]).await;
    let updates = [
        json!({"sessionUpdate":"user_message_chunk","content":{"type":"text","text":"earlier user"}}),
        json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"earlier answer"}}),
    ];
    std::fs::write(
        h.root.path().join("history.jsonl"),
        updates
            .iter()
            .map(|update| format!("{update}\n"))
            .collect::<String>(),
    )
    .unwrap();
    let session = h.create("first").await.unwrap();
    let page = h.history(&session).await.unwrap();
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].item.content_preview, "earlier user");
    assert_eq!(page.items[1].item.content_preview, "earlier answer");
    assert!(page.items.iter().all(|item| item.turn_id.is_none()));
    assert!(
        h.app
            .queries()
            .list_turns(&session)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(h.events(&session, "turn.started").await, 0);
    h.stop().await;
}

#[tokio::test]
async fn recovery_rejects_missing_native_session_or_downgraded_capabilities_without_rebinding() {
    for marker in ["load-fail", "no-load"] {
        let h = Harness::new(&[]).await;
        let session = h.create("first").await.unwrap();
        let binding = pontia_agent_control::AgentBindingService::new(h.app.db())
            .binding_for_session(&session)
            .await
            .unwrap()
            .unwrap();
        h.release(marker);
        h.crash_agent(&session);
        h.wait_requests("initialize", 2).await;
        tokio::time::timeout(Duration::from_secs(5), async {
            while h.events(&session, "runtime.exited").await < 2 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        h.wait_session_state(&session, "error").await;
        let failed = h
            .app
            .queries()
            .get_session(&session)
            .await
            .unwrap()
            .unwrap();
        assert!(
            failed
                .failure
                .as_ref()
                .is_some_and(
                    |failure| failure.summary.contains(if marker == "load-fail" {
                        "Native session unavailable"
                    } else {
                        "loadSession"
                    })
                )
        );
        assert_eq!(h.events(&session, "session.error").await, 2);
        assert!(!failed.capabilities.accept_task);
        assert!(failed.capabilities.timeline);
        assert!(failed.timeline_unavailable_reason.is_none());
        assert_eq!(failed.runtimes.len(), 1);
        let after = pontia_agent_control::AgentBindingService::new(h.app.db())
            .binding_for_session(&session)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(after.client_session_key, binding.client_session_key);
        assert_eq!(after.id, binding.id);
        assert_eq!(h.requests("session/new"), 1);
        assert_eq!(h.events(&session, "session.ready").await, 1);
        assert_eq!(h.events(&session, "session.exited").await, 0);
        h.stop().await;
    }
}

#[tokio::test]
async fn invalid_permission_options_or_native_session_do_not_register_or_approve() {
    for flag in ["ACP_BAD_OPTIONS", "ACP_WRONG_SESSION"] {
        let h = Harness::new(&[("ACP_PERMISSION", "1"), (flag, "1")]).await;
        let session = h.create("first").await.unwrap();
        let turn = h
            .app
            .turn_commands()
            .start_turn(&session, "end_turn".into(), json!({}))
            .await
            .unwrap()
            .unwrap();
        h.release("update-1");
        h.wait_turn(&session, &turn.turn_id, "running").await;
        assert!(h.wait_interactions(&session, 0).await.is_empty());
        h.release("release-1");
        h.wait_turn(&session, &turn.turn_id, "completed").await;
        assert!(!h.wire().iter().any(|r| r.get("result").is_some()));
        assert_eq!(h.events(&session, "interaction.blocked").await, 0);
        assert_eq!(h.events(&session, "interaction.unblocked").await, 0);
        h.stop().await;
    }
}

#[tokio::test]
async fn active_prompt_survives_daemon_restart_without_replay_and_releases_the_next_input() {
    let mut h = Harness::new(&[("ACP_PERMISSION", "1")]).await;
    let session = h.create("first").await.unwrap();
    let first = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    let approvals = h.wait_interactions(&session, 3).await;
    for approval in approvals {
        h.app
            .interactions()
            .respond(&h.app, &session, &approval.interaction_id, "once:原")
            .await
            .unwrap();
    }
    h.wait_turn(&session, &first.turn_id, "running").await;
    let fingerprint: String =
        sqlx::query_scalar("SELECT process_fingerprint FROM session_runtimes WHERE session_id=?")
            .bind(&session)
            .fetch_one(&h.app.db())
            .await
            .unwrap();
    let relay: pontia_runtime::ProcessFingerprint = serde_json::from_str(&fingerprint).unwrap();
    let pid = h
        .wire()
        .iter()
        .find_map(|frame| frame["startup"]["pid"].as_u64())
        .unwrap() as u32;
    let agent = pontia_runtime::ProcessFingerprint::capture(pid).unwrap();
    h.restart().await;
    assert_eq!(relay.observe(), pontia_runtime::ProcessObservation::Alive);
    assert_eq!(agent.observe(), pontia_runtime::ProcessObservation::Alive);
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let view = h
                .app
                .queries()
                .get_session(&session)
                .await
                .unwrap()
                .unwrap();
            if view.capabilities.interrupt {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        h.history(&session).await,
        Err(pontia_agent_control::TurnTimelineServiceError::Pending(_))
    ));
    assert_eq!(h.requests("initialize"), 1);
    assert_eq!(h.requests("session/load"), 1);
    assert_eq!(h.requests("session/prompt"), 1);
    h.release("release-1");
    h.wait_turn(&session, &first.turn_id, "completed").await;
    h.wait_ready(&session, 2).await;
    let second = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-2");
    let approvals = h.wait_interactions(&session, 6).await;
    for approval in approvals.into_iter().filter(|approval| {
        approval.state == pontia_agent_control::interactions::InteractionState::Pending
    }) {
        h.app
            .interactions()
            .respond(&h.app, &session, &approval.interaction_id, "once:原")
            .await
            .unwrap();
    }
    h.wait_turn(&session, &second.turn_id, "running").await;
    h.app
        .turn_commands()
        .interrupt_turn(&session, &second.turn_id)
        .await
        .unwrap();
    h.release("release-2");
    h.wait_turn(&session, &second.turn_id, "interrupted").await;
    assert_eq!(h.requests("session/prompt"), 2);
    h.app
        .session_commands()
        .terminate_session(&session)
        .await
        .unwrap();
    assert_eq!(relay.observe(), pontia_runtime::ProcessObservation::Exited);
    assert_eq!(agent.observe(), pontia_runtime::ProcessObservation::Exited);
    h.stop().await;
}

#[tokio::test]
async fn offline_prompt_result_is_delivered_once_without_native_reexecution() {
    for (error, state, event) in [
        ("0", "completed", "turn.completed"),
        ("1", "failed", "turn.failed"),
    ] {
        let mut h = Harness::new(&[("ACP_RESULT_MARKER", "1"), ("ACP_PROMPT_ERROR", error)]).await;
        let session = h.create("first").await.unwrap();
        let turn = h
            .app
            .turn_commands()
            .start_turn(&session, "end_turn".into(), json!({}))
            .await
            .unwrap()
            .unwrap();
        h.release("update-1");
        h.wait_turn(&session, &turn.turn_id, "running").await;
        h.stop_transport().await;
        h.release("release-1");
        tokio::time::timeout(Duration::from_secs(5), async {
            while !h.root.path().join("result-written-1").exists() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(h.events(&session, event).await, 0);
        h.start_transport().await;
        h.wait_turn(&session, &turn.turn_id, state).await;
        h.wait_requests("session/load", 2).await;
        let history = h.history(&session).await.unwrap();
        assert_eq!(history.items.len(), 2);
        assert_eq!(history.items[1].item.content_preview, "streamed answer");
        h.restart().await;
        h.wait_ready(&session, 2).await;
        assert_eq!(h.events(&session, event).await, 1);
        assert_eq!(h.requests("session/prompt"), 1);
        h.stop().await;
    }
}

#[tokio::test]
async fn reconnected_permission_delivers_the_original_response_once() {
    let mut h = Harness::new(&[("ACP_PERMISSION", "1")]).await;
    let session = h.create("first").await.unwrap();
    h.app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    let original = h.wait_interactions(&session, 3).await;
    h.stop_transport().await;
    // One native request remains open after its durable Interaction expired.
    h.app
        .interactions()
        .expire(&session, &original[1].interaction_id)
        .await
        .unwrap();
    h.start_transport().await;
    let id = &original[0].interaction_id;
    tokio::time::timeout(Duration::from_secs(15), async {
        // Permission replay can confirm the Interaction before the reattached
        // peer is available to deliver a response.
        loop {
            let view = h
                .app
                .queries()
                .get_session(&session)
                .await
                .unwrap()
                .unwrap();
            if view.client_details["acp"]["connection"] == "connected" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        loop {
            match h
                .app
                .interactions()
                .respond(&h.app, &session, id, "once:原")
                .await
            {
                Ok(_) => break,
                Err(pontia_agent_control::interactions::InteractionError::Other(
                    pontia_core::Error::Unavailable(_),
                )) => tokio::time::sleep(Duration::from_millis(10)).await,
                Err(e) => panic!("original permission was lost: {e}"),
            }
        }
        while h.events(&session, "interaction.unblocked").await != 1 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(h.events(&session, "interaction.blocked").await, 3);
    let outcomes = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let wire = h.wire();
            let selected = wire
                .iter()
                .filter(|frame| frame.pointer("/result/outcome/optionId").is_some())
                .count();
            let cancelled = wire
                .iter()
                .filter(|frame| frame["result"]["outcome"]["outcome"] == "cancelled")
                .count();
            if selected > 0 && cancelled > 0 {
                break (selected, cancelled);
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("native agent must observe both permission outcomes");
    assert_eq!(outcomes, (1, 1));
    assert_eq!(h.events(&session, "interaction.unblocked").await, 1);
    h.stop().await;
}

#[tokio::test]
async fn terminal_session_rejects_the_relay_and_discards_its_offline_result() {
    let mut h = Harness::new(&[("ACP_RESULT_MARKER", "1")]).await;
    let session = h.create("first").await.unwrap();
    let turn = h
        .app
        .turn_commands()
        .start_turn(&session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.wait_turn(&session, &turn.turn_id, "running").await;
    h.stop_transport().await;
    sqlx::query("UPDATE sessions SET state='exited' WHERE session_id=?")
        .bind(&session)
        .execute(&h.app.db())
        .await
        .unwrap();
    h.release("release-1");
    h.start_transport().await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let log = std::fs::read_to_string(h.root.path().join("state/acp-relay.log")).unwrap();
            if log.contains("permanent attachment rejection") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "relay did not retire: {}",
            std::fs::read_to_string(h.root.path().join("state/acp-relay.log")).unwrap()
        )
    });
    assert_eq!(h.events(&session, "turn.completed").await, 0);
    h.stop().await;
}

#[tokio::test]
async fn exited_pages_survive_restart_and_share_one_native_replay_after_cache_loss() {
    check_exited_pages(&[], "first").await;
    check_exited_pages(&[("ACP_COMPACT", "1")], "grok").await;
}

async fn check_exited_pages(flags: &[(&str, &str)], agent: &str) {
    let mut h = Harness::new(flags).await;
    let session = h.create(agent).await.unwrap();
    let mut ids = Vec::new();
    for i in 1..=2 {
        let turn = h
            .app
            .turn_commands()
            .start_turn(&session, "end_turn".into(), json!({}))
            .await
            .unwrap()
            .unwrap();
        h.release(&format!("update-{i}"));
        h.release(&format!("release-{i}"));
        h.wait_turn(&session, &turn.turn_id, "completed").await;
        ids.push(turn.turn_id);
    }
    assert!(
        h.app
            .session_commands()
            .exit_if_idle(&session)
            .await
            .unwrap()
    );
    h.restart().await;
    let service = pontia_agent_control::TurnTimelineService::new(h.app.event_ingest_service());
    let page = |anchor: String| {
        service.page(
            session.clone(),
            pontia_agent_control::TurnTimelineDirection::Forward,
            Some(anchor),
            1,
        )
    };
    let starts = h.requests("initialize");
    let first = page(ids[0].clone()).await.unwrap();
    let second = page(ids[1].clone()).await.unwrap();
    assert_eq!(first.next_turn_id.as_deref(), Some(ids[1].as_str()));
    for (response, id) in [(&first, &ids[0]), (&second, &ids[1])] {
        assert_eq!(response.items.len(), 2);
        assert_eq!(response.items[1].turn_id.as_ref(), Some(id));
        assert_eq!(response.items[1].item.content_preview, "streamed answer");
    }
    assert_eq!(h.requests("initialize"), starts);

    let db = connect_sqlite(&format!(
        "sqlite://{}",
        h.root.path().join("cache/session-timeline.db").display()
    ))
    .await
    .unwrap();
    sqlx::query("UPDATE cached_turns SET payload=X'FF'")
        .execute(&db)
        .await
        .unwrap();
    h.release("close-fail");
    let (again, concurrent) = tokio::join!(page(ids[0].clone()), page(ids[0].clone()));
    assert_eq!(again.unwrap(), first);
    assert_eq!(concurrent.unwrap(), first);
    assert_eq!(page(ids[1].clone()).await.unwrap(), second);
    assert_eq!(h.requests("initialize"), starts + 1);

    sqlx::query("DELETE FROM cached_sessions")
        .execute(&db)
        .await
        .unwrap();
    h.release("load-fail");
    assert!(h.history(&session).await.is_err());
    h.stop().await;
}

#[tokio::test]
async fn confirmed_empty_exited_session_is_served_without_native_replay() {
    let h = Harness::new(&[]).await;
    let session = h.create("first").await.unwrap();
    assert!(
        h.app
            .session_commands()
            .exit_if_idle(&session)
            .await
            .unwrap()
    );
    let starts = h.requests("initialize");
    assert!(h.history(&session).await.unwrap().items.is_empty());
    assert_eq!(h.requests("initialize"), starts);
    h.stop().await;
}
