use crate::{
    fixture::{seed_linear_workflow, test_pool},
    test_doubles::SequencedSessionCreator,
};
use pontia_agent_control::clients::ClientRegistry;
use pontia_client_pi::history::PiEntryCursor;
use pontia_workflow::{WorkflowRuntime, WorkflowState};
use serde_json::json;

#[tokio::test]
async fn completed_turn_hands_its_last_assistant_reply_to_the_next_node() {
    let root = tempfile::tempdir().unwrap();
    let pool = test_pool(&root.path().join("workflow.db")).await;
    let mut clients = ClientRegistry::default();
    clients.register(pontia_client_pi::registration());
    let control = pontia_agent_control::AgentControl::builder(pool.clone(), root.path().into())
        .clients(clients)
        .build();
    let state = WorkflowState::new(pool.clone(), &control).await.unwrap();
    seed_linear_workflow(&state, "wf_chain", true).await;
    state.start_workflow("wf_chain", "started").await.unwrap();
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
    sqlx::query("INSERT INTO sessions(session_id,client_type,state) VALUES ('writer','pi','idle')")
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
    sqlx::query("INSERT INTO turns(turn_id,session_id,state,head_cursor,tail_cursor,topology_status,created_at) VALUES ('turn-1','writer','completed',?,?,'root','2025-12-01T00:00:00Z')")
        .bind(cursor(None)).bind(cursor(Some("a"))).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO turns(turn_id,session_id,state,head_cursor,tail_cursor,topology_status) VALUES ('turn-2','writer','completed',?,?,'root')").bind(cursor(Some("a"))).bind(cursor(Some("c"))).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO events(event_id,session_id,turn_id,source,client_type,event_type,occurred_at) VALUES ('done','writer','turn-2','agent_client','pi','turn.completed','2026-01-01')").execute(&pool).await.unwrap();
    let sessions = SequencedSessionCreator::new([Some("reviewer")]);
    let runtime = WorkflowRuntime::with_services(state.clone(), &control, sessions.clone());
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
