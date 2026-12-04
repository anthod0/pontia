use super::*;
use axum::{
    Router,
    body::Bytes,
    http::{HeaderMap, Method, StatusCode, Uri},
};
use pontia_agent_control::AgentControl;
use pontia_bot::records::BotConfiguration;
use pontia_storage_sqlite::{connect_sqlite, run_migrations};
use serde_json::{Value, json};
use tokio::sync::mpsc;

#[test]
fn collapses_all_active_work_to_processing() {
    assert_eq!(remote_status(WorkStatus::Idle), "idle");
    for status in [
        WorkStatus::Processing,
        WorkStatus::Busy,
        WorkStatus::Working {
            title: "review".into(),
        },
    ] {
        assert_eq!(remote_status(status), "processing");
    }
}

#[tokio::test]
async fn coalesces_changes_retries_failed_reports_and_unbinds_after_deletion() {
    let home = tempfile::tempdir().unwrap();
    let device = Uuid::now_v7();
    let token = format!("ptr_v1_{}_{}", Uuid::now_v7(), "A".repeat(43));
    std::fs::write(
        home.path().join("auth.json"),
        json!({"token":token}).to_string(),
    )
    .unwrap();
    let expected_auth = format!("Bearer {token}");
    let path = format!("/api/remote/cowork/devices/{device}/bots/a");
    let (tx, mut requests) = mpsc::unbounded_channel();
    let rejected = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let app = Router::new().fallback(
        move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
            assert_eq!(headers["authorization"], expected_auth);
            let data = if body.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&body).unwrap()
            };
            let fail = data["display_name"] == "Final"
                && !rejected.swap(true, std::sync::atomic::Ordering::Relaxed);
            tx.send((method, uri.path().to_owned(), data)).unwrap();
            async move {
                if fail {
                    StatusCode::TOO_MANY_REQUESTS
                } else {
                    StatusCode::OK
                }
            }
        },
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let db = connect_sqlite("sqlite::memory:").await.unwrap();
    run_migrations(&db).await.unwrap();
    let control = AgentControl::builder(db.clone(), home.path().into())
        .clients(pontia_clients::registration())
        .build();
    sqlx::query("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('a','Initial','pi','default','test')")
        .execute(&db).await.unwrap();
    sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES ('operator','pi','exited','bot','a:old')")
        .execute(&db).await.unwrap();
    let state = pontia_workflow::WorkflowState::new(db.clone(), &control)
        .await
        .unwrap()
        .with_application_target(pontia_bot::conversation::main_session_bot_id);
    let workflows = WorkflowQueryService::new(state.clone());
    let bots = ConversationService::new(control.clone(), Some(home.path().into()), vec![])
        .with_workflows(workflows.clone());
    let reporter = Reporter {
        bots: bots.clone(),
        events: control.agent_events(),
        workflows,
        home: home.path().into(),
        origin,
        device,
    };
    let (stop, shutdown) = watch::channel(false);
    let task = tokio::spawn(reporter.run(shutdown));
    async fn next(
        requests: &mut mpsc::UnboundedReceiver<(Method, String, Value)>,
    ) -> (Method, String, Value) {
        tokio::time::timeout(Duration::from_secs(5), requests.recv())
            .await
            .unwrap()
            .unwrap()
    }
    assert_eq!(
        next(&mut requests).await,
        (
            Method::PATCH,
            path.clone(),
            json!({"display_name":"Initial","description":null,"avatar_shape":"classic","avatar_color":"blue"})
        )
    );
    assert_eq!(
        next(&mut requests).await,
        (
            Method::PUT,
            format!("{path}/status"),
            json!({"work_status":"idle"})
        )
    );

    state
        .create_workflow(pontia_workflow::repository::CreateWorkflowRecord {
            workflow_id: "work".into(),
            initiator_session_id: "operator".into(),
            title: "Review".into(),
            cwd: home.path().display().to_string(),
            state: "running".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        next(&mut requests).await,
        (
            Method::PUT,
            format!("{path}/status"),
            json!({"work_status":"processing"})
        )
    );
    state.complete_workflow("work").await.unwrap();
    assert_eq!(
        next(&mut requests).await,
        (
            Method::PUT,
            format!("{path}/status"),
            json!({"work_status":"idle"})
        )
    );

    for name in ["Transient", "Final"] {
        bots.records()
            .update(
                "a",
                BotConfiguration {
                    name: name.into(),
                    description: Some("new".into()),
                    avatar_shape: Some(AvatarShape::Cloud),
                    avatar_color: Some(AvatarColor::Rose),
                    client_type: "pi".into(),
                    client_key: "default".into(),
                    model: "test".into(),
                    reasoning_effort: None,
                },
            )
            .await
            .unwrap();
    }
    let patch = (
        Method::PATCH,
        path.clone(),
        json!({"display_name":"Final","description":"new","avatar_shape":"cloud","avatar_color":"rose"}),
    );
    assert_eq!(next(&mut requests).await, patch);
    assert!(
        tokio::time::timeout(Duration::from_millis(250), requests.recv())
            .await
            .is_err()
    );
    assert_eq!(next(&mut requests).await, patch);
    bots.delete("a").await.unwrap();
    assert_eq!(
        next(&mut requests).await,
        (Method::DELETE, path, Value::Null)
    );
    stop.send(true).unwrap();
    task.await.unwrap();
    server.abort();
}
