use super::{common::test_app::TestApp, support::http::get_json};
use axum::http::StatusCode;
use pontia_bot::identity::BotRole;
use serde_json::{Value, json};

async fn fixture() -> TestApp {
    let app = TestApp::new().await;
    sqlx::query(
        "INSERT INTO bots(bot_id,name,client_type,client_key,model)
        VALUES ('a','A','missing','test','model'), ('b','B','missing','test','model')",
    )
    .execute(&app.db)
    .await
    .unwrap();
    for (bot, id, kind, time, content) in [
        (
            "a",
            "m1",
            "user_input",
            "2026-11-20T00:00:01Z",
            "部署失败了，帮我看看",
        ),
        (
            "a",
            "m2",
            "bot_reply",
            "2026-11-20T00:00:02Z",
            "部署日志显示磁盘已满",
        ),
        (
            "a",
            "m3",
            "user_input",
            "2026-11-20T00:00:03Z",
            "进度 100% 完成",
        ),
        (
            "a",
            "m4",
            "user_input",
            "2026-11-20T00:00:04Z",
            "100 percent",
        ),
        (
            "a",
            "m5",
            "bot_reply",
            "2026-11-20T00:00:05Z",
            "file_name and filename",
        ),
        (
            "a",
            "m6",
            "bot_reply",
            "2026-11-20T00:00:06Z",
            r"path C:\temp and Ctemp",
        ),
        (
            "a",
            "m7",
            "user_input",
            "2026-11-20T00:00:07Z",
            "Deploy again",
        ),
        (
            "a",
            "t1",
            "user_input",
            "2026-11-20T00:00:09.000Z",
            "tied 平局",
        ),
        ("a", "t3", "bot_reply", "2026-11-20T00:00:09Z", "tied 平局"),
        (
            "a",
            "t2",
            "user_input",
            "2026-11-20T08:00:09+08:00",
            "tied 平局",
        ),
        (
            "b",
            "other",
            "user_input",
            "2026-11-20T00:00:08Z",
            "部署 elsewhere",
        ),
    ] {
        sqlx::query(
            "INSERT INTO bot_messages(bot_id,id,kind,created_at,content) VALUES (?,?,?,?,?)",
        )
        .bind(bot)
        .bind(id)
        .bind(kind)
        .bind(time)
        .bind(content)
        .execute(&app.db)
        .await
        .unwrap();
    }
    app
}

async fn search(app: &TestApp, bot: &str, query: &[(&str, &str)]) -> (StatusCode, Value) {
    let mut url = reqwest::Url::parse(&format!(
        "http://localhost/api/v1/bots/{bot}/messages/search"
    ))
    .unwrap();
    url.query_pairs_mut().extend_pairs(query.iter().copied());
    get_json(app.state.clone(), &url.as_str()["http://localhost".len()..]).await
}

async fn ids(app: &TestApp, query: &[(&str, &str)]) -> (Vec<String>, Value) {
    let (status, body) = search(app, "a", query).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let data = body["data"].clone();
    let ids = data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|message| message["id"].as_str().unwrap().to_owned())
        .collect();
    (ids, data["next_before"].clone())
}

#[tokio::test]
async fn matches_chinese_substrings_in_one_bot_newest_first() {
    let app = fixture().await;
    let (found, next) = ids(&app, &[("q", "部署")]).await;
    assert_eq!(found, ["m2", "m1"]);
    let (status, other) = search(&app, "b", &[("q", "部署")]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(other["data"]["messages"].as_array().unwrap().len(), 1);
    assert_eq!(other["data"]["messages"][0]["id"], "other");
    assert!(next.is_null());
    let (status, body) = search(&app, "a", &[("q", "部署")]).await;
    assert_eq!(status, StatusCode::OK);
    let message = &body["data"]["messages"][0];
    assert_eq!(message["kind"], "bot_reply");
    assert_eq!(message["created_at"], "2026-11-20T00:00:02Z");
    assert_eq!(ids(&app, &[("q", "磁盘已满")]).await.0, ["m2"]);
    assert_eq!(ids(&app, &[("q", "deploy")]).await.0, ["m7"]);
}

#[tokio::test]
async fn matches_separated_terms_and_keeps_fts_and_substring_pages_distinct() {
    let app = fixture().await;
    assert_eq!(ids(&app, &[("q", "磁盘 部署")]).await.0, ["m2"]);
    assert_eq!(ids(&app, &[("q", "filename file")]).await.0, ["m5"]);
    assert_eq!(ids(&app, &[("q", "署")]).await.0, ["m2", "m1"]);
    assert_eq!(ids(&app, &[("q", "emp")]).await.0, ["m6"]);
    let (first, next) = ids(&app, &[("q", "ie"), ("limit", "1")]).await;
    assert_eq!(first, ["t3"]);
    assert_eq!(next, "t3");
    assert_eq!(
        ids(&app, &[("q", "ie"), ("before", "t3")]).await.0,
        ["t2", "t1"]
    );

    insert(&app, "exact", "bot_reply", "2026-11-21T00:00:00Z", "ie").await;
    assert_eq!(ids(&app, &[("q", "ie")]).await.0, ["exact"]);
    assert!(
        ids(&app, &[("q", "ie"), ("before", "exact")])
            .await
            .0
            .is_empty()
    );
    assert!(ids(&app, &[("q", "部署 elsewhere")]).await.0.is_empty());
}

#[tokio::test]
async fn treats_like_wildcards_and_escape_characters_as_text() {
    let app = fixture().await;
    assert_eq!(ids(&app, &[("q", "100%")]).await.0, ["m3"]);
    assert_eq!(ids(&app, &[("q", "file_name")]).await.0, ["m5"]);
    assert_eq!(ids(&app, &[("q", r"C:\temp")]).await.0, ["m6"]);
    assert_eq!(ids(&app, &[("q", "%")]).await.0, ["m3"]);
    assert!(
        ids(&app, &[("q", "'; DROP TABLE bot_messages; --")])
            .await
            .0
            .is_empty()
    );
}

#[tokio::test]
async fn pages_with_the_last_message_id_through_tied_times() {
    let app = fixture().await;
    let mut seen = Vec::new();
    let (mut page, mut next) = ids(&app, &[("q", "平局"), ("limit", "1")]).await;
    loop {
        seen.extend(page);
        let Some(before) = next.as_str().map(str::to_owned) else {
            break;
        };
        (page, next) = ids(&app, &[("q", "平局"), ("limit", "1"), ("before", &before)]).await;
    }
    assert_eq!(seen, ["t3", "t2", "t1"]);
    assert_eq!(ids(&app, &[("q", "平局"), ("limit", "2")]).await.1, "t2");
}

#[tokio::test]
async fn folds_case_for_ascii_letters_only() {
    let app = fixture().await;
    sqlx::query(
        "INSERT INTO bot_messages(bot_id,id,kind,content) VALUES ('a','cafe','bot_reply','CAFÉ')",
    )
    .execute(&app.db)
    .await
    .unwrap();
    assert_eq!(ids(&app, &[("q", "cafÉ")]).await.0, ["cafe"]);
    assert!(ids(&app, &[("q", "café")]).await.0.is_empty());
}

#[tokio::test]
async fn rejects_invalid_requests() {
    let app = fixture().await;
    for query in [
        vec![("q", "  ")],
        vec![("q", "部署"), ("limit", "0")],
        vec![("q", "部署"), ("limit", "101")],
        vec![("q", "部署"), ("before", "other")],
    ] {
        let (status, body) = search(&app, "a", &query).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query:?}: {body}");
    }
    let long = "字".repeat(201);
    assert_eq!(
        search(&app, "a", &[("q", &long)]).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(search(&app, "a", &[]).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        search(&app, "missing", &[("q", "部署")]).await.0,
        StatusCode::NOT_FOUND
    );
}

async fn chat_tool(
    app: &TestApp,
    tool: &str,
    session: &str,
    credential: &str,
    input: Value,
) -> (StatusCode, Value) {
    use super::support::http::json_response;
    use axum::{
        body::Body,
        http::{Request, header},
    };
    use tower::ServiceExt;

    let response = crate::common::http::router(app.state.clone())
        .oneshot(
            Request::post(format!("/local/bot/{tool}"))
                .header(header::CONTENT_TYPE, "application/json")
                .header("authorization", format!("Bearer pst_v1_{credential}"))
                .body(Body::from(
                    if tool == "memory" {
                        json!({"session_id":session,"command":input})
                    } else {
                        json!({"session_id":session,"input":input})
                    }
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    json_response(response).await
}

async fn retrieval_fixture() -> TestApp {
    let app = fixture().await;
    sqlx::query(r#"INSERT INTO sessions(session_id,client_type,state,application_id,application_ref)
        VALUES ('reader','generic','idle','bot','retrieval:a:00000000-0000-0000-0000-000000000001'),
               ('other-reader','generic','idle','bot','retrieval:b:00000000-0000-0000-0000-000000000001'),
               ('helper','generic','idle','bot','helper:a:00000000-0000-0000-0000-000000000001');
        INSERT INTO bot_helpers(reference,bot_id,session_id) VALUES
            ('retrieval:a:00000000-0000-0000-0000-000000000001','a','reader'), ('retrieval:b:00000000-0000-0000-0000-000000000001','b','other-reader'), ('helper:a:00000000-0000-0000-0000-000000000001','a','helper');"#)
        .execute(&app.db).await.unwrap();
    for (session, bot) in [("main-a", "a"), ("main-b", "b")] {
        sqlx::query(
            "INSERT INTO sessions(session_id,client_type,state,application_id,application_ref)
             VALUES (?,'generic','idle','bot',?)",
        )
        .bind(session)
        .bind(BotRole::Bot.new_session_reference(bot))
        .execute(&app.db)
        .await
        .unwrap();
        sqlx::query("UPDATE bots SET current_session_id = ? WHERE bot_id = ?")
            .bind(session)
            .bind(bot)
            .execute(&app.db)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE sessions SET session_token='pst_v1_' || session_id")
        .execute(&app.db)
        .await
        .unwrap();
    app
}

#[tokio::test]
async fn only_the_current_main_bot_can_create_a_bot() {
    let app = retrieval_fixture().await;
    let config = json!({"name":"Planner","client_type":"pi","client_key":"default","model":"test","locale":"zh-CN"});
    for (caller, token) in [
        ("main-a", "helper"),
        ("helper", "helper"),
        ("reader", "reader"),
    ] {
        let (status, body) = chat_tool(&app, "create", caller, token, config.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }
    let (status, body) = chat_tool(&app, "create", "main-a", "main-a", config.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let bot = &body["data"]["bot"];
    assert_eq!(bot["name"], "Planner");
    assert!(bot["bot_id"].is_string());
    sqlx::query("UPDATE bots SET current_session_id=NULL WHERE bot_id='a'")
        .execute(&app.db)
        .await
        .unwrap();
    assert_eq!(
        chat_tool(&app, "create", "main-a", "main-a", config)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn retrieval_searches_all_bots_and_keeps_context_in_the_source_chat() {
    let app = retrieval_fixture().await;
    sqlx::raw_sql(
        "INSERT INTO bot_topics(id,bot_id,root_message_id,title) VALUES ('topic','a','m6','Topic');
         INSERT INTO bot_topic_messages(topic_id,message_id,membership,message_timeline_ms)
         SELECT 'topic',id,CASE id WHEN 'm6' THEN 'root' ELSE 'reply' END,timeline_ms
         FROM bot_messages WHERE id IN ('m6','t1','t2')",
    )
    .execute(&app.db)
    .await
    .unwrap();
    for (session, query, expected) in [
        ("reader", "部署", vec!["other", "m2", "m1"]),
        ("reader", "部署 磁盘", vec!["m2"]),
        ("other-reader", "部署", vec!["other", "m2", "m1"]),
    ] {
        let (status, body) = chat_tool(
            &app,
            "memory",
            session,
            session,
            json!({"action":"search","input":{"query":query,"scope":"chat"}}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(body["data"].get("memory").is_none());
        let ids: Vec<_> = body["data"]["chat"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|message| message["message_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, expected);
    }
    let (status, page) = chat_tool(
        &app,
        "chat-history",
        "reader",
        "reader",
        json!({"action":"search","query":"部署","limit":1}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    let hit = &page["data"]["messages"][0];
    assert_eq!(hit["bot_id"], "b");
    assert_eq!(hit["bot_name"], "B");
    assert_eq!(page["data"]["next_before"], "other");
    let (status, context) = chat_tool(
        &app,
        "chat-history",
        "reader",
        "reader",
        json!({"action":"context","message_id":hit["message_id"],"radius":3}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{context}");
    let messages = context["data"]["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["bot_id"], "b");
    assert_eq!(messages[0]["id"], "other");
    for (session, credential, input, expected) in [
        (
            "reader",
            "reader",
            json!({"action":"main","bot_id":"a","limit":2}),
            vec!["m7", "t3"],
        ),
        (
            "reader",
            "reader",
            json!({"action":"main","before":"other","limit":1}),
            vec!["m7"],
        ),
        (
            "reader",
            "reader",
            json!({"action":"main","limit":2}),
            vec!["other", "t3"],
        ),
        (
            "reader",
            "reader",
            json!({"action":"main","limit":2,"before":"m7"}),
            vec!["m5", "m6"],
        ),
        (
            "other-reader",
            "other-reader",
            json!({"action":"context","message_id":"t1","radius":2}),
            vec!["m6", "m7", "t1", "t2", "t3"],
        ),
        (
            "reader",
            "reader",
            json!({"action":"context","message_id":"t1","radius":0}),
            vec!["t1"],
        ),
    ] {
        let (status, body) = chat_tool(&app, "chat-history", session, credential, input).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let ids: Vec<_> = body["data"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|message| message["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, expected);
    }
    for (input, status) in [
        (
            json!({"action":"context","bot_id":"a","message_id":"other","radius":1}),
            StatusCode::NOT_FOUND,
        ),
        (
            json!({"action":"main","bot_id":"a","limit":1,"before":"other"}),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({"action":"search","query":"部署","bot_id":"a","before":"other","limit":1}),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({"action":"context","message_id":"t1","radius":51}),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        assert_eq!(
            chat_tool(&app, "chat-history", "reader", "reader", input)
                .await
                .0,
            status
        );
    }
}

#[tokio::test]
async fn chat_reads_require_a_live_retrieval_credential_and_grant_no_write_permission() {
    let app = retrieval_fixture().await;
    let search = json!({"action":"search","input":{"query":"部署","limit":1}});
    for (session, credential) in [
        ("other-reader", "reader"),
        ("helper", "reader"),
        ("helper", "helper"),
    ] {
        assert_eq!(
            chat_tool(
                &app,
                "chat-history",
                session,
                credential,
                json!({"action":"context","message_id":"other","radius":1})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            chat_tool(&app, "memory", session, credential, search.clone())
                .await
                .0,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        chat_tool(
            &app,
            "send-to-user",
            "reader",
            "reader",
            json!({"message":"unauthorized","thread":null})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert!(ids(&app, &[("q", "unauthorized")]).await.0.is_empty());
    sqlx::query("UPDATE sessions SET state='exited' WHERE session_id='reader'")
        .execute(&app.db)
        .await
        .unwrap();
    assert_eq!(
        chat_tool(&app, "memory", "reader", "reader", search)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn memory_search_returns_source_bot_message_identity_sender_time_and_content() {
    let app = retrieval_fixture().await;
    let (status, created) = chat_tool(
        &app,
        "memory",
        "main-a",
        "main-a",
        json!({"action":"create","input":{"kind":"fact","content":"部署记录"}}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let search = json!({"action":"search","input":{"query":"部署","limit":10}});
    let (status, body) = chat_tool(&app, "memory", "main-a", "main-a", search).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"]["memory"]["results"][0]["memory"]["id"],
        created["data"]["memory"]["id"]
    );
    for scope in ["all", "memory", "chat"] {
        let (status, scoped) = chat_tool(
            &app,
            "memory",
            "main-a",
            "main-a",
            json!({"action":"search","input":{"query":"部署","scope":scope}}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{scoped}");
        let data = &scoped["data"];
        assert_eq!(data.get("memory").is_some(), scope != "chat");
        assert_eq!(data.get("chat").is_some(), scope != "memory");
        if scope != "chat" {
            assert_eq!(
                data["memory"]["results"][0]["memory"]["id"],
                created["data"]["memory"]["id"]
            );
        }
        if scope != "memory" {
            assert_eq!(data["chat"], body["data"]["chat"]);
        }
    }
    for input in [
        json!({"query":"部署","bot_id":"a","before":"other"}),
        json!({"query":"部署","scope":"unknown"}),
    ] {
        assert_eq!(
            chat_tool(
                &app,
                "memory",
                "main-a",
                "main-a",
                json!({"action":"search","input":input})
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
    }
    let messages = body["data"]["chat"]["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0]["message_id"], "other");
    assert_eq!(messages[0]["bot_id"], "b");
    assert_eq!(messages[0]["bot_name"], "B");
    assert_eq!(messages[1]["bot_id"], "a");
    assert_eq!(messages[1]["bot_name"], "A");
    assert_eq!(messages[1]["message_id"], "m2");
    assert_eq!(messages[1]["sender"], "bot");
    assert_eq!(messages[1]["created_at"], "2026-11-20T00:00:02Z");
    assert_eq!(messages[1]["content"], "部署日志显示磁盘已满");
}

#[tokio::test]
async fn filtered_chat_search_pages_and_filters_attachments() {
    let app = retrieval_fixture().await;
    insert(
        &app,
        "file-a",
        "bot_reply",
        "2026-11-20T00:00:10Z",
        "See [release notes](/reports/release.md)",
    )
    .await;

    let first = json!({"action":"search","input":{"bot_id":"a","query":"部署","limit":1}});
    let (_, body) = chat_tool(&app, "memory", "main-a", "main-a", first).await;
    assert_eq!(body["data"]["chat"]["messages"][0]["message_id"], "m2");
    assert_eq!(body["data"]["chat"]["next_before"], "m2");

    let second =
        json!({"action":"search","input":{"bot_id":"a","query":"部署","before":"m2","limit":1}});
    let (_, body) = chat_tool(&app, "memory", "main-a", "main-a", second).await;
    assert_eq!(body["data"]["chat"]["messages"][0]["message_id"], "m1");
    assert!(body["data"]["chat"]["next_before"].is_null());

    let files = json!({"action":"search","input":{"query":"release","type":"file","limit":10}});
    let (_, body) = chat_tool(&app, "memory", "main-a", "main-a", files).await;
    assert_eq!(
        body["data"]["chat"]["messages"].as_array().unwrap().len(),
        1
    );
    assert_eq!(body["data"]["chat"]["messages"][0]["message_id"], "file-a");
    assert_eq!(
        body["data"]["chat"]["messages"][0]["attachments"][0]["name"],
        "release.md"
    );
}

#[tokio::test]
async fn memory_search_filters_by_target_bot_and_rejects_foreign_credentials() {
    let app = retrieval_fixture().await;

    let (_, body) = chat_tool(
        &app,
        "memory",
        "main-a",
        "main-a",
        json!({"action":"search","input":{"bot_id":"b","query":"部署","limit":10}}),
    )
    .await;
    let ids: Vec<_> = body["data"]["chat"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|message| message["message_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["other"]);

    assert_eq!(
        chat_tool(
            &app,
            "memory",
            "main-a",
            "main-b",
            json!({"action":"search","input":{"query":"部署","limit":10}}),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}

async fn insert(app: &TestApp, id: &str, kind: &str, time: &str, content: &str) {
    sqlx::query("INSERT INTO bot_messages(bot_id,id,kind,created_at,content) VALUES ('a',?,?,?,?)")
        .bind(id)
        .bind(kind)
        .bind(time)
        .bind(content)
        .execute(&app.db)
        .await
        .unwrap();
}

async fn file_fixture() -> TestApp {
    let app = fixture().await;
    let uploads = "<user_uploads note=\"Temporary files; copy any you need into the workspace.\">";
    for (id, kind, time, content) in [
        (
            "u1",
            "user_input",
            "2026-11-21T00:00:01Z",
            format!(
                "{uploads}\n<user_upload path=\"/up/1/R&amp;D.pdf\">R&amp;D.pdf</user_upload>\n\
                 <user_upload path=\"/up/2/screen.PNG\">screen.PNG</user_upload>\n</user_uploads>\n\
                 <user_secrets note=\"Secret files.\">\n<user_secret path=\"/s/key.png\">k***</user_secret>\n</user_secrets>\nsee these"
            ),
        ),
        (
            "r1",
            "bot_reply",
            "2026-11-21T00:00:02Z",
            "Report: [report](/out/report.md#L2) ![chart](/out/chart.webp) `[x](/out/inline.md)`\n\
             ```attachments\n/out/chart.webp\n/out/data.csv\n```"
                .to_owned(),
        ),
        (
            "r2",
            "bot_reply",
            "2026-11-21T00:00:03Z",
            "See [docs](https://example.com/a.png) and [rel](docs/b.md)\n```text\n[code](/in/code.png)\n```".to_owned(),
        ),
    ] {
        insert(&app, id, kind, time, &content).await;
    }
    app
}

async fn hits(
    app: &TestApp,
    query: &[(&str, &str)],
) -> Vec<(String, Vec<(String, String, String, String)>)> {
    let (status, body) = search(app, "a", query).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["data"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|message| {
            let files = message["attachments"]
                .as_array()
                .unwrap()
                .iter()
                .map(|file| {
                    let text = |key: &str| file[key].as_str().unwrap().to_owned();
                    (
                        text("source"),
                        text("media_kind"),
                        text("path"),
                        text("name"),
                    )
                })
                .collect();
            (message["id"].as_str().unwrap().to_owned(), files)
        })
        .collect()
}

fn hit(
    id: &str,
    files: &[(&str, &str, &str, &str)],
) -> (String, Vec<(String, String, String, String)>) {
    (
        id.to_owned(),
        files
            .iter()
            .map(|&(source, kind, path, name)| {
                (source.into(), kind.into(), path.into(), name.into())
            })
            .collect(),
    )
}

#[tokio::test]
async fn file_and_image_searches_list_separate_attachments_without_a_query() {
    let app = file_fixture().await;
    let files = vec![
        hit(
            "r1",
            &[
                ("attachment_block", "file", "/out/data.csv", "data.csv"),
                ("markdown_link", "file", "/out/report.md", "report.md"),
            ],
        ),
        hit("u1", &[("user_upload", "file", "/up/1/R&D.pdf", "R&D.pdf")]),
    ];
    assert_eq!(hits(&app, &[("type", "file")]).await, files);
    assert_eq!(hits(&app, &[("type", "file"), ("q", " ")]).await, files);
    assert_eq!(
        hits(&app, &[("type", "image")]).await,
        [
            hit(
                "r1",
                &[("attachment_block", "image", "/out/chart.webp", "chart.webp")]
            ),
            hit(
                "u1",
                &[("user_upload", "image", "/up/2/screen.PNG", "screen.PNG")]
            ),
        ]
    );
    let (status, body) = search(&app, "a", &[("q", "report")]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["messages"][0]["id"], "r1");
    assert!(body["data"]["messages"][0].get("attachments").is_none());
}

#[tokio::test]
async fn file_searches_match_decoded_names_and_paths() {
    let app = file_fixture().await;
    assert_eq!(
        hits(&app, &[("type", "file"), ("q", "r&d")]).await,
        [hit(
            "u1",
            &[("user_upload", "file", "/up/1/R&D.pdf", "R&D.pdf")]
        )]
    );
    assert_eq!(
        hits(&app, &[("type", "image"), ("q", "/OUT/")]).await,
        [hit(
            "r1",
            &[("attachment_block", "image", "/out/chart.webp", "chart.webp")]
        )]
    );
    assert_eq!(
        hits(&app, &[("type", "file"), ("q", "ut/rep")]).await,
        [hit(
            "r1",
            &[("markdown_link", "file", "/out/report.md", "report.md")]
        )]
    );
    insert(
        &app,
        "encoded",
        "bot_reply",
        "2026-11-22T00:00:00Z",
        "[link](/out/my%20report.md)",
    )
    .await;
    assert_eq!(
        hits(&app, &[("type", "file"), ("q", "report")]).await,
        [
            hit(
                "encoded",
                &[("markdown_link", "file", "/out/my report.md", "my report.md")]
            ),
            hit(
                "r1",
                &[("markdown_link", "file", "/out/report.md", "report.md")]
            ),
        ]
    );
    // Message text and secrets are not file names.
    for (kind, q) in [
        ("file", "see these"),
        ("image", "key"),
        ("file", "inline"),
        ("image", "code"),
    ] {
        assert!(
            hits(&app, &[("type", kind), ("q", q)]).await.is_empty(),
            "{kind} {q}"
        );
    }
    assert_eq!(
        search(&app, "a", &[("type", "video")]).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn file_searches_page_past_candidates_without_matches() {
    let app = file_fixture().await;
    for index in 0..250 {
        insert(
            &app,
            &format!("img{index:03}"),
            "bot_reply",
            &format!("2026-11-22T00:{:02}:{:02}Z", index / 60, index % 60),
            &format!("![shot](/out/{index}.png)"),
        )
        .await;
    }
    let (status, body) = search(&app, "a", &[("type", "file"), ("limit", "1")]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["messages"][0]["id"], "r1");
    assert_eq!(body["data"]["next_before"], "r1");
    let (_, body) = search(
        &app,
        "a",
        &[("type", "file"), ("limit", "1"), ("before", "r1")],
    )
    .await;
    assert_eq!(body["data"]["messages"][0]["id"], "u1");
    assert!(body["data"]["next_before"].is_null());
    let (_, body) = search(&app, "a", &[("type", "image"), ("limit", "100")]).await;
    assert_eq!(body["data"]["messages"].as_array().unwrap().len(), 100);
    assert_eq!(body["data"]["next_before"], "img150");
}

async fn topic_tools_fixture() -> TestApp {
    let app = retrieval_fixture().await;
    let reference = BotRole::new_topic_session_reference("a", "live");
    sqlx::raw_sql("INSERT INTO bot_topics(id,bot_id,root_message_id,title) VALUES ('live','a','m6','Live'),('cold','a','m7','Cold');
        INSERT INTO bot_topics(id,bot_id,root_message_id,title,status) VALUES ('archived','a','m1','Archived','archived'),('foreign','b','other','Foreign','open');
        INSERT INTO bot_todos(message_id,state,opened_by) VALUES ('m7','open','user');
        INSERT INTO bot_topic_messages(topic_id,message_id,membership,message_timeline_ms) SELECT 'cold',id,'root',timeline_ms FROM bot_messages WHERE id='m7'")
        .execute(&app.db).await.unwrap();
    sqlx::query("UPDATE bot_topics SET session_ref=? WHERE id='live'")
        .bind(&reference)
        .execute(&app.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref,session_token) VALUES ('topic','generic','idle','bot',?,'pst_v1_topic')")
        .bind(reference).execute(&app.db).await.unwrap();
    app
}

#[tokio::test]
async fn topic_tools_require_matching_token_role_and_current_reference() {
    let app = topic_tools_fixture().await;
    for (endpoint, input) in [
        ("topic/set-summary", json!({"summary":"Ready"})),
        (
            "send-to-user",
            json!({"message":"Reply","thread":null, "topic_summary":"Ready"}),
        ),
    ] {
        for (caller, token) in [
            ("main-a", "main-a"),
            ("reader", "reader"),
            ("helper", "helper"),
            ("topic", "main-a"),
        ] {
            let (status, body) = chat_tool(&app, endpoint, caller, token, input.clone()).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        }
        let mut cross_topic = input.clone();
        cross_topic["topic_id"] = json!("cold");
        assert!(
            !chat_tool(&app, endpoint, "topic", "topic", cross_topic)
                .await
                .0
                .is_success()
        );
        for invalid in [" ".into(), "界".repeat(501)] {
            let mut invalid_input = input.clone();
            invalid_input[if endpoint == "send-to-user" {
                "topic_summary"
            } else {
                "summary"
            }] = json!(invalid);
            assert!(
                !chat_tool(&app, endpoint, "topic", "topic", invalid_input)
                    .await
                    .0
                    .is_success()
            );
        }
    }
    let (status, body) = chat_tool(
        &app,
        "topic/set-summary",
        "topic",
        "topic",
        json!({"summary":"界".repeat(500)}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = chat_tool(
        &app,
        "send-to-user",
        "topic",
        "topic",
        json!({"message":"Reply","thread":null,"topic_summary":"Ready"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let failed = chat_tool(
        &app,
        "send-to-user",
        "topic",
        "topic",
        json!({"message":"Reply","thread":null,"topic_summary":"Must roll back","resolve_todos":["missing"]}),
    )
    .await;
    assert!(!failed.0.is_success());
    let replies: i64 =
        sqlx::query_scalar("SELECT count(*) FROM bot_messages WHERE content='Reply'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert_eq!(replies, 1);
    let read = json!({"action":"topic","topic_id":"cold","limit":10});
    for caller in ["main-a", "topic", "main-b", "reader"] {
        let (status, body) = chat_tool(&app, "chat-history", caller, caller, read.clone()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["data"]["entries"][0]["id"], "m7");
    }
    let (status, body) = chat_tool(&app, "topic/list", "main-a", "main-a", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let topics = body["data"]["topics"].as_array().unwrap();
    assert_eq!(topics.len(), 2);
    let cold = topics.iter().find(|row| row["id"] == "cold").unwrap();
    assert_eq!(cold["latest_snippet"], "Deploy again");
    assert_eq!(cold["title"], "Cold");
    for row in topics {
        for removed in ["status", "work_status", "open_todo_count"] {
            assert!(row.get(removed).is_none());
        }
    }
    assert!(cold["last_activity_at"].is_string());
    assert!(cold["summary"].is_null());
    let live = topics.iter().find(|row| row["id"] == "live").unwrap();
    assert!(live.get("latest_snippet").is_none());
    assert_eq!(live["summary"], "Ready");
    assert!(live["summary_updated_at"].as_str().unwrap().ends_with('Z'));
    let call = |endpoint, input| chat_tool(&app, endpoint, "topic", "topic", input);
    let (status, peers) = call("peer/list", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        peers["data"]["bots"]
            .as_array()
            .unwrap()
            .iter()
            .any(|bot| bot["bot_id"] == "b")
    );
    sqlx::query("INSERT INTO bot_topic_messages(topic_id,message_id,membership,message_timeline_ms) SELECT 'foreign',id,'root',timeline_ms FROM bot_messages WHERE id='other'")
        .execute(&app.db).await.unwrap();
    let (status, page) = call(
        "chat-history",
        json!({"action":"topic","topic_id":"foreign","limit":1}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["data"]["entries"][0]["bot_id"], "b");
    let mut cursor = None;
    let mut discovered = Vec::new();
    loop {
        let (status, page) =
            call("topic/list", json!({"all":true,"before":cursor,"limit":1})).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        let topic = &page["data"]["topics"][0];
        assert_eq!(
            topic["bot_name"],
            if topic["bot_id"] == "a" { "A" } else { "B" }
        );
        discovered.push(topic["id"].as_str().unwrap().to_owned());
        cursor = page["data"]["next_before"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
        assert_eq!(
            call("topic/list", json!({"bot_id":"a","before":cursor}))
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
    }
    discovered.sort();
    assert_eq!(discovered, ["cold", "foreign", "live"]);
    let (status, foreign) = call("topic/list", json!({"bot_id":"b"})).await;
    assert_eq!(status, StatusCode::OK);
    let foreign = foreign["data"]["topics"].as_array().unwrap();
    assert_eq!(foreign.len(), 1);
    assert_eq!(foreign[0]["id"], "foreign");
    assert!(foreign[0].get("latest_snippet").is_none());
    assert_eq!(
        call("topic/list", json!({"bot_id":"b","all":true})).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(
            "chat-history",
            json!({"action":"topic","bot_id":"a","topic_id":"foreign","limit":1})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    for (endpoint, input) in [
        ("topic/list", json!({})),
        ("topic/create", json!({"title":"No"})),
        ("topic/update", json!({"topic_id":"cold","pinned":true})),
    ] {
        for (caller, token) in [
            ("topic", "topic"),
            ("main-a", "topic"),
            ("helper", "helper"),
            ("reader", "reader"),
        ] {
            let (status, body) = chat_tool(&app, endpoint, caller, token, input.clone()).await;
            let expected = if endpoint == "topic/list" && caller == "topic" {
                StatusCode::OK
            } else {
                StatusCode::FORBIDDEN
            };
            assert_eq!(status, expected, "{endpoint} {caller} {body}");
        }
    }
    for (endpoint, caller, token, input, expected) in [
        (
            "topic/send",
            "main-a",
            "topic",
            json!({"topic_id":"cold","message":"x"}),
            StatusCode::FORBIDDEN,
        ),
        (
            "topic/send",
            "topic",
            "topic",
            json!({"topic_id":"live","message":"x"}),
            StatusCode::BAD_REQUEST,
        ),
        (
            "topic/send",
            "reader",
            "reader",
            json!({"to_main":true,"message":"x"}),
            StatusCode::FORBIDDEN,
        ),
        (
            "topic/send",
            "main-a",
            "main-a",
            json!({"to_main":true,"message":"x"}),
            StatusCode::FORBIDDEN,
        ),
        (
            "topic/send",
            "main-b",
            "main-b",
            json!({"topic_id":"missing","message":"x"}),
            StatusCode::NOT_FOUND,
        ),
        (
            "chat-history",
            "topic",
            "main-a",
            read.clone(),
            StatusCode::FORBIDDEN,
        ),
    ] {
        let (status, body) = chat_tool(&app, endpoint, caller, token, input).await;
        assert_eq!(status, expected, "{endpoint} {caller} {body}");
    }
    let cold: Option<String> =
        sqlx::query_scalar("SELECT session_ref FROM bot_topics WHERE id='cold'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert!(cold.is_none());
    sqlx::query("UPDATE bot_topics SET session_ref=NULL WHERE id='live'")
        .execute(&app.db)
        .await
        .unwrap();
    assert_eq!(
        chat_tool(
            &app,
            "topic/set-summary",
            "topic",
            "topic",
            json!({"summary":"stale"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        chat_tool(
            &app,
            "topic/send",
            "topic",
            "topic",
            json!({"to_main":true,"message":"stale"})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn topic_bot_can_only_update_its_own_open_topic() {
    let app = topic_tools_fixture().await;
    let call = |endpoint, input| chat_tool(&app, endpoint, "topic", "topic", input);
    for id in ["foreign", "cold"] {
        let (status, body) = call("topic/update", json!({"topic_id":id,"pinned":true})).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }
    let (status, body) = call(
        "topic/update",
        json!({"topic_id":"live","title":"New title","pinned":true}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["topic"]["title"], "New title");
    assert_eq!(body["data"]["topic"]["pinned"], true);
    let (status, body) = call("topic/update", json!({"topic_id":"live","pinned":false})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["topic"]["pinned"], false);
    let (status, body) = call(
        "topic/update",
        json!({"topic_id":"live","status":"archived"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["topic"]["status"], "archived");
    assert!(body["data"]["topic"]["archived_at"].is_string());
    let detached: bool =
        sqlx::query_scalar("SELECT session_ref IS NULL FROM bot_topics WHERE id='live'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert!(detached);
    let (status, body) = call("topic/update", json!({"topic_id":"live","status":"open"})).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

#[tokio::test]
async fn main_bot_creates_updates_and_pages_its_own_topics() {
    let app = retrieval_fixture().await;
    let call = |endpoint, input| chat_tool(&app, endpoint, "main-a", "main-a", input);
    let mut ids = Vec::new();
    for root in ["m1", "m2"] {
        let (status, body) =
            call("topic/create", json!({"title":root,"root_message_id":root})).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        ids.push(body["data"]["topic"]["id"].as_str().unwrap().to_owned());
    }
    let (status, body) = call(
        "topic/create",
        json!({"title":"Duplicate","root_message_id":"m1"}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "topic_already_exists");
    for input in [
        json!({"topic_id":ids[0]}),
        json!({"topic_id":ids[0],"color":"red","title":"bad"}),
        json!({"topic_id":ids[0],"title":" "}),
    ] {
        assert_eq!(call("topic/update", input).await.0, StatusCode::BAD_REQUEST);
    }
    assert_eq!(
        chat_tool(
            &app,
            "topic/update",
            "main-b",
            "main-b",
            json!({"topic_id":ids[0],"status":"archived"})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (status, body) = call(
        "topic/update",
        json!({"topic_id":ids[0],"title":"Pinned","pinned":true}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, page) = call("topic/list", json!({"limit":1})).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["data"]["topics"][0]["title"], "Pinned");
    let cursor = page["data"]["next_before"].as_str().unwrap();
    let (status, page) = call("topic/list", json!({"limit":1,"before":cursor})).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["data"]["topics"][0]["id"], ids[1]);
    assert!(page["data"]["next_before"].is_null());
    assert_eq!(
        call("topic/list", json!({"filter":"todo","before":cursor}))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    sqlx::query("INSERT INTO bot_todos(message_id,state,opened_by) VALUES ('m1','open','user')")
        .execute(&app.db)
        .await
        .unwrap();
    for id in &ids {
        sqlx::query("INSERT INTO schedules(schedule_id,cron_expr,profile_id,workspace_id,prompt,delivery_target_kind,delivery_target_id,delivery_topic_id,enabled,created_at,updated_at) VALUES (?,'* * * * *','p','w','prompt','bot','a',?,1,'a','a')")
            .bind(id).bind(id).execute(&app.db).await.unwrap();
    }
    for (status, filter) in [("archived", "archived"), ("open", "todo")] {
        let (code, body) = call("topic/update", json!({"topic_id":ids[0],"status":status})).await;
        assert_eq!(code, StatusCode::OK, "{body}");
        assert_eq!(body["data"]["topic"]["status"], status);
        let (code, body) = call("topic/list", json!({"filter":filter})).await;
        assert_eq!(code, StatusCode::OK, "{body}");
        let topics = body["data"]["topics"].as_array().unwrap();
        assert_eq!(topics.len(), 1);
        assert_eq!(topics[0]["id"], ids[0]);
    }
    let enabled: Vec<String> =
        sqlx::query_scalar("SELECT delivery_topic_id FROM schedules WHERE enabled")
            .fetch_all(&app.db)
            .await
            .unwrap();
    assert_eq!(enabled, [ids[1].clone()]);
}
