use super::*;
use crate::support::http::get_router_json;

const TOPICS: &str = "/api/v1/bots/a/topics";

async fn post(router: &Router, path: &str, input: Value) -> (StatusCode, Value) {
    let request = Request::post(path)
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
        next_update(&mut live).await,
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
    let update = next_update(&mut live).await;
    assert_eq!(update["type"], "message");
    assert_eq!(update["message"]["id"], sent["id"]);
    assert_eq!(update["message"]["topics"], sent["topics"]);

    let timeline = page(&app, &[]).await;
    assert_eq!(ids(&timeline), ["root", sent["id"].as_str().unwrap()]);
    assert_eq!(timeline["topic_count"], 1);
    assert_eq!(timeline["entries"][0]["root_topic"]["id"], id);
    assert_eq!(timeline["entries"][1]["topics"], sent["topics"]);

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
    assert_eq!(topics["total_count"], 2);
    assert_eq!(topics["todo_topic_count"], 1);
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
async fn todo_query_limits_results_to_the_selected_topic() {
    let (_app, router, _, topic) = topics_with_context().await;
    let todos = "/api/v1/bots/a/todos";
    assert_eq!(
        query(&router, todos, &[]).await["open"]
            .as_array()
            .unwrap()
            .len(),
        2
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
