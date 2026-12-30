mod topics;

use super::{
    common::test_app::TestApp,
    support::http::{TOKEN, get_json, json_response, post_json},
};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use pontia_bot::identity::BotRole;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn fixture() -> TestApp {
    let app = TestApp::new().await;
    sqlx::query(
        "INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id)
        VALUES ('a','A','missing','test','model','s'), ('b','B','missing','test','model','t')",
    )
    .execute(&app.db)
    .await
    .unwrap();
    app
}

async fn message(app: &TestApp, bot: &str, id: &str, time: &str, status: &str) {
    sqlx::query("INSERT INTO bot_messages(bot_id,id,kind,created_at,status,content) VALUES (?,?,'user_input',?,?,?)")
        .bind(bot).bind(id).bind(time).bind(status).bind(id).execute(&app.db).await.unwrap();
}

async fn event(app: &TestApp, session: &str, id: &str, time: &str, kind: &str) {
    sqlx::query(
        "INSERT INTO events(session_id,event_id,source,client_type,event_type,occurred_at,payload)
        VALUES (?,?,'agent_adapter','generic',?,?,?)",
    )
    .bind(session)
    .bind(id)
    .bind(kind)
    .bind(time)
    .bind(json!({"reason":"host_exited"}).to_string())
    .execute(&app.db)
    .await
    .unwrap();
}

async fn workflow(app: &TestApp, bot: &str, id: &str, title: &str, time: &str) {
    sqlx::query(
        "INSERT INTO workflows
         (workflow_id,title,cwd,state,initiator_session_id,target_kind,target_application_id,target_id,created_at)
         VALUES (?,?,'/work','running','origin','application','bot',?,?)",
    )
    .bind(id)
    .bind(title)
    .bind(bot)
    .bind(time)
    .execute(&app.db)
    .await
    .unwrap();
}

async fn get(app: &TestApp, bot: &str, query: &[(&str, &str)]) -> (StatusCode, Value) {
    let base = format!("/api/v1/bots/{bot}/messages");
    let mut url = reqwest::Url::parse(&format!("http://localhost{base}")).unwrap();
    url.query_pairs_mut().extend_pairs(query.iter().copied());
    get_json(app.state.clone(), &url.as_str()["http://localhost".len()..]).await
}

async fn page(app: &TestApp, query: &[(&str, &str)]) -> Value {
    let (status, body) = get(app, "a", query).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["data"].clone()
}

async fn workflow_page(app: &TestApp, query: &[(&str, &str)]) -> (StatusCode, Value) {
    let conversations = crate::common::http::conversations(&app.state).with_workflows(
        pontia_workflow::WorkflowQueryService::new(app.workflows.clone()),
    );
    let router =
        pontia_http::bot_router(pontia_http::BotState::new(app.state.clone(), conversations));
    let mut url = reqwest::Url::parse("http://localhost/api/v1/bots/a/messages").unwrap();
    url.query_pairs_mut().extend_pairs(query.iter().copied());
    let response = router
        .oneshot(
            Request::builder()
                .uri(&url.as_str()["http://localhost".len()..])
                .header("Authorization", format!("Bearer {TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    json_response(response).await
}

fn ids(page: &Value) -> Vec<&str> {
    page["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn pages_and_anchors_use_the_same_millisecond_and_binary_id_order() {
    let app = fixture().await;
    for (session, bot) in [("s", "a"), ("t", "b")] {
        sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES (?,'generic','error','bot',?)").bind(session).bind(BotRole::Bot.new_session_reference(bot)).execute(&app.db).await.unwrap();
    }
    // These four rows tie in UTC milliseconds. Fractional precision and time zone differ.
    event(
        &app,
        "s",
        "D",
        "2026-11-20T04:00:00.999999999+04:00",
        "session.error",
    )
    .await;
    event(
        &app,
        "s",
        "B",
        "2026-11-19T22:30:00.9991-01:30",
        "session.exited",
    )
    .await;
    message(&app, "a", "C", "2026-11-20T00:00:00.999Z", "normal").await;
    message(&app, "a", "a", "2026-11-20T00:00:00.999001Z", "normal").await;
    event(
        &app,
        "s",
        "early",
        "2026-11-20T08:00:00.99+08:00",
        "session.error",
    )
    .await;
    message(&app, "a", "last", "2026-11-20T00:00:01Z", "normal").await;
    event(
        &app,
        "s",
        "hidden",
        "2026-12-01T00:00:00Z",
        "turn.completed",
    )
    .await;
    message(&app, "b", "other", "2026-12-01T00:00:00Z", "normal").await;
    event(
        &app,
        "t",
        "foreign-event",
        "2026-12-01T00:00:00Z",
        "session.error",
    )
    .await;

    crate::common::http::conversations(&app.state)
        .register_failures()
        .await
        .unwrap()
        .catch_up()
        .await
        .unwrap();
    let expected = ["early", "B", "C", "D", "a", "last"];
    let latest = page(&app, &[]).await;
    assert_eq!(ids(&latest), expected);
    assert_eq!(latest["notice_session_id"], "s");
    assert!(latest["next_before"].is_null());
    assert!(latest["generation_notice"].is_null());
    let mut paged = page(&app, &[("limit", "1")]).await;
    for (index, id) in expected.iter().rev().enumerate() {
        assert_eq!(ids(&paged), [*id]);
        if index + 1 < expected.len() {
            paged = page(
                &app,
                &[
                    ("before", paged["next_before"].as_str().unwrap()),
                    ("limit", "1"),
                ],
            )
            .await;
        }
    }
    assert!(paged["next_before"].is_null());
    let middle = page(&app, &[("around", "D"), ("limit", "3")]).await;
    assert_eq!(ids(&middle), ["C", "D", "a"]);
    let cursor = middle["next_before"].as_str().unwrap();
    assert_eq!(
        ids(&page(&app, &[("before", cursor)]).await),
        ["early", "B"]
    );
    assert_eq!(
        ids(&page(&app, &[("around", "early"), ("limit", "3")]).await),
        ["early", "B", "C"]
    );
    assert_eq!(
        ids(&page(&app, &[("around", "last"), ("limit", "3")]).await),
        ["D", "a", "last"]
    );
    for invisible in ["hidden", "foreign-event", "unknown", "other"] {
        assert_eq!(
            get(&app, "a", &[("around", invisible)]).await.0,
            StatusCode::NOT_FOUND
        );
    }
    for query in [
        vec![("before", "bad")],
        vec![("before", cursor), ("around", "D")],
        vec![("limit", "0")],
        vec![("limit", "101")],
        vec![("limit", "lots")],
    ] {
        assert_eq!(get(&app, "a", &query).await.0, StatusCode::BAD_REQUEST);
    }
    assert_eq!(
        get(&app, "b", &[("before", cursor)]).await.0,
        StatusCode::BAD_REQUEST
    );
    sqlx::query("UPDATE bots SET current_session_id=NULL WHERE bot_id='a'")
        .execute(&app.db)
        .await
        .unwrap();
    let (status, body) = get(&app, "a", &[("before", cursor)]).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "bot_timeline_reset");
    assert_eq!(get(&app, "a", &[("around", "D")]).await.0, StatusCode::OK);
    assert_eq!(
        ids(&page(&app, &[("around", "C"), ("limit", "1")]).await),
        ["C"]
    );
}

#[tokio::test]
async fn trigger_events_page_by_occurrence_and_keep_failed_deliveries() {
    let app = fixture().await;
    message(&app, "a", "first", "2026-11-20T00:00:00Z", "normal").await;
    for (id, kind, bot) in [
        ("a1", "test", "a"),
        ("a2", "recovered", "a"),
        ("a3", "suppressed", "a"),
        ("b1", "fired", "b"),
    ] {
        sqlx::query("INSERT INTO trigger_events(event_id,trigger_name,source_kind,event_kind,summary,action_kind,target_kind,target_application_id,target_id,delivery_status,occurred_at)
            VALUES(?,'Load','system_load',?,'CPU','notify','application','bot',?,'retryable_failure','2026-11-20T00:00:01Z')")
            .bind(id).bind(kind).bind(bot).execute(&app.db).await.unwrap();
    }
    let (_, body) = workflow_page(&app, &[("limit", "1")]).await;
    let latest = &body["data"];
    assert_eq!(ids(latest), ["a2"]);
    assert_eq!(latest["entries"][0]["kind"], "trigger_event");
    assert_eq!(latest["entries"][0]["delivery_status"], "retryable_failure");
    let (_, body) =
        workflow_page(&app, &[("before", latest["next_before"].as_str().unwrap())]).await;
    assert_eq!(ids(&body["data"]), ["first", "a1"]);
    let (_, body) = workflow_page(&app, &[("around", "a1")]).await;
    assert_eq!(ids(&body["data"]), ["first", "a1", "a2"]);
}

#[tokio::test]
async fn workflow_entries_merge_with_messages_across_pages_and_around_anchors() {
    let app = fixture().await;
    message(&app, "a", "first", "2026-11-20T00:00:00Z", "normal").await;
    workflow(
        &app,
        "a",
        "wf_build",
        "Build release",
        "2026-11-20T00:00:01Z",
    )
    .await;
    workflow(
        &app,
        "a",
        "wf_review",
        "Review release",
        "2026-11-20T00:00:02.000999Z",
    )
    .await;
    message(&app, "a", "z-last", "2026-11-20T00:00:02.000Z", "normal").await;
    workflow(
        &app,
        "b",
        "wf_foreign",
        "Foreign",
        "2026-11-20T00:00:01.500Z",
    )
    .await;
    sqlx::query(
        "INSERT INTO workflows
         (workflow_id,title,cwd,state,initiator_session_id,target_kind,target_id,created_at)
         VALUES ('wf_session','Session target','/work','running','origin','session','a','2026-11-20T00:00:01.750Z')",
    )
    .execute(&app.db)
    .await
    .unwrap();

    let (status, body) = workflow_page(&app, &[]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let latest = body["data"].clone();
    assert_eq!(ids(&latest), ["first", "wf_build", "wf_review", "z-last"]);
    assert_eq!(
        latest["entries"][1],
        json!({
            "kind": "workflow",
            "id": "wf_build",
            "workflow_id": "wf_build",
            "title": "Build release",
            "state": "running",
            "failure": null,
            "created_at": "2026-11-20T00:00:01Z"
        })
    );

    let (status, body) = workflow_page(&app, &[("around", "wf_build"), ("limit", "3")]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let around = body["data"].clone();
    assert_eq!(ids(&around), ["first", "wf_build", "wf_review"]);
    let (status, body) = workflow_page(&app, &[("limit", "1")]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut paged = body["data"].clone();
    let mut newest_first = Vec::new();
    loop {
        newest_first.push(ids(&paged)[0].to_string());
        let Some(cursor) = paged["next_before"].as_str() else {
            break;
        };
        let (status, body) = workflow_page(&app, &[("before", cursor), ("limit", "1")]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        paged = body["data"].clone();
    }
    assert_eq!(newest_first, ["z-last", "wf_review", "wf_build", "first"]);

    for invisible in ["wf_foreign", "wf_session"] {
        assert_eq!(
            workflow_page(&app, &[("around", invisible)]).await.0,
            StatusCode::NOT_FOUND
        );
    }
}

#[tokio::test]
async fn replies_keep_the_bots_file_context_after_its_session_exits() {
    let app = fixture().await;
    for (session, owner) in [
        ("s", "main:a:00000000-0000-0000-0000-000000000001"),
        ("helper", "helper:a:00000000-0000-0000-0000-000000000001"),
        ("t", "main:b:00000000-0000-0000-0000-000000000001"),
    ] {
        sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref,workspace_ref) VALUES (?,'generic','exited','bot',?,?)")
            .bind(session).bind(owner).bind(format!("/work/{session}")).execute(&app.db).await.unwrap();
    }
    sqlx::query("UPDATE bots SET current_session_id = NULL WHERE bot_id = 'a'")
        .execute(&app.db)
        .await
        .unwrap();

    let history = page(&app, &[]).await;
    assert_eq!(
        history["file_link_session"],
        json!({"session_id": "s", "workspace": "/work/s"})
    );
}

#[tokio::test]
async fn work_status_is_independent_of_message_pagination() {
    let app = fixture().await;
    sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES ('s','generic','busy','bot','main:a:00000000-0000-0000-0000-000000000001')")
        .execute(&app.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO turns(turn_id,session_id,state) VALUES ('turn','s','running')")
        .execute(&app.db)
        .await
        .unwrap();
    sqlx::query("UPDATE bots SET awaiting_reply=1, awaiting_reply_after=0 WHERE bot_id='a'")
        .execute(&app.db)
        .await
        .unwrap();
    message(&app, "a", "old", "2026-11-20T00:00:00.000Z", "normal").await;
    for n in 0..60 {
        message(
            &app,
            "a",
            &format!("recent-{n:02}"),
            "2026-11-20T01:00:00.000Z",
            "failed",
        )
        .await;
    }
    let tail = page(&app, &[]).await;
    assert_eq!(ids(&tail).len(), 50);
    assert!(
        tail["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["status"] == "failed")
    );
    assert_eq!(tail["status"], json!({"kind":"processing"}));
    let legacy = get_json(app.state.clone(), "/api/v1/bots/a").await.1;
    assert_eq!(legacy["data"]["messages"].as_array().unwrap().len(), 61);
    assert_eq!(legacy["data"]["status"], json!({"kind":"processing"}));
    sqlx::query("UPDATE bots SET awaiting_reply=0 WHERE bot_id='a'")
        .execute(&app.db)
        .await
        .unwrap();
    assert_eq!(page(&app, &[]).await["status"], json!({"kind":"busy"}));
    use pontia_core::domain::{EventSource, EventType, ReportedEvent};
    app.state
        .control()
        .event_ingest_service()
        .ingest_reported_event(ReportedEvent::new(
            "completed".into(),
            "s".into(),
            Some("turn".into()),
            EventSource::AgentAdapter,
            "generic".into(),
            EventType::TurnCompleted,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(page(&app, &[]).await["status"], json!({"kind":"idle"}));
}

async fn get_body(router: &Router, path: &str) -> Body {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(path)
                .header("Authorization", format!("Bearer {TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    response.into_body()
}

async fn next_update(stream: &mut Body) -> Value {
    let frame = tokio::time::timeout(std::time::Duration::from_secs(3), stream.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    let data = std::str::from_utf8(&frame)
        .unwrap()
        .trim()
        .strip_prefix("data:")
        .unwrap()
        .trim();
    serde_json::from_str(data).unwrap()
}

#[tokio::test]
async fn another_clients_retry_updates_the_original_row_off_the_tail_and_reset_recovers_it() {
    let app = fixture().await;
    let router = crate::common::http::router(app.state.clone());
    for path in [
        "/api/v1/bots/a/messages",
        "/api/v1/bots/a/stream?timeline=true",
    ] {
        let response = router
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    message(&app, "a", "retry-me", "2026-01-01T00:00:00Z", "failed").await;
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    assert_eq!(next_update(&mut live).await, json!({"type":"reset"}));
    let mut legacy = get_body(&router, "/api/v1/bots/a/stream").await;
    assert_eq!(next_update(&mut legacy).await, "changed");
    for n in 0..55 {
        message(
            &app,
            "a",
            &format!("later-{n}"),
            "2026-02-01T00:00:00Z",
            "normal",
        )
        .await;
    }
    assert!(!ids(&page(&app, &[]).await).contains(&"retry-me"));
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/bots/a/messages/retry-me/retry")
                .header("Authorization", format!("Bearer {TOKEN}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let (status, body) = json_response(response).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The fixture's unavailable client fails delivery after the retry marks the row normal.
    assert_eq!(body["data"]["message"]["status"], "failed");
    let started = next_update(&mut live).await;
    assert_eq!(started["type"], "message");
    assert_eq!(started["message"]["id"], "retry-me");
    assert_eq!(started["message"]["status"], "normal");
    let failed = loop {
        let update = next_update(&mut live).await;
        if update["type"] == "message" {
            break update;
        }
    };
    assert_eq!(failed["message"], body["data"]["message"]);
    assert_eq!(next_update(&mut legacy).await, "changed");
    let mut reconnected = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    assert_eq!(next_update(&mut reconnected).await, json!({"type":"reset"}));
    let anchored = page(&app, &[("around", "retry-me"), ("limit", "1")]).await;
    assert_eq!(anchored["entries"][0], body["data"]["message"]);
}

#[tokio::test]
async fn streaming_resets_for_current_session_notices_and_missed_updates() {
    use pontia_core::domain::{EventSource, EventType, ReportedEvent};

    let app = fixture().await;
    let conversations = crate::common::http::conversations(&app.state);
    let router = pontia_http::bot_router(pontia_http::BotState::new(
        app.state.clone(),
        conversations.clone(),
    ));
    let events = app.state.control().event_ingest_service();
    let subscription = conversations.register_failures().await.unwrap();
    for (session, bot) in [("s", "a"), ("t", "b")] {
        events
            .ingest_reported_event(ReportedEvent::new(
                format!("created-{session}"),
                session.into(),
                None,
                EventSource::AgentAdapter,
                "generic".into(),
                EventType::SessionCreated,
                json!({}),
            ))
            .await
            .unwrap();
        sqlx::query(
            "UPDATE sessions SET application_id='bot',application_ref=? WHERE session_id=?",
        )
        .bind(BotRole::Bot.new_session_reference(bot))
        .bind(session)
        .execute(&app.db)
        .await
        .unwrap();
    }
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    assert_eq!(next_update(&mut live).await, json!({"type":"reset"}));
    for session in ["t", "s"] {
        events
            .ingest_reported_event(ReportedEvent::new(
                format!("exit-{session}"),
                session.into(),
                None,
                EventSource::AgentAdapter,
                "generic".into(),
                EventType::SessionExited,
                json!({"reason":if session=="s" {"host_exited"}else{"management_exit"}}),
            ))
            .await
            .unwrap();
    }
    assert_eq!(next_update(&mut live).await, json!({"type":"reset"}));
    subscription.catch_up().await.unwrap();
    assert_eq!(next_update(&mut live).await, json!({"type":"reset"}));
    assert_eq!(get(&app, "b", &[]).await.1["data"]["entries"], json!([]));
    let notices = page(&app, &[]).await;
    assert_eq!(ids(&notices), ["exit-s"]);

    // Stop polling this subscription while another client repeatedly retries the same row.
    sqlx::query("UPDATE bots SET current_session_id=NULL WHERE bot_id='a'")
        .execute(&app.db)
        .await
        .unwrap();
    message(&app, "a", "older", "2026-01-01T00:00:00Z", "failed").await;
    for _ in 0..40 {
        conversations.retry("a", "older").await.unwrap();
    }
    assert_eq!(next_update(&mut live).await, json!({"type":"reset"}));
}

#[tokio::test]
async fn helper_busy_idle_and_exit_events_refresh_only_the_owning_bot() {
    use pontia_core::domain::{EventSource, EventType, ReportedEvent};

    let app = fixture().await;
    let events = app.state.control().event_ingest_service();
    events
        .ingest_reported_event(ReportedEvent::new(
            "helper-created".into(),
            "worker".into(),
            None,
            EventSource::AgentAdapter,
            "generic".into(),
            EventType::SessionCreated,
            json!({}),
        ))
        .await
        .unwrap();
    sqlx::query("INSERT INTO bot_helpers(reference,bot_id,session_id) VALUES ('helper:a:00000000-0000-0000-0000-000000000001','a','worker')")
        .execute(&app.db).await.unwrap();
    let router = crate::common::http::router(app.state.clone());
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    let mut other = get_body(&router, "/api/v1/bots/b/stream?timeline=true").await;
    next_update(&mut live).await;
    next_update(&mut other).await;
    for (id, kind, turn) in [
        ("started", EventType::TurnStarted, Some("task".into())),
        ("completed", EventType::TurnCompleted, Some("task".into())),
        ("exited", EventType::SessionExited, None),
    ] {
        events
            .ingest_reported_event(ReportedEvent::new(
                id.into(),
                "worker".into(),
                turn,
                EventSource::AgentAdapter,
                "generic".into(),
                kind,
                json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(next_update(&mut live).await, json!({"type":"changed"}));
    }
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(30), other.frame())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn workflow_lifecycle_refreshes_only_the_target_bot_and_updates_work_status() {
    use pontia_workflow::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord};

    let app = fixture().await;
    for (session_id, reference) in [
        ("operator-a", "main:a:00000000-0000-0000-0000-000000000001"),
        ("node-a", "workflow:node-a"),
        ("operator-b", "main:b:00000000-0000-0000-0000-000000000001"),
    ] {
        sqlx::query(
            "INSERT INTO sessions(session_id,client_type,state,application_id,application_ref)
             VALUES (?,'generic','idle','bot',?)",
        )
        .bind(session_id)
        .bind(reference)
        .execute(&app.db)
        .await
        .unwrap();
    }
    let conversations = crate::common::http::conversations(&app.state).with_workflows(
        pontia_workflow::WorkflowQueryService::new(app.workflows.clone()),
    );
    let router = pontia_http::bot_router(pontia_http::BotState::new(
        app.state.clone(),
        conversations.clone(),
    ));
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    let mut other = get_body(&router, "/api/v1/bots/b/stream?timeline=true").await;
    next_update(&mut live).await;
    next_update(&mut other).await;

    let workflows = app
        .workflows
        .clone()
        .with_application_target(pontia_bot::conversation::workflow_delivery_target);
    workflows
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("operator-a".into()),
                workflow_id: "workflow-a".into(),
                title: "Workflow A".into(),
                cwd: "/work".into(),
                state: "pending".into(),
            },
            vec![
                CreateWorkflowNodeRecord {
                    node_id: "first-a".into(),
                    workflow_id: "workflow-a".into(),
                    node_key: "first".into(),
                    depends_on: vec![],
                    step_index: 0,
                    phase: "Build".into(),
                    title: "First node".into(),
                    instructions: "Work".into(),
                    execution_profile_id: None,
                },
                CreateWorkflowNodeRecord {
                    node_id: "second-a".into(),
                    workflow_id: "workflow-a".into(),
                    node_key: "second".into(),
                    depends_on: vec!["first".into()],
                    step_index: 1,
                    phase: "Review".into(),
                    title: "Second node".into(),
                    instructions: "Review".into(),
                    execution_profile_id: None,
                },
            ],
        )
        .await
        .unwrap();
    assert_eq!(next_update(&mut live).await, json!({"type":"changed"}));
    let (status, timeline) = workflow_page(&app, &[]).await;
    assert_eq!(status, StatusCode::OK, "{timeline}");
    assert!(
        timeline["data"]["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["workflow_id"] == "workflow-a")
    );
    assert_eq!(
        conversations.chat("a").await.unwrap().status,
        pontia_bot::conversation::WorkStatus::Idle
    );

    workflows.start_workflow("workflow-a").await.unwrap();
    assert_eq!(next_update(&mut live).await, json!({"type":"changed"}));
    assert_eq!(
        conversations.chat("a").await.unwrap().status,
        pontia_bot::conversation::WorkStatus::Working {
            title: "First node".into()
        }
    );

    workflows
        .finish_node_activation("first-a", "node-a")
        .await
        .unwrap();
    assert_eq!(next_update(&mut live).await, json!({"type":"changed"}));
    sqlx::query(
        "UPDATE workflow_nodes SET completed_at='2026-12-01T00:00:00Z' WHERE node_id='first-a'",
    )
    .execute(&app.db)
    .await
    .unwrap();
    assert_eq!(
        conversations.chat("a").await.unwrap().status,
        pontia_bot::conversation::WorkStatus::Working {
            title: "Workflow A".into()
        }
    );
    assert!(
        workflows
            .claim_node_activation("workflow-a", "second-a")
            .await
            .unwrap()
    );
    assert_eq!(next_update(&mut live).await, json!({"type":"changed"}));
    assert_eq!(
        conversations.chat("a").await.unwrap().status,
        pontia_bot::conversation::WorkStatus::Working {
            title: "Second node".into()
        }
    );

    sqlx::query("UPDATE workflow_nodes SET completed_at='2026-12-01T00:01:00Z',activating=0 WHERE node_id='second-a'")
        .execute(&app.db)
        .await
        .unwrap();
    workflows.complete_workflow("workflow-a").await.unwrap();
    assert_eq!(next_update(&mut live).await, json!({"type":"changed"}));
    assert_eq!(
        conversations.chat("a").await.unwrap().status,
        pontia_bot::conversation::WorkStatus::Idle
    );
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(30), other.frame())
            .await
            .is_err()
    );

    workflows
        .create_workflow(CreateWorkflowRecord {
            initiator_session_id: Some("operator-b".into()),
            workflow_id: "workflow-b".into(),
            title: "Workflow B".into(),
            cwd: "/work".into(),
            state: "pending".into(),
        })
        .await
        .unwrap();
    assert_eq!(next_update(&mut other).await, json!({"type":"changed"}));
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(30), live.frame())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn helper_api_requires_title_and_send_to_user_rejects_working_on() {
    let app = fixture().await;
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&app.db)
        .await
        .unwrap();
    for (endpoint, input) in [
        (
            "helper",
            json!({"session_id":"s","command":{"action":"create","input":{"temporary":"task","description":"Task","message":"Start"}}}),
        ),
        (
            "send-to-user",
            json!({"session_id":"s","input":{"message":"Hello","thread":null,"working_on":"Task"}}),
        ),
    ] {
        let (status, body) =
            post_json(app.state.clone(), &format!("/local/bot/{endpoint}"), input).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body["error"]["code"], "invalid_request");
    }
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(before, after);
}

#[tokio::test]
async fn new_message_requests_cap_quotes_and_return_the_stored_excerpt() {
    let app = fixture().await;
    let id = "bmsg_0193a000-0000-7000-8000-000000000002";
    for (text, expected, excerpt) in [
        ("a".repeat(2000), "a".repeat(2000), ""),
        (
            "a".repeat(2001),
            format!("{}…", "a".repeat(2000)),
            " excerpt=\"true\"",
        ),
        (
            "😀".repeat(2001),
            format!("{}…", "😀".repeat(2000)),
            " excerpt=\"true\"",
        ),
    ] {
        let content =
            format!("<user_quote message_id=\"{id}\" speaker=\"Bot\">{text}</user_quote>\nExplain");
        let expected = format!(
            "<user_quote message_id=\"{id}\" speaker=\"Bot\"{excerpt}>{expected}</user_quote>\nExplain"
        );
        let (status, body) = post_json(
            app.state.clone(),
            "/api/v1/bots/a/messages",
            json!({"content": content}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["data"]["message"]["content"], expected);
        let stored: String = sqlx::query_scalar("SELECT content FROM bot_messages WHERE id = ?")
            .bind(body["data"]["message"]["id"].as_str().unwrap())
            .fetch_one(&app.db)
            .await
            .unwrap();
        assert_eq!(stored, expected);
    }
}

#[tokio::test]
async fn context_returns_the_nearest_fifty_in_timeline_order_and_scopes_the_anchor() {
    let app = fixture().await;
    for n in 0..60 {
        let id = format!("m{n:02}");
        message(
            &app,
            "a",
            &id,
            &format!("2026-11-20T00:00:{n:02}Z"),
            "normal",
        )
        .await;
    }
    sqlx::query("UPDATE bot_messages SET thread_id='bthr_test'")
        .execute(&app.db)
        .await
        .unwrap();
    let (status, body) = get_json(app.state.clone(), "/api/v1/bots/a/messages/m30/context").await;
    assert_eq!(status, StatusCode::OK);
    let context = &body["data"];
    assert_eq!(context["truncated"], true);
    let messages = context["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 50);
    assert_eq!(messages.first().unwrap()["id"], "m06");
    assert_eq!(messages.last().unwrap()["id"], "m55");
    assert!(
        messages
            .windows(2)
            .all(|rows| rows[0]["created_at"].as_str() < rows[1]["created_at"].as_str())
    );
    assert_eq!(
        get_json(app.state.clone(), "/api/v1/bots/b/messages/m30/context")
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn attaching_a_message_requires_the_current_bot_session_and_its_credential() {
    let app = fixture().await;
    let previous = "bmsg_0193a000-0000-7000-8000-000000000001";
    let follow = "bmsg_0193a000-0000-7000-8000-000000000002";
    message(&app, "a", previous, "2026-01-01T00:00:00Z", "normal").await;
    message(&app, "a", follow, "2026-01-02T00:00:00Z", "normal").await;
    for session in ["s", "old"] {
        sqlx::query(
            "INSERT INTO sessions(session_id, client_type, state, application_id, application_ref)
            VALUES (?, 'generic', 'idle', 'bot', ?)",
        )
        .bind(session)
        .bind(BotRole::Bot.new_session_reference("a"))
        .execute(&app.db)
        .await
        .unwrap();
    }
    let router = crate::common::http::router(app.state.clone());
    sqlx::query("UPDATE sessions SET session_token='pst_v1_' || session_id")
        .execute(&app.db)
        .await
        .unwrap();
    for (path, input) in [
        ("send-to-user", json!({"message":"missing"})),
        (
            "send-to-user",
            json!({"message":"old","thread":null,"related_to":[previous]}),
        ),
        (
            "send-to-user",
            json!({"message":"invalid","thread":null,"attach_user_messages":[follow]}),
        ),
        (
            "send-to-user",
            json!({"message":"invalid","thread":"bthr_hidden"}),
        ),
        (
            "send-to-user",
            json!({"message":"invalid","thread":previous,"attach_user_messages":["bthr_hidden"]}),
        ),
        (
            "thread/attach",
            json!({"thread":"bthr_hidden","message_ids":[follow]}),
        ),
        ("thread/attach", json!({"thread":previous,"message_ids":[]})),
        (
            "thread/attach",
            json!({"thread":previous,"message_ids":["bthr_hidden"]}),
        ),
    ] {
        let request = Request::post(format!("/local/bot/{path}"))
            .header("Content-Type", "application/json")
            .header("authorization", "Bearer pst_v1_s")
            .body(Body::from(
                json!({"session_id":"s","input":input}).to_string(),
            ))
            .unwrap();
        let (status, body) = json_response(router.clone().oneshot(request).await.unwrap()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(!body.to_string().contains("bthr_"));
    }
    let removed = Request::post("/local/bot/link-message")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router.clone().oneshot(removed).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    let before = page(&app, &[]).await;
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    assert_eq!(next_update(&mut live).await, json!({"type":"reset"}));
    for (session, credential, expected) in [
        ("s", "old", StatusCode::FORBIDDEN),
        ("old", "s", StatusCode::FORBIDDEN),
        ("s", "s", StatusCode::OK),
    ] {
        let body = json!({
            "session_id": session,
            "input": {"thread":previous,"message_ids":[follow]},
        });
        let request = Request::builder()
            .method("POST")
            .uri("/local/bot/thread/attach")
            .header("Content-Type", "application/json")
            .header("authorization", format!("Bearer pst_v1_{credential}"))
            .body(Body::from(body.to_string()))
            .unwrap();
        let (status, body) = json_response(router.clone().oneshot(request).await.unwrap()).await;
        assert_eq!(status, expected, "{body}");
        if status.is_success() {
            assert_eq!(
                body["data"],
                json!({"thread":previous,"message_ids":[follow]})
            );
        }
    }
    assert_eq!(next_update(&mut live).await, json!({"type":"changed"}));
    assert_eq!(page(&app, &[]).await["entries"], before["entries"]);
    let (status, context) = get_json(
        app.state.clone(),
        &format!("/api/v1/bots/a/messages/{follow}/context"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!context.to_string().contains("bthr_"));
    assert!(!context.to_string().contains("thread_id"));
    assert_eq!(context["data"]["messages"], before["entries"]);

    let more = "bmsg_0193a000-0000-7000-8000-000000000003";
    message(&app, "a", more, "2026-01-03T00:00:00Z", "normal").await;
    let input = json!({"message":"Answer","thread":follow,"attach_user_messages":[more]});
    let request = Request::post("/local/bot/send-to-user")
        .header("Content-Type", "application/json")
        .header("authorization", "Bearer pst_v1_s")
        .body(Body::from(
            json!({"session_id":"s","input":input}).to_string(),
        ))
        .unwrap();
    let (status, body) = json_response(router.clone().oneshot(request).await.unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!body.to_string().contains("bthr_"));
    let update = loop {
        let event = next_update(&mut live).await;
        if event["type"] == "message" {
            break event;
        }
    };
    assert_eq!(update["message"]["id"], body["data"]["message_id"]);
    assert!(!update.to_string().contains("bthr_"));
    assert!(!update.to_string().contains("thread_id"));
    let (_, context) = get_json(
        app.state.clone(),
        &format!("/api/v1/bots/a/messages/{more}/context"),
    )
    .await;
    assert_eq!(context["data"]["messages"].as_array().unwrap().len(), 4);
}
