#[path = "../../../pontia-workflow/tests/support/session_dispatcher.rs"]
mod session_dispatcher;
use pontia_workflow::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord};
use std::sync::Arc;

use pontia_agent_control::ipc::rpc::{PROTOCOL_VERSION, RpcRequest};
use pontia_client_pi::rpc::PiRpcPeer;
use tokio::net::UnixStream;

use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use pontia_storage_sqlite::repositories::session_runtimes::{
    SessionRuntimeRecord, SqliteSessionRuntimeRepository,
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::common::test_app::TestApp;

pub(super) async fn seed_running_workflow(
    app: &TestApp,
) -> (Arc<PiRpcPeer>, tokio::sync::mpsc::Receiver<RpcRequest>) {
    let workflows = app.workflows.clone();
    workflows
        .create_workflow(CreateWorkflowRecord {
            initiator_session_id: Some("origin".into()),
            workflow_id: "wf_http_node".to_string(),
            title: "HTTP block".to_string(),
            cwd: app.workspace().path().display().to_string(),
            state: "running".to_string(),
        })
        .await
        .expect("create workflow");
    workflows
        .create_node(CreateWorkflowNodeRecord {
            node_id: "node_http_node".to_string(),
            workflow_id: "wf_http_node".to_string(),
            node_key: "current".to_string(),
            depends_on: vec![],
            step_index: 0,
            phase: "Test Phase".to_string(),
            title: "Writer".to_string(),
            instructions: "Write the handoff".to_string(),
            execution_profile_id: None,
        })
        .await
        .expect("create node");
    sqlx::query("INSERT INTO sessions (session_id, client_type, state) VALUES (?, 'pi', 'busy')")
        .bind("sess_http_node")
        .execute(&app.db)
        .await
        .expect("create session");
    workflows
        .bind_node_session("node_http_node", "sess_http_node")
        .await
        .expect("bind node session");
    SqliteSessionRuntimeRepository::new(app.db.clone())
        .upsert_binding(SessionRuntimeRecord {
            session_id: "sess_http_node".to_string(),
            runtime_id: "rtinst_http_node".to_string(),
            start_command: None,
            tmux_socket_path: Some("/tmp/fake-pontia-tmux.sock".to_string()),
            tmux_pane_id: Some("%42".to_string()),
            process_fingerprint: Some(
                serde_json::to_string(
                    &pontia_runtime::ProcessFingerprint::capture(std::process::id()).unwrap(),
                )
                .unwrap(),
            ),
            role: "pi_tui".into(),
            state: "running".into(),
            created_at: "2026-10-01T00:00:00Z".into(),
        })
        .await
        .expect("create runtime binding");
    sqlx::query("INSERT INTO agent_bindings (id, session_id, client_type, launch_cwd, client_session_key, metadata) VALUES ('binding_http_node', 'sess_http_node', 'pi', ?, 'native_http_node', '{}')")
        .bind(app.workspace().path().display().to_string())
        .execute(&app.db)
        .await
        .expect("bind native Pi session");
    let (server, client) = UnixStream::pair().unwrap();
    tokio::spawn(pontia_client_pi::ipc::serve_connection(
        app.state.control().client_context(),
        server,
    ));
    let (client, requests) = PiRpcPeer::new(client);
    client
        .call(
            "runtime.attach",
            json!({
                "version": PROTOCOL_VERSION,
                "session_id": "sess_http_node",
                "runtime_id": "rtinst_http_node",
                "client_session_key": "native_http_node",
            }),
        )
        .await
        .expect("attach Pi control channel");
    (client, requests)
}

async fn post_node_command(app: &TestApp, path: &str, body: Value) -> (StatusCode, Value) {
    let token: String =
        sqlx::query_scalar("SELECT session_token FROM sessions WHERE session_id='sess_http_node'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    let request = Request::builder()
        .method("POST")
        .uri(format!("/local/workflows/{path}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    let response = app
        .router()
        .oneshot(request.body(Body::from(body.to_string())).expect("request"))
        .await
        .expect("response");
    let status = response.status();
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (
        status,
        serde_json::from_slice(&body).expect("json response"),
    )
}

#[tokio::test]
async fn block_reports_once_to_the_origin_after_turn_completion() {
    let app = TestApp::new().await;
    let (_pi, _requests) = seed_running_workflow(&app).await;
    sqlx::raw_sql(
        "INSERT INTO sessions(session_id,client_type,state) VALUES ('origin','pi','busy');
        INSERT INTO turns(turn_id,session_id,state) VALUES ('turn','sess_http_node','running');",
    )
    .execute(&app.db)
    .await
    .unwrap();
    app.workflows
        .create_node(CreateWorkflowNodeRecord {
            node_id: "next".into(),
            workflow_id: "wf_http_node".into(),
            node_key: "next".into(),
            depends_on: vec!["current".into()],
            step_index: 1,
            phase: "Review".into(),
            title: "Review".into(),
            instructions: "Review result".into(),
            execution_profile_id: None,
        })
        .await
        .unwrap();
    let token: String =
        sqlx::query_scalar("SELECT session_token FROM sessions WHERE session_id='sess_http_node'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    for (id, expected) in [
        ("wf_http_node", StatusCode::OK),
        ("other", StatusCode::FORBIDDEN),
    ] {
        let request = Request::get(format!("/local/workflows/{id}/context"))
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.router().oneshot(request).await.unwrap().status(),
            expected
        );
    }
    let forged = json!({"session_id":"origin","reason":"missing input"});
    assert_eq!(
        post_node_command(&app, "block", forged).await.0,
        StatusCode::FORBIDDEN
    );
    let mut request = json!({"session_id":"sess_http_node","runtime_id":"wrong","reason":"The required source file is missing."});
    assert!(
        post_node_command(&app, "block", request.clone())
            .await
            .0
            .is_client_error()
    );
    for runtime in [None, Some("rtinst_http_node")] {
        request["runtime_id"] = json!(runtime);
        let (status, body) = post_node_command(&app, "block", request.clone()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let snapshot = pontia_workflow::WorkflowQueryService::new(app.workflows.clone())
        .get_workflow("wf_http_node")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(snapshot.state, "running");
    assert_eq!(
        snapshot.nodes[0].status,
        pontia_workflow::WorkflowAgentStatus::Blocked
    );
    assert_eq!(
        snapshot.blocked_reason.as_deref(),
        Some("The required source file is missing.")
    );
    assert!(snapshot.nodes[0].completed_at.is_none());

    let control = app.state.control();
    assert!(
        control
            .inbox_commands()
            .list_messages("origin")
            .await
            .unwrap()
            .is_empty()
    );
    sqlx::raw_sql(
        "UPDATE turns SET state='completed' WHERE turn_id='turn';
        INSERT INTO events(event_id,session_id,turn_id,source,client_type,event_type,occurred_at)
        VALUES ('done','sess_http_node','turn','agent_client','pi','turn.completed','2026-01-01')",
    )
    .execute(&app.db)
    .await
    .unwrap();
    let runtime = pontia_workflow::WorkflowRuntime::new(app.workflows.clone(), control);
    runtime.reconcile("wf_http_node").await.unwrap();
    runtime.reconcile("wf_http_node").await.unwrap();
    assert_eq!(
        app.workflows
            .get_workflow("wf_http_node")
            .await
            .unwrap()
            .unwrap()
            .state,
        "blocked"
    );
    assert!(
        app.workflows
            .get_node("next")
            .await
            .unwrap()
            .unwrap()
            .session_id
            .is_none()
    );
    let (stop, shutdown) = tokio::sync::watch::channel(false);
    let delivery = app.workflows.clone().run_delivery(
        session_dispatcher::SessionDispatcher(control.clone()),
        shutdown,
    );
    let worker = tokio::spawn(delivery);
    let messages = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let settled: bool = sqlx::query_scalar(
                "SELECT delivered_report_revision=report_revision AND report_revision=1 FROM workflows WHERE workflow_id='wf_http_node'",
            )
            .fetch_one(&app.db)
            .await
            .unwrap();
            if settled {
                break control
                    .inbox_commands()
                    .list_messages("origin")
                    .await
                    .unwrap();
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    stop.send(true).unwrap();
    worker.await.unwrap();
    assert_eq!(messages.len(), 1);
    for text in [
        "wf_http_node",
        "node_http_node",
        "sess_http_node",
        "The required source file is missing.",
        "pontia workflow show wf_http_node",
    ] {
        assert!(messages[0].input.contains(text));
    }
}
