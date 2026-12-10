use super::{
    common::test_app::TestApp,
    support::http::{TOKEN, get_json, json_response, post_json},
};
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use pontia_bot::identity::BotRole;
use serde_json::{Value, json};
use tower::ServiceExt;

fn configuration() -> Value {
    json!({"name":"  Atlas  ", "client_type":"pi", "client_key":"default", "model":"test"})
}

#[tokio::test]
async fn former_bot_tool_paths_return_not_found() {
    let app = TestApp::new().await;
    let router = crate::common::http::router(app.state.clone());
    for tool in [
        "session-messages",
        "chat-history",
        "memory",
        "user",
        "profile",
        "workspace",
        "description",
        "link-message",
        "todo",
        "send-to-user",
        "dreaming",
        "helper",
    ] {
        let request = Request::post(format!("/api/v1/bot/{tool}"))
            .body(Body::empty())
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{tool}");
    }
}

#[tokio::test]
async fn creating_a_bot_starts_with_an_empty_chat() {
    let app = TestApp::new().await;
    for locale in [None, Some("en"), Some("ja"), Some("zh-CN")] {
        let mut config = configuration();
        config["description"] = json!("　 \t");
        if let Some(locale) = locale {
            config["locale"] = json!(locale);
        }
        let (status, body) = post_json(app.state.clone(), "/api/v1/bots", config).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let bot = &body["data"]["bot"];
        assert_eq!(bot["name"], "Atlas");
        assert!(bot["description"].is_null());
        assert!(bot["current_session_id"].is_null());
        let id = bot["bot_id"].as_str().unwrap();
        let (_, body) = get_json(app.state.clone(), &format!("/api/v1/bots/{id}")).await;
        let chat = &body["data"];
        assert!(chat["messages"].as_array().unwrap().is_empty());
    }
    for (field, value) in [("locale", "fr"), ("language", "en")] {
        let mut config = configuration();
        config[field] = json!(value);
        assert_eq!(
            post_json(app.state.clone(), "/api/v1/bots", config).await.0,
            StatusCode::BAD_REQUEST
        );
    }
}

async fn set_description(
    router: &Router,
    session: &str,
    token: Option<&str>,
    description: &str,
) -> (StatusCode, Value) {
    let mut request =
        Request::post("/local/bot/description").header("Content-Type", "application/json");
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer pst_v1_{token}"));
    }
    let input = json!({"session_id":session, "input":{"description":description}});
    json_response(
        router
            .clone()
            .oneshot(request.body(Body::from(input.to_string())).unwrap())
            .await
            .unwrap(),
    )
    .await
}

#[tokio::test]
async fn only_the_current_bot_can_fill_its_empty_description() {
    let app = TestApp::new().await;
    let router = crate::common::http::router(app.state.clone());
    let long = "文".repeat(2001);
    let mut config = configuration();
    config["description"] = json!(&long);
    // This test assigns its own current Session. Creating a Bot through HTTP
    // would also start a greeting Session in the background.
    let bot = crate::common::http::conversations(&app.state)
        .records()
        .create(serde_json::from_value(config.clone()).unwrap())
        .await
        .unwrap();
    assert_eq!(bot.description.as_deref(), Some(long.as_str()));
    let id = bot.bot_id.as_str();
    for (session, owner) in [
        ("current", BotRole::Bot.new_session_reference(id)),
        ("old", BotRole::Bot.new_session_reference(id)),
        ("helper", BotRole::Helper.new_session_reference(id)),
        ("dream", BotRole::Dreaming.new_session_reference(id)),
    ] {
        sqlx::query("INSERT INTO sessions(session_id, client_type, state, application_id, application_ref, session_token) VALUES (?, 'pi', 'idle', 'bot', ?, ?)")
            .bind(session).bind(owner).bind(format!("pst_v1_{session}"))
            .execute(&app.db).await.unwrap();
    }
    sqlx::query("UPDATE bots SET current_session_id = 'current' WHERE bot_id = ?")
        .bind(id)
        .execute(&app.db)
        .await
        .unwrap();
    for (session, token) in [
        ("current", None),
        ("current", Some("old")),
        ("old", Some("current")),
        ("helper", Some("current")),
        ("dream", Some("current")),
    ] {
        assert_eq!(
            set_description(&router, session, token, "test").await.0,
            if token.is_some() {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::UNAUTHORIZED
            }
        );
    }
    let admin_only = Request::post("/local/bot/description")
        .header("Authorization", format!("Bearer {TOKEN}"))
        .header("Content-Type", "application/json")
        .body(Body::from(
            json!({"session_id":"current","input":{"description":"test"}}).to_string(),
        ))
        .unwrap();
    assert_eq!(
        router.clone().oneshot(admin_only).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    let set = |text| set_description(&router, "current", Some("current"), text);
    let (status, body) = set("test").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "bot_description_already_set");

    for description in [&long[..], " \t　"] {
        config["description"] = json!(description);
        let request = Request::put(format!("/api/v1/bots/{id}"))
            .header("Authorization", format!("Bearer {TOKEN}"))
            .header("Content-Type", "application/json")
            .body(Body::from(config.to_string()))
            .unwrap();
        let (status, body) = json_response(router.clone().oneshot(request).await.unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            body["data"]["bot"]["description"],
            if description.trim().is_empty() {
                Value::Null
            } else {
                json!(description)
            }
        );
    }
    assert_eq!(set("　 ").await.0, StatusCode::BAD_REQUEST);
    assert_eq!(set(&long).await.0, StatusCode::BAD_REQUEST);
    let max = "文".repeat(2000);
    let (one, two) = tokio::join!(set(&max), set(&max));
    let (success, conflict) = if one.0 == StatusCode::OK {
        (one, two)
    } else {
        (two, one)
    };
    assert_eq!(success.0, StatusCode::OK);
    assert_eq!(success.1["data"], json!({"description":max}));
    assert_eq!(conflict.0, StatusCode::CONFLICT);
    assert_eq!(conflict.1["error"]["code"], "bot_description_already_set");
    for legacy in ["", " \t\n"] {
        sqlx::query("UPDATE bots SET description = ? WHERE bot_id = ?")
            .bind(legacy)
            .bind(id)
            .execute(&app.db)
            .await
            .unwrap();
        let (status, body) = set("  New role  ").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"], json!({"description":"New role"}));
    }
}
