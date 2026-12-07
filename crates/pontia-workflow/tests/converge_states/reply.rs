use crate::{
    fixture::{seed_linear_workflow, test_pool},
    test_doubles::SequencedSessionCreator,
};
use pontia_agent_control::clients::ClientRegistry;
use pontia_client_pi::history::PiEntryCursor;
use pontia_workflow::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord};
use pontia_workflow::{WorkflowRuntime, WorkflowState};
use serde_json::json;

#[tokio::test]
async fn send_requires_a_running_workflow_and_an_executing_node_key() {
    use pontia_workflow::{Error, WorkflowControlService};
    let root = tempfile::tempdir().unwrap();
    let pool = test_pool(&root.path().join("send.db")).await;
    let control =
        pontia_agent_control::AgentControl::builder(pool.clone(), root.path().into()).build();
    let state = WorkflowState::new(pool.clone(), &control).await.unwrap();
    seed_linear_workflow(&state, "wf_send", false).await;
    let service = WorkflowControlService::new(state.clone(), &control);
    let send = |key| service.send_to_node("wf_send", key, "update");
    assert!(matches!(
        service.send_to_node("wf_send", "root", "  ").await,
        Err(Error::InvalidMessage)
    ));
    assert!(matches!(
        send("root").await,
        Err(Error::Pontia(pontia_core::Error::StateConflict(_)))
    ));
    state.start_workflow("wf_send").await.unwrap();
    assert!(matches!(
        send("wf_send_root").await,
        Err(Error::WorkflowNodeNotFound(_))
    ));
    assert!(matches!(
        send("root").await,
        Err(Error::Pontia(pontia_core::Error::StateConflict(_)))
    ));
    state
        .bind_node_session("wf_send_root", "origin")
        .await
        .unwrap();
    sqlx::query("INSERT INTO turns(turn_id,session_id,state) VALUES ('turn','origin','running')")
        .execute(&pool)
        .await
        .unwrap();
    for (activating, completed, blocked, failed) in [
        (true, None, None, None),
        (false, Some("now"), None, None),
        (false, None, Some("blocked"), None),
        (false, None, None, Some("failed")),
    ] {
        sqlx::query("UPDATE workflow_nodes SET activating=?, completed_at=?, blocked_reason=?, failure_message=? WHERE node_id='wf_send_root'")
            .bind(activating).bind(completed).bind(blocked).bind(failed).execute(&pool).await.unwrap();
        assert!(matches!(
            send("root").await,
            Err(Error::Pontia(pontia_core::Error::StateConflict(_)))
        ));
    }
}

#[tokio::test]
async fn queued_input_defers_handoff_until_the_following_turn_completes() {
    check_reply_handoff(false).await;
}

#[tokio::test]
async fn blocked_reply_runs_in_the_same_session_before_downstream_handoff() {
    check_reply_handoff(true).await;
}

async fn check_reply_handoff(blocked: bool) {
    let root = tempfile::tempdir().unwrap();
    let pool = test_pool(&root.path().join("workflow.db")).await;
    let mut clients = ClientRegistry::default();
    clients.register(pontia_client_pi::registration());
    let control = pontia_agent_control::AgentControl::builder(pool.clone(), root.path().into())
        .clients(clients)
        .build();
    let state = WorkflowState::new(pool.clone(), &control).await.unwrap();
    seed_linear_workflow(&state, "wf_chain", true).await;
    state.start_workflow("wf_chain").await.unwrap();
    state
        .bind_node_session("wf_chain_root", "writer")
        .await
        .unwrap();
    let path = root.path().join("session.jsonl");
    let lines = [
        json!({"type":"session","version":3,"id":"native","cwd":root.path()}),
        json!({"type":"message","timestamp":"2026-01-01T00:00:00Z","id":"a","parentId":null,"message":{"role":"assistant","content":[{"type":"text","text":"draft"}]}}),
        json!({"type":"message","timestamp":"2026-01-01T00:00:00Z","id":"b","parentId":"a","message":{"role":"assistant","content":[{"type":"text","text":"最终结果"}]}}),
        json!({"type":"message","timestamp":"2026-01-01T00:00:00Z","id":"c","parentId":"b","message":{"role":"toolResult","content":[{"type":"text","text":"tool result"}]}}),
    ];
    std::fs::write(
        &path,
        lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>(),
    )
    .unwrap();
    sqlx::query("INSERT INTO sessions(session_id,client_type,state) VALUES ('writer','pi','busy')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO agent_bindings(id,session_id,client_type,launch_cwd,client_session_key,client_session_file,metadata) VALUES ('binding','writer','pi',?,'native',?,'{}')")
        .bind(root.path().to_str().unwrap()).bind(path.to_str().unwrap()).execute(&pool).await.unwrap();
    let cursor = |anchor: Option<&str>| {
        PiEntryCursor {
            binding_id: "binding".into(),
            session_id: "native".into(),
            anchor: anchor.map(str::to_owned),
            relation: "after".into(),
        }
        .encode()
    };
    sqlx::query("INSERT INTO turns(turn_id,session_id,state,head_cursor,tail_cursor,topology_status,created_at) VALUES ('turn-1','writer','running',?,?,'root','2025-12-01T00:00:00Z')")
        .bind(cursor(None)).bind(cursor(Some("a"))).execute(&pool).await.unwrap();
    let sessions = SequencedSessionCreator::new([Some("reviewer")]);
    let runtime = WorkflowRuntime::with_services(state.clone(), &control, sessions.clone());
    let service = pontia_workflow::WorkflowControlService::new(state.clone(), &control);
    if blocked {
        sqlx::query("UPDATE workflow_nodes SET blocked_reason='missing input' WHERE node_id='wf_chain_root'").execute(&pool).await.unwrap();
    }
    let send = || service.send_to_node("wf_chain", "root", "Revise the draft");
    if !blocked {
        let outcome = send().await.unwrap();
        assert_eq!(outcome.delivery, "queued");
        assert_eq!(outcome.node_id, "root");
    }
    sqlx::raw_sql("UPDATE turns SET state='completed' WHERE turn_id='turn-1';
        UPDATE sessions SET state='idle' WHERE session_id='writer';
        INSERT INTO events(event_id,session_id,turn_id,source,client_type,event_type,occurred_at) VALUES ('first','writer','turn-1','agent_client','pi','turn.completed','2025-12-01')").execute(&pool).await.unwrap();
    if blocked {
        runtime.reconcile("wf_chain").await.unwrap();
        assert_eq!(
            state.get_workflow("wf_chain").await.unwrap().unwrap().state,
            "blocked"
        );
        let outcome = send().await.unwrap();
        assert_eq!(outcome.session_id, "writer");
        assert_eq!(
            state.get_workflow("wf_chain").await.unwrap().unwrap().state,
            "running"
        );
        let correlation: String = sqlx::query_scalar(
            "SELECT metadata ->> '$.correlation_id' FROM inbox_messages WHERE session_id='writer'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(!correlation.is_empty());
    }
    runtime.reconcile("wf_chain").await.unwrap();
    assert!(
        state
            .get_node("wf_chain_root")
            .await
            .unwrap()
            .unwrap()
            .final_reply
            .is_none()
    );
    assert!(sessions.requests.lock().unwrap().is_empty());
    sqlx::query("DELETE FROM inbox_messages WHERE session_id='writer'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO turns(turn_id,session_id,state,head_cursor,tail_cursor,topology_status) VALUES ('turn-2','writer','completed',?,?,'root')").bind(cursor(Some("a"))).bind(cursor(Some("c"))).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO events(event_id,session_id,turn_id,source,client_type,event_type,occurred_at) VALUES ('done','writer','turn-2','agent_client','pi','turn.completed','2026-01-01')").execute(&pool).await.unwrap();
    runtime.reconcile("wf_chain").await.unwrap();
    runtime.reconcile("wf_chain").await.unwrap();
    assert_eq!(
        state
            .get_node("wf_chain_root")
            .await
            .unwrap()
            .unwrap()
            .final_reply
            .as_deref(),
        Some("最终结果")
    );
    let requests = sessions.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let prompt = &requests[0].initial_task.as_ref().unwrap().input;
    assert!(
        prompt.contains("最终结果") && !prompt.contains("tool result") && !prompt.contains("draft")
    );
}

#[tokio::test]
async fn ready_node_receives_dependency_outputs_in_declared_order() {
    let root = tempfile::tempdir().unwrap();
    let pool = test_pool(&root.path().join("diamond.db")).await;
    let control =
        pontia_agent_control::AgentControl::builder(pool.clone(), root.path().into()).build();
    let state = WorkflowState::new(pool.clone(), &control).await.unwrap();
    state
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("origin".into()),
                workflow_id: "wf_diamond".into(),
                title: "Diamond".into(),
                cwd: "/workspace".into(),
                state: "running".into(),
            },
            [
                ("a", vec![]),
                ("b", vec!["a"]),
                ("c", vec!["a"]),
                ("d", vec!["c", "b"]),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, (key, dependencies))| CreateWorkflowNodeRecord {
                node_id: format!("node_{key}"),
                workflow_id: "wf_diamond".into(),
                node_key: key.into(),
                depends_on: dependencies.into_iter().map(str::to_string).collect(),
                step_index: index as i64,
                phase: "Build".into(),
                title: key.to_uppercase(),
                instructions: format!("Run {key}"),
                execution_profile_id: Some("writer".into()),
            })
            .collect(),
        )
        .await
        .unwrap();
    sqlx::query(
        "UPDATE workflow_nodes SET completed_at=CURRENT_TIMESTAMP, final_reply=upper(node_key) || ' output' WHERE node_key IN ('a','b','c')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let sessions = SequencedSessionCreator::new([Some("session_d")]);
    WorkflowRuntime::with_services(state, &control, sessions.clone())
        .reconcile("wf_diamond")
        .await
        .unwrap();

    let requests = sessions.requests.lock().unwrap();
    let prompt = &requests[0].initial_task.as_ref().unwrap().input;
    let c = prompt.find("C output").unwrap();
    let b = prompt.find("B output").unwrap();
    assert!(c < b);
}
