use super::*;
use crate::support::http::get_router_json;
use pontia_bot::messages::{MessageKind, MessageService};

const TOPICS: &str = "/api/v1/bots/a/topics";

async fn post(router: &Router, path: &str, input: Value) -> (StatusCode, Value) {
    write_json(router, "POST", path, input).await
}

async fn write_json(
    router: &Router,
    method: &str,
    path: &str,
    input: Value,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("Authorization", format!("Bearer {TOKEN}"))
        .header("Content-Type", "application/json")
        .body(Body::from(input.to_string()))
        .unwrap();
    json_response(router.clone().oneshot(request).await.unwrap()).await
}

async fn create(router: &Router, root: &str) -> String {
    let (status, body) = post(router, TOPICS, json!({"root_message_id":root,"title":root})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["imported_count"], 0);
    body["data"]["topic"]["id"].as_str().unwrap().to_owned()
}

async fn query(router: &Router, path: &str, params: &[(&str, &str)]) -> Value {
    let mut url = reqwest::Url::parse(&format!("http://localhost{path}")).unwrap();
    url.query_pairs_mut().extend_pairs(params.iter().copied());
    let (status, body) =
        get_router_json(router.clone(), &url.as_str()["http://localhost".len()..]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["data"].clone()
}

async fn next_topic_content_update(stream: &mut Body, topic_id: &str) -> Value {
    loop {
        let update = next_update(stream).await;
        if update["type"] != "topic_activity" {
            return update;
        }
        assert_eq!(update["topic_id"], topic_id);
    }
}

#[tokio::test]
async fn creating_a_topic_reports_conflicts_and_broadcasts_on_existing_streams() {
    let app = fixture().await;
    message(&app, "a", "root", "2020-01-01T00:00:00Z", "normal").await;
    let router = crate::common::http::router(app.state.clone());
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    let mut legacy = get_body(&router, "/api/v1/bots/a/stream").await;
    assert_eq!(next_update(&mut live).await, json!({"type":"reset"}));
    assert_eq!(next_update(&mut legacy).await, "changed");

    let id = create(&router, "root").await;
    assert_eq!(
        next_topic_content_update(&mut live, &id).await,
        json!({"type":"topic_changed","topic_id":id})
    );
    assert_eq!(next_update(&mut legacy).await, "changed");
    let (status, conflict) = post(
        &router,
        TOPICS,
        json!({"root_message_id":"root","title":"Another"}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(conflict["error"]["code"], "topic_already_exists");
    assert_eq!(conflict["meta"]["topic_id"], id);

    let (status, body) = post(
        &router,
        "/api/v1/bots/a/messages",
        json!({"content":"Follow up","topic_id":id}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let sent = &body["data"]["message"];
    assert_eq!(sent["topics"][0]["id"], id);
    let update = next_topic_content_update(&mut live, &id).await;
    assert_eq!(update["type"], "message");
    assert_eq!(update["message"]["id"], sent["id"]);
    assert_eq!(update["message"]["topics"], sent["topics"]);

    let timeline = page(&app, &[]).await;
    assert_eq!(ids(&timeline), ["root"]);
    assert_eq!(timeline["entries"][0]["root_topic"]["id"], id);

    let (status, _) = post(
        &router,
        "/api/v1/bots/b/messages",
        json!({"content":"Foreign","topic_id":id}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

async fn topics_with_context() -> (TestApp, Router, String, String) {
    let app = fixture().await;
    for (n, id) in ["context", "root", "second", "outside"]
        .into_iter()
        .enumerate()
    {
        message(&app, "a", id, &format!("2020-01-01T00:00:0{n}Z"), "normal").await;
    }
    sqlx::query("INSERT INTO bot_message_links VALUES ('root','context')")
        .execute(&app.db)
        .await
        .unwrap();
    let router = crate::common::http::router(app.state.clone());
    let first = create(&router, "second").await;
    let (status, body) = post(
        &router,
        TOPICS,
        json!({"root_message_id":"root","title":"Review","include_context":true}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["imported_count"], 1);
    let topic = body["data"]["topic"]["id"].as_str().unwrap();
    for id in ["context", "outside"] {
        let request = Request::put(format!("/api/v1/bots/a/messages/{id}/todo"))
            .header("Authorization", format!("Bearer {TOKEN}"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            router.clone().oneshot(request).await.unwrap().status(),
            StatusCode::OK
        );
    }

    (app, router, first, topic.to_owned())
}

#[tokio::test]
async fn topic_list_pages_by_activity_and_filters_open_todos() {
    let (_app, router, first, topic) = topics_with_context().await;
    let topics = query(&router, TOPICS, &[("limit", "1")]).await;
    assert_eq!(topics["topics"][0]["id"], topic);
    let older = query(
        &router,
        TOPICS,
        &[("before", topics["next_before"].as_str().unwrap())],
    )
    .await;
    assert_eq!(older["topics"][0]["id"], first);
    let filtered = query(&router, TOPICS, &[("filter", "todo")]).await;
    assert_eq!(filtered["topics"], topics["topics"]);
}

#[tokio::test]
async fn topic_message_pages_preserve_the_root_and_scope_anchors() {
    let (_app, router, _, topic) = topics_with_context().await;
    let path = format!("{TOPICS}/{topic}/messages");
    let latest = query(&router, &path, &[("limit", "1")]).await;
    assert_eq!(ids(&latest), ["root"]);
    assert_eq!(latest["entries"][0]["membership"], "root");
    let earlier = query(
        &router,
        &path,
        &[("before", latest["next_before"].as_str().unwrap())],
    )
    .await;
    assert_eq!(ids(&earlier), ["context"]);
    assert_eq!(earlier["root_message"]["id"], "root");
    assert_eq!(earlier["entries"][0]["membership"], "context");
    assert_eq!(
        ids(&query(&router, &path, &[("around", "context"), ("limit", "1")]).await),
        ["context"]
    );
    assert_eq!(
        get_router_json(router.clone(), &format!("{path}?around=outside"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn topic_workflow_cards_page_and_locate_with_messages() {
    let (app, router, sibling, topic) = topics_with_context().await;
    sqlx::query("INSERT INTO workflows(workflow_id,title,cwd,state,target_kind,target_application_id,target_id,created_at,failure_message)
        VALUES ('wf_review','Review changes','/work','failed','application','bot_topic',?,'2099-01-01T00:00:00Z','Quota exhausted')")
        .bind(format!("a:{topic}")).execute(&app.db).await.unwrap();
    let path = format!("{TOPICS}/{topic}/messages");
    let latest = query(&router, &path, &[("limit", "1")]).await;
    assert_eq!(
        latest["entries"],
        json!([{"kind":"workflow","id":"wf_review","workflow_id":"wf_review","title":"Review changes","state":"failed","failure":{"summary":"Quota exhausted"},"created_at":"2099-01-01T00:00:00Z"}])
    );
    let earlier = query(
        &router,
        &path,
        &[
            ("before", latest["next_before"].as_str().unwrap()),
            ("limit", "1"),
        ],
    )
    .await;
    assert_eq!(ids(&earlier), ["root"]);
    assert_eq!(
        ids(&query(&router, &path, &[("around", "wf_review"), ("limit", "2")]).await),
        ["root", "wf_review"]
    );
    assert_eq!(
        get_router_json(
            router,
            &format!("{TOPICS}/{sibling}/messages?around=wf_review")
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn todo_lists_and_counts_follow_main_and_topic_membership() {
    let (app, router, sibling, topic) = topics_with_context().await;
    let todos = "/api/v1/bots/a/todos";
    assert_eq!(
        query(&router, todos, &[]).await["open"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let main = query(&router, todos, &[("main_only", "true")]).await;
    assert_eq!(main["open"].as_array().unwrap().len(), 1);
    assert_eq!(main["open"][0]["id"], "outside");
    let timeline = page(&app, &[]).await;
    assert_eq!(timeline["main_open_todo_count"], 1);
    assert_eq!(timeline["open_todo_count"], 2);
    let topics = query(&router, TOPICS, &[]).await;
    for row in topics["topics"].as_array().unwrap() {
        assert_eq!(row["open_todo_count"], i64::from(row["id"] == topic));
    }
    assert_eq!(
        query(&router, todos, &[("topic_id", &sibling)]).await["open"],
        json!([])
    );
    let scoped = query(&router, todos, &[("topic_id", &topic)]).await;
    let open = scoped["open"].as_array().unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0]["id"], "context");
    assert_eq!(open[0]["topics"][0]["id"], topic);
    for method in ["DELETE", "PUT"] {
        let request = Request::builder()
            .method(method)
            .uri("/api/v1/bots/a/messages/context/todo")
            .header("Authorization", format!("Bearer {TOKEN}"))
            .body(Body::empty())
            .unwrap();
        let (status, body) = json_response(router.clone().oneshot(request).await.unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["data"]["message"]["topics"][0]["id"], topic);
        if method == "DELETE" {
            let scoped = query(&router, todos, &[("topic_id", &topic)]).await;
            assert_eq!(scoped["open"], json!([]));
            assert_eq!(scoped["recently_resolved"][0]["id"], "context");
            let main = query(&router, todos, &[("main_only", "true")]).await;
            assert_eq!(main["recently_resolved"], json!([]));
        }
    }
}

#[tokio::test]
async fn search_and_dag_context_return_imported_topic_membership() {
    let (_app, router, _, topic) = topics_with_context().await;
    for (path, params) in [
        ("/api/v1/bots/a/messages/search", vec![("q", "context")]),
        ("/api/v1/bots/a/messages/root/context", vec![]),
    ] {
        let result = query(&router, path, &params).await;
        let message = &result["messages"][0];
        assert_eq!(message["id"], "context");
        assert_eq!(message["topics"][0]["id"], topic);
    }
}

#[tokio::test]
async fn topic_updates_return_the_summary_and_notify_the_live_stream() {
    let (_app, router, _, id) = topics_with_context().await;
    let path = format!("{TOPICS}/{id}");
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    assert_eq!(next_update(&mut live).await, json!({"type":"reset"}));

    for (change, title, status, pinned) in [
        (json!({"title":" Renamed "}), "Renamed", "open", false),
        (json!({"pinned":true}), "Renamed", "open", true),
        (json!({"status":"archived"}), "Renamed", "archived", true),
        (
            json!({"status":"open", "pinned":false}),
            "Renamed",
            "open",
            false,
        ),
    ] {
        let (code, body) = write_json(&router, "PATCH", &path, change).await;
        assert_eq!(code, StatusCode::OK, "{body}");
        let topic = &body["data"]["topic"];
        assert_eq!(topic["id"], id);
        assert_eq!(topic["title"], title);
        assert_eq!(topic["status"], status);
        assert_eq!(topic["pinned"], pinned);
        assert_eq!(
            next_update(&mut live).await,
            json!({"type":"topic_changed","topic_id":id})
        );
        if status == "archived" {
            assert_eq!(
                next_update(&mut live).await,
                json!({"type":"topic_activity","topic_id":id,"work_status":{"kind":"idle"}})
            );
        }
    }
}

#[tokio::test]
async fn archiving_a_topic_blocks_replies_and_updates_filtered_lists() {
    let (_app, router, first, id) = topics_with_context().await;
    let path = format!("{TOPICS}/{id}");
    let (code, archived) = write_json(&router, "PATCH", &path, json!({"status":"archived"})).await;
    assert_eq!(code, StatusCode::OK, "{archived}");
    let (code, body) = post(
        &router,
        "/api/v1/bots/a/messages",
        json!({"content":"Follow up","topic_id":id}),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "state_conflict");
    for (filter, expected) in [
        ("open", vec![&first]),
        ("todo", vec![]),
        ("archived", vec![&id]),
    ] {
        let list = query(&router, TOPICS, &[("filter", filter)]).await;
        let ids: Vec<_> = list["topics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|topic| topic["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, expected);
        if filter == "archived" {
            assert_eq!(list["topics"][0], archived["data"]["topic"]);
        }
    }

    let (code, body) = write_json(&router, "PATCH", &path, json!({"status":"open"})).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let todos = query(&router, TOPICS, &[("filter", "todo")]).await;
    assert_eq!(todos["topics"][0]["id"], id);
}

#[tokio::test]
async fn topic_patch_rejects_invalid_fields_and_foreign_topics() {
    let (_app, router, _, id) = topics_with_context().await;
    let path = format!("{TOPICS}/{id}");
    for input in [
        json!({}),
        json!({"title":" "}),
        json!({"title":"字".repeat(61)}),
        json!({"status":"closed"}),
        json!({"pinned":"true"}),
        json!({"color":"red"}),
    ] {
        let (status, body) = write_json(&router, "PATCH", &path, input).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["code"], "invalid_request");
    }
    let foreign = format!("/api/v1/bots/b/topics/{id}");
    assert_eq!(
        write_json(&router, "PATCH", &foreign, json!({"pinned":true}))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn main_timeline_hides_reply_only_messages_and_keeps_shared_context_and_roots() {
    let (app, router, first, id) = topics_with_context().await;
    sqlx::query(
        "INSERT INTO bot_topic_messages(topic_id,message_id,membership,message_timeline_ms)
         SELECT ?,id,'reply',timeline_ms FROM bot_messages WHERE id='context'",
    )
    .bind(first)
    .execute(&app.db)
    .await
    .unwrap();
    let message = MessageService::new(app.db.clone())
        .append_in_topic("a", MessageKind::BotReply, "Follow up", Some(&id))
        .await
        .unwrap();
    let reply = message.id.as_str();
    let latest = page(&app, &[("limit", "1")]).await;
    assert_eq!(ids(&latest), ["outside"]);
    let cursor = latest["next_before"].as_str().unwrap();
    assert_eq!(
        ids(&page(&app, &[("before", cursor)]).await),
        ["context", "root", "second"]
    );
    assert_eq!(
        get(&app, "a", &[("around", reply)]).await.0,
        StatusCode::NOT_FOUND
    );

    create(&router, reply).await;
    let around = page(&app, &[("around", reply)]).await;
    assert_eq!(
        ids(&around),
        ["context", "root", "second", "outside", reply]
    );
}

#[tokio::test]
async fn session_identity_scopes_replies_even_with_cross_topic_links() {
    let (app, router, open, archived) = topics_with_context().await;
    let archived_path = format!("{TOPICS}/{archived}");
    let (status, body) = write_json(
        &router,
        "PATCH",
        &archived_path,
        json!({"status":"archived"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    sqlx::query(
        "INSERT INTO sessions(session_id,client_type,state,application_id,application_ref,session_token)
         VALUES ('s','generic','idle','bot',?,'pst_v1_s')",
    )
    .bind(BotRole::Bot.new_session_reference("a"))
    .execute(&app.db)
    .await
    .unwrap();

    let input =
        json!({"session_id":"s","input":{"message":"Follow up","related_to":["root","second"]}});
    let request = Request::post("/local/bot/send-to-user")
        .header("Authorization", "Bearer pst_v1_s")
        .header("Content-Type", "application/json")
        .body(Body::from(input.to_string()))
        .unwrap();
    let (status, body) = json_response(router.clone().oneshot(request).await.unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let reply = body["data"]["message_id"].as_str().unwrap();
    assert_eq!(
        ids(&query(&router, &format!("{archived_path}/messages"), &[]).await),
        ["context", "root"]
    );
    assert_eq!(
        ids(&query(&router, &format!("{TOPICS}/{open}/messages"), &[]).await),
        ["second"]
    );
    assert!(ids(&page(&app, &[]).await).contains(&reply));
    let reference = BotRole::new_topic_session_reference("a", &open);
    sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref,session_token)
        VALUES ('topic','generic','idle','bot',?,'pst_v1_topic')").bind(&reference).execute(&app.db).await.unwrap();
    sqlx::query("UPDATE bot_topics SET session_ref=? WHERE id=?")
        .bind(reference)
        .bind(&open)
        .execute(&app.db)
        .await
        .unwrap();
    let call = |path: &str, token: &str, input: Value| {
        let request = Request::post(path)
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .body(Body::from(
                json!({"session_id":"topic","input":input}).to_string(),
            ))
            .unwrap();
        router.clone().oneshot(request)
    };
    let input = json!({"message":"Topic reply","related_to":["second"]});
    assert_eq!(
        call("/local/bot/send-to-user", "pst_v1_s", input.clone())
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let (status, body) = json_response(
        call(
            "/local/bot/description",
            "pst_v1_topic",
            json!({"description":"changed"}),
        )
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "forbidden");
    assert_eq!(
        body["error"]["message"],
        "Session is not authorized for this Bot operation"
    );
    assert_eq!(
        call(
            "/local/bot/send-to-user",
            "pst_v1_topic",
            json!({"message":"resolve elsewhere","resolve_todos":["context"]})
        )
        .await
        .unwrap()
        .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            "/local/bot/send-to-user",
            "pst_v1_topic",
            json!({"message":"link elsewhere","related_to":["root"]})
        )
        .await
        .unwrap()
        .status(),
        StatusCode::FORBIDDEN
    );
    let (status, body) = json_response(
        call("/local/bot/send-to-user", "pst_v1_topic", input)
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let scoped = body["data"]["message_id"].as_str().unwrap();
    assert_eq!(
        ids(&query(&router, &format!("{TOPICS}/{open}/messages"), &[]).await),
        ["second", scoped]
    );
    assert_eq!(
        ids(&query(&router, &format!("{archived_path}/messages"), &[]).await),
        ["context", "root"]
    );
    assert!(!ids(&page(&app, &[]).await).contains(&scoped));
}

#[tokio::test]
async fn topic_activity_snapshots_and_stream_follow_only_the_bound_session() {
    use pontia_core::domain::{EventSource, EventType, ReportedEvent};
    let (app, router, first, second) = topics_with_context().await;
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    next_update(&mut live).await;
    let reference = BotRole::new_topic_session_reference("a", &first);
    sqlx::query(
        "INSERT INTO sessions(session_id,client_type,state,application_id,application_ref)
        VALUES ('worker','generic','idle','bot',?)",
    )
    .bind(&reference)
    .execute(&app.db)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE bot_topics SET session_ref=?,awaiting_reply=1,awaiting_reply_after=0 WHERE id=?",
    )
    .bind(reference)
    .bind(&first)
    .execute(&app.db)
    .await
    .unwrap();
    let events = app.state.control().event_ingest_service();
    for (kind, event, turn) in [
        ("processing", EventType::TurnStarted, Some("task".into())),
        ("idle", EventType::TurnCompleted, Some("task".into())),
        ("idle", EventType::SessionExited, None),
    ] {
        events
            .ingest_reported_event(ReportedEvent::new(
                event.to_string(),
                "worker".into(),
                turn,
                EventSource::AgentAdapter,
                "generic".into(),
                event,
                json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(
            next_update(&mut live).await,
            json!({"type":"topic_activity","topic_id":first,"work_status":{"kind":kind}})
        );
        let list = query(&router, TOPICS, &[]).await;
        let topics = list["topics"].as_array().unwrap();
        for (id, expected) in [(&first, kind), (&second, "idle")] {
            let topic = topics.iter().find(|t| t["id"] == id.as_str()).unwrap();
            assert_eq!(topic["work_status"]["kind"], expected);
        }
        let detail = query(&router, &format!("{TOPICS}/{first}/messages"), &[]).await;
        assert_eq!(detail["topic"]["work_status"]["kind"], kind);
        assert_eq!(page(&app, &[]).await["status"]["kind"], "idle");
    }
    let (status, _) = write_json(
        &router,
        "PATCH",
        &format!("{TOPICS}/{first}"),
        json!({"status":"archived"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        next_update(&mut live).await,
        json!({"type":"topic_changed","topic_id":first})
    );
    assert_eq!(
        next_update(&mut live).await,
        json!({"type":"topic_activity","topic_id":first,"work_status":{"kind":"idle"}})
    );
}

async fn bind_topic_session(app: &TestApp, topic: &str, session: &str) {
    let reference = BotRole::new_topic_session_reference("a", topic);
    sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES (?,'generic','idle','bot',?)")
        .bind(session).bind(&reference).execute(&app.db).await.unwrap();
    sqlx::query("UPDATE bot_topics SET session_ref=? WHERE id=?")
        .bind(reference)
        .bind(topic)
        .execute(&app.db)
        .await
        .unwrap();
}

async fn assert_topic_snapshots(router: &Router, topic: &str, sibling: &str, expected: Value) {
    let list = query(router, TOPICS, &[]).await;
    for (id, status) in [(topic, &expected), (sibling, &json!({"kind":"idle"}))] {
        let entry = list["topics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == id)
            .unwrap();
        assert_eq!(&entry["work_status"], status);
    }
    let detail = query(router, &format!("{TOPICS}/{topic}/messages"), &[]).await;
    assert_eq!(detail["topic"]["work_status"], expected);
}

#[tokio::test]
async fn helper_turns_update_only_the_initiating_topic() {
    use pontia_core::domain::{EventSource, EventType, ReportedEvent};
    let (app, router, topic, sibling) = topics_with_context().await;
    bind_topic_session(&app, &topic, "owner").await;
    bind_topic_session(&app, &sibling, "sibling").await;
    sqlx::query(
        "INSERT INTO sessions(session_id,client_type,state,title) VALUES
        ('helper','generic','idle','Review patch'), ('lookup','generic','busy','Search history')",
    )
    .execute(&app.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO bot_helpers(reference,bot_id,session_id,initiator_topic_id) VALUES
        ('helper:a:1','a','helper',?1), ('retrieval:a:2','a','lookup',?1)",
    )
    .bind(&topic)
    .execute(&app.db)
    .await
    .unwrap();
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    next_update(&mut live).await;
    for (event, status) in [
        (
            EventType::TurnStarted,
            json!({"kind":"working","title":"Review patch"}),
        ),
        (EventType::TurnCompleted, json!({"kind":"idle"})),
    ] {
        app.state
            .control()
            .event_ingest_service()
            .ingest_reported_event(ReportedEvent::new(
                event.to_string(),
                "helper".into(),
                Some("task".into()),
                EventSource::AgentAdapter,
                "generic".into(),
                event,
                json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(
            next_update(&mut live).await,
            json!({"type":"topic_activity","topic_id":topic,"work_status":status})
        );
        assert_topic_snapshots(&router, &topic, &sibling, status).await;
        assert_eq!(page(&app, &[]).await["status"]["kind"], "idle");
    }
}

#[tokio::test]
async fn workflow_lifecycle_updates_only_its_target_topic() {
    use pontia_workflow::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord};
    let (app, _, topic, sibling) = topics_with_context().await;
    bind_topic_session(&app, &topic, "owner").await;
    bind_topic_session(&app, &sibling, "sibling").await;
    let conversations = crate::common::http::conversations(&app.state).with_workflows(
        pontia_workflow::WorkflowQueryService::new(app.workflows.clone()),
    );
    let router = pontia_http::bot_router(pontia_http::BotState::new(
        app.state.clone(),
        conversations.clone(),
    ));
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    next_update(&mut live).await;
    app.workflows
        .clone()
        .with_application_target(pontia_bot::conversation::workflow_delivery_target)
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("owner".into()),
                workflow_id: "wf".into(),
                title: "Deployment".into(),
                cwd: "/work".into(),
                state: "pending".into(),
            },
            vec![CreateWorkflowNodeRecord {
                node_id: "node".into(),
                workflow_id: "wf".into(),
                node_key: "review".into(),
                depends_on: vec![],
                step_index: 0,
                phase: "Build".into(),
                title: "Review changes".into(),
                instructions: "Review".into(),
                execution_profile_id: None,
            }],
        )
        .await
        .unwrap();
    let idle = json!({"kind":"idle"});
    assert_eq!(
        next_update(&mut live).await,
        json!({"type":"topic_activity","topic_id":topic,"work_status":idle})
    );
    app.workflows.start_workflow("wf").await.unwrap();
    let working = json!({"kind":"working","title":"Review changes"});
    assert_eq!(
        next_update(&mut live).await,
        json!({"type":"topic_activity","topic_id":topic,"work_status":working})
    );
    drop(live);
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    assert_eq!(next_update(&mut live).await, json!({"type":"reset"}));
    assert_topic_snapshots(&router, &topic, &sibling, working).await;
    assert_eq!(
        conversations.chat("a").await.unwrap().status,
        pontia_bot::conversation::WorkStatus::Idle
    );
    app.workflows
        .fail_unfinished_workflow_node(
            "wf",
            "node",
            &pontia_core::domain::FailureInfo::from_message("Launch failed"),
        )
        .await
        .unwrap();
    assert_eq!(
        next_update(&mut live).await,
        json!({"type":"topic_activity","topic_id":topic,"work_status":idle})
    );
    assert_topic_snapshots(&router, &topic, &sibling, idle).await;
}

#[tokio::test]
async fn local_acknowledgement_requires_the_bound_topic_token_and_preserves_main_inputs() {
    let (app, router, topic, _) = topics_with_context().await;
    bind_topic_session(&app, &topic, "topic-session").await;
    sqlx::raw_sql(
        "UPDATE sessions SET session_token='pst_v1_topic' WHERE session_id='topic-session';
        UPDATE bot_messages SET no_reply=1 WHERE id IN ('root','outside');",
    )
    .execute(&app.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO bot_topic_messages(topic_id,message_id,membership,message_timeline_ms)
        SELECT ?,id,'reply',timeline_ms FROM bot_messages WHERE id='outside'",
    )
    .bind(&topic)
    .execute(&app.db)
    .await
    .unwrap();
    let flags = || {
        sqlx::query_scalar::<_, bool>(
            "SELECT no_reply FROM bot_messages WHERE id IN ('outside','root') ORDER BY id",
        )
        .fetch_all(&app.db)
    };
    for (session, status) in [
        ("other", StatusCode::FORBIDDEN),
        ("topic-session", StatusCode::OK),
    ] {
        let request = Request::post("/local/bot/acknowledge-reply")
            .header("Authorization", "Bearer pst_v1_topic")
            .header("Content-Type", "application/json")
            .body(Body::from(json!({"session_id":session}).to_string()))
            .unwrap();
        assert_eq!(
            router.clone().oneshot(request).await.unwrap().status(),
            status
        );
        assert_eq!(flags().await.unwrap(), [status != StatusCode::OK, true]);
    }
}

#[tokio::test]
async fn reload_requires_a_topic_owned_by_the_bot() {
    let app = fixture().await;
    sqlx::query("INSERT INTO bot_topics(id,bot_id,title) VALUES ('review','a','Review')")
        .execute(&app.db)
        .await
        .unwrap();
    let router = crate::common::http::router(app.state.clone());
    let path = format!("{TOPICS}/review/reload");
    let (status, _) = post(&router, "/api/v1/bots/b/topics/review/reload", Value::Null).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, body) = post(&router, &path, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["topic_id"], "review");
}

#[tokio::test]
async fn bookmarks_are_scoped_ordered_and_broadcast_with_topic_membership() {
    let app = fixture().await;
    for (bot, id, status) in [
        ("a", "older", "normal"),
        ("a", "newer", "normal"),
        ("b", "other", "normal"),
        ("a", "failed", "failed"),
    ] {
        message(&app, bot, id, "2020-01-01T00:00:00Z", status).await;
    }
    let router = crate::common::http::router(app.state.clone());
    let topic = create(&router, "older").await;
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    next_update(&mut live).await;
    let change = |id: &str, method| {
        let path = format!("/api/v1/bots/a/messages/{id}/bookmark");
        let router = &router;
        async move { write_json(router, method, &path, Value::Null).await }
    };
    assert_eq!(change("other", "PUT").await.0, StatusCode::NOT_FOUND);
    assert_eq!(change("failed", "PUT").await.0, StatusCode::CONFLICT);
    let (status, marked) = change("older", "PUT").await;
    assert_eq!(status, StatusCode::OK);
    let item = &marked["data"]["message"];
    assert!(item["bookmarked_at"].is_string());
    assert_eq!(item["topics"][0]["id"], topic);
    assert_eq!(next_update(&mut live).await["message"], *item);
    assert_eq!(change("older", "PUT").await.1, marked);
    sqlx::query("UPDATE bot_messages SET bookmarked_at='2020-01-01T00:00:00Z' WHERE id IN ('older','other')").execute(&app.db).await.unwrap();
    assert_eq!(change("newer", "PUT").await.0, StatusCode::OK);
    let items = query(&router, "/api/v1/bots/a/bookmarks", &[]).await;
    assert_eq!(
        items
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["newer", "older"]
    );
    assert_eq!(change("newer", "DELETE").await.0, StatusCode::OK);
    assert_eq!(
        query(&router, "/api/v1/bots/a/bookmarks", &[])
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn topic_trigger_event_survives_deletion_and_refreshes_its_target() {
    let (app, _, sibling, topic) = topics_with_context().await;
    let service = pontia_trigger::TriggerService::new(app.state.control().clone());
    let router = pontia_http::bot_router(pontia_http::BotState::new(
        app.state.clone(),
        crate::common::http::conversations(&app.state),
    ))
    .layer(axum::Extension(service.clone()));
    let mut live = get_body(&router, "/api/v1/bots/a/stream?timeline=true").await;
    assert_eq!(next_update(&mut live).await, json!({"type":"reset"}));
    sqlx::query("INSERT INTO triggers(trigger_id,name,source_kind,source_config,target_kind,target_application_id,target_id)
        VALUES('t','News','rss','{}','application','bot_topic',?)").bind(format!("a:{topic}")).execute(&app.db).await.unwrap();
    sqlx::query("INSERT INTO trigger_events(event_id,trigger_id,trigger_name,source_kind,event_kind,summary,action_kind,target_kind,target_application_id,target_id,delivery_status,occurred_at)
        VALUES('tevt','t','News','rss','fired','Update','notify','application','bot_topic',?,'permanent_failure','2099-01-01T00:00:00Z')")
        .bind(format!("a:{topic}")).execute(&app.db).await.unwrap();
    service.delete("t").await.unwrap();
    assert_eq!(
        next_update(&mut live).await,
        json!({"type":"topic_changed","topic_id":topic})
    );
    let path = format!("{TOPICS}/{topic}/messages");
    let latest = query(&router, &path, &[("limit", "1")]).await;
    assert_eq!(ids(&latest), ["tevt"]);
    assert_eq!(latest["entries"][0]["trigger_id"], Value::Null);
    assert_eq!(latest["entries"][0]["trigger_name"], "News");
    let earlier = query(
        &router,
        &path,
        &[
            ("before", latest["next_before"].as_str().unwrap()),
            ("limit", "1"),
        ],
    )
    .await;
    assert_eq!(ids(&earlier), ["root"]);
    assert_eq!(
        ids(&query(&router, &path, &[("around", "tevt"), ("limit", "2")]).await),
        ["root", "tevt"]
    );
    assert_eq!(
        get_router_json(router, &format!("{TOPICS}/{sibling}/messages?around=tevt"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}
