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
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::{Notify, mpsc};

#[test]
fn collapses_all_active_work_to_processing() {
    assert_eq!(remote_status(WorkStatus::Idle), BotStatus::Idle);
    for status in [
        WorkStatus::Processing,
        WorkStatus::Busy,
        WorkStatus::Working {
            title: "review".into(),
        },
    ] {
        assert_eq!(remote_status(status), BotStatus::Processing);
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
    let rejected = Arc::new(AtomicBool::new(false));
    let release_first = Arc::new(Notify::new());
    let gate = release_first.clone();
    let first = Arc::new(AtomicBool::new(true));
    let app = Router::new().fallback(
        move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
            assert_eq!(headers["authorization"], expected_auth);
            let data = if body.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&body).unwrap()
            };
            let delete_rejection = match uri.path().rsplit('/').next() {
                Some("missing") => Some(StatusCode::FORBIDDEN),
                Some("expired") => Some(StatusCode::UNAUTHORIZED),
                _ => None,
            };
            let fail = data["display_name"] == "Final" && !rejected.swap(true, Ordering::Relaxed);
            tx.send((method, uri.path().to_owned(), data)).unwrap();
            let hold = first.swap(false, Ordering::Relaxed);
            let gate = gate.clone();
            async move {
                if hold {
                    gate.notified().await;
                }
                if let Some(status) = delete_rejection {
                    status
                } else if fail {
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
    sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES ('operator','pi','exited','bot','main:a:00000000-0000-0000-0000-000000000002')")
        .execute(&db).await.unwrap();
    let state = pontia_workflow::WorkflowState::new(db.clone(), &control)
        .await
        .unwrap()
        .with_application_target(pontia_bot::conversation::workflow_delivery_target);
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
    let (bindings, bound_bots) = watch::channel(Vec::new());
    let task = tokio::spawn(reporter.run(shutdown, bound_bots));
    assert!(
        tokio::time::timeout(DEBOUNCE * 2, requests.recv())
            .await
            .is_err()
    );
    bindings.send(vec!["a".into()]).unwrap();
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
    bindings.send(Vec::new()).unwrap();
    tokio::task::yield_now().await;
    release_first.notify_one();
    assert!(
        tokio::time::timeout(DEBOUNCE * 2, requests.recv())
            .await
            .is_err()
    );
    bindings.send(vec!["a".into()]).unwrap();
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
            initiator_session_id: Some("operator".into()),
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
    bindings.send(Vec::new()).unwrap();
    sqlx::query("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('b','Second','pi','default','test')")
        .execute(&db).await.unwrap();
    assert!(
        tokio::time::timeout(DEBOUNCE * 2, requests.recv())
            .await
            .is_err()
    );
    bindings
        .send(vec!["a".into(), "missing".into(), "expired".into()])
        .unwrap();
    let mut expected = vec![
        patch,
        (
            Method::PUT,
            format!("{path}/status"),
            json!({"work_status":"idle"}),
        ),
        (
            Method::DELETE,
            path.replace("/bots/a", "/bots/missing"),
            Value::Null,
        ),
    ];
    expected.push((
        Method::DELETE,
        path.replace("/bots/a", "/bots/expired"),
        Value::Null,
    ));
    while !expected.is_empty() {
        let received = next(&mut requests).await;
        let index = expected
            .iter()
            .position(|item| item == &received)
            .expect("unexpected report after enabling Cowork");
        expected.swap_remove(index);
    }
    bots.archive("a").await.unwrap();
    assert_eq!(
        next(&mut requests).await,
        (
            Method::PUT,
            format!("{path}/status"),
            json!({"work_status":"archived"})
        )
    );
    bots.unarchive("a").await.unwrap();
    assert_eq!(
        next(&mut requests).await,
        (
            Method::PUT,
            format!("{path}/status"),
            json!({"work_status":"idle"})
        )
    );
    bots.delete("a").await.unwrap();
    assert_eq!(
        next(&mut requests).await,
        (Method::DELETE, path, Value::Null)
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(1500), requests.recv())
            .await
            .is_err()
    );
    stop.send(true).unwrap();
    task.await.unwrap();
    server.abort();
}
