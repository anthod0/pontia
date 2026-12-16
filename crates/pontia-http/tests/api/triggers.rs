use crate::{
    common::test_app::TestApp,
    support::http::{TOKEN, json_response},
};
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use tower::ServiceExt;

const LOCAL: &str = "/local/triggers";
const DASH: &str = "/api/v1/triggers";

async fn call(
    app: &TestApp,
    caller: &str,
    method: &str,
    path: &str,
    body: Value,
    status: StatusCode,
) -> Value {
    let token = match caller {
        "admin" => TOKEN.to_owned(),
        "invalid" => "invalid".into(),
        id => sqlx::query_scalar("SELECT session_token FROM sessions WHERE session_id=?")
            .bind(id)
            .fetch_one(&app.db)
            .await
            .unwrap(),
    };
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let (actual, reply) = json_response(app.router().oneshot(request).await.unwrap()).await;
    assert_eq!(actual, status, "{caller} {method} {path} {reply}");
    reply
}

#[tokio::test]
async fn dashboard_webhook_readiness_requires_auth_and_reports_only_status() {
    let app = TestApp::new().await;
    let path = format!("{DASH}/webhook/readiness");
    call(
        &app,
        "invalid",
        "GET",
        &path,
        Value::Null,
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let reply = call(&app, "admin", "GET", &path, Value::Null, StatusCode::OK).await;
    assert_eq!(
        reply["data"],
        json!({"remote_ready": true, "edge_online": false})
    );
}

fn rule(kind: &str, id: &str) -> Value {
    json!({"name":"Load","source_kind":"system_load","source_config":{"cpu_percent":90},"delivery_target_kind":kind,"delivery_target_id":id})
}

#[tokio::test]
async fn sessions_only_manage_owned_triggers() {
    let app = TestApp::new().await;
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES
 ('main','pi','busy','bot','main:owner:00000000-0000-0000-0000-000000000001'),
 ('helper','pi','busy','bot','helper:owner:00000000-0000-0000-0000-000000000001'),
 ('topic','pi','busy','bot','topic:owner:t:00000000-0000-0000-0000-000000000002'),
 ('solo','pi','idle',NULL,NULL);
 INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id) VALUES ('owner','Owner','pi','default','test','main');
 INSERT INTO bot_topics(id,bot_id,title,session_ref) VALUES ('t','owner','Review','topic:owner:t:00000000-0000-0000-0000-000000000002');").execute(&app.db).await.unwrap();
    let ok = StatusCode::OK;
    let bot = rule("bot", "owner");
    let mut topic = bot.clone();
    topic["delivery_topic_id"] = json!("t");
    let solo = rule("session", "solo");
    let id = call(&app, "main", "POST", LOCAL, bot.clone(), ok).await;
    let path = format!("{LOCAL}/{}", id["data"].as_str().unwrap());
    call(&app, "topic", "POST", LOCAL, topic, ok).await;
    call(&app, "solo", "POST", LOCAL, solo, ok).await;
    for (caller, count) in [("admin", 3), ("main", 2), ("topic", 1), ("solo", 1)] {
        let rows = call(&app, caller, "GET", LOCAL, Value::Null, ok).await;
        assert_eq!(rows["data"].as_array().unwrap().len(), count);
    }
    for caller in ["solo", "topic"] {
        call(
            &app,
            caller,
            "POST",
            LOCAL,
            bot.clone(),
            StatusCode::FORBIDDEN,
        )
        .await;
        call(
            &app,
            caller,
            "GET",
            &format!("{path}/events"),
            Value::Null,
            StatusCode::NOT_FOUND,
        )
        .await;
        call(
            &app,
            caller,
            "DELETE",
            &path,
            Value::Null,
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    for (method, suffix) in [("POST", "/transfer"), ("PATCH", "")] {
        call(
            &app,
            "main",
            method,
            &format!("{path}{suffix}"),
            json!({"delivery_target_kind":"session","delivery_target_id":"solo","enable":true}),
            StatusCode::FORBIDDEN,
        )
        .await;
    }
    call(
        &app,
        "helper",
        "GET",
        LOCAL,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
    call(
        &app,
        "invalid",
        "GET",
        LOCAL,
        Value::Null,
        StatusCode::UNAUTHORIZED,
    )
    .await;
    call(
        &app,
        "main",
        "GET",
        DASH,
        Value::Null,
        StatusCode::FORBIDDEN,
    )
    .await;
}

#[tokio::test]
async fn preview_send_pagination_and_transfer_preserve_event_destinations() {
    let app = TestApp::new().await;
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state,title) VALUES ('s','pi','idle','Target');
 INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('b','Bot','pi','default','test');
 INSERT INTO bot_topics(id,bot_id,title) VALUES ('t','b','Review');").execute(&app.db).await.unwrap();
    let admin = async |method: &str, path: &str, body: Value| {
        call(&app, "admin", method, path, body, StatusCode::OK).await
    };
    let snapshot = admin(
        "GET",
        &format!("{DASH}/system-load/snapshot?disk_path=/"),
        Value::Null,
    )
    .await;
    assert_eq!(snapshot["data"]["disk"]["path"], "/");
    let mut r = rule("bot", "b");
    r["delivery_topic_id"] = json!("t");
    r["disabled"] = json!(true);
    let created = admin("POST", DASH, r).await;
    assert_eq!(created["data"]["topic_title"], "Review");
    let id = created["data"]["trigger_id"].as_str().unwrap();
    let path = format!("{DASH}/{id}");
    let preview = admin("POST", &format!("{path}/test"), json!({})).await;
    assert_eq!(preview["data"]["dry_run"], true);
    assert_eq!(
        admin("GET", &format!("{path}/events"), Value::Null).await["data"],
        json!([])
    );
    let mut ids = vec![];
    for _ in 0..2 {
        let fired = admin(
            "POST",
            &format!("{LOCAL}/{id}/test"),
            json!({"dry_run":false}),
        )
        .await;
        assert_eq!(fired["data"]["event"]["delivery_status"], "delivered");
        ids.push(fired["data"]["event"]["event_id"].clone());
    }
    let detail = admin("GET", &path, Value::Null).await;
    assert_eq!(detail["data"]["disabled_reason"], "manual");
    assert_eq!(detail["data"]["last_event"]["event_id"], ids[1]);
    let moved = admin(
        "POST",
        &format!("{path}/transfer"),
        json!({"delivery_target_kind":"session","delivery_target_id":"s","enable":true}),
    )
    .await;
    assert_eq!(moved["data"]["target_name"], "Target");
    assert_eq!(moved["data"]["enabled"], true);
    let first = admin("GET", &format!("{path}/events?limit=1"), Value::Null).await;
    assert_eq!(first["meta"]["has_more"], true);
    assert_eq!(first["meta"]["next_before"], ids[1]);
    let next = admin(
        "GET",
        &format!("{path}/events?limit=1&before={}", ids[1].as_str().unwrap()),
        Value::Null,
    )
    .await;
    assert_eq!(next["meta"]["has_more"], false);
    assert_eq!(next["data"][0]["event_id"], ids[0]);
    assert_eq!(next["data"][0]["delivery_topic_id"], "t");
    admin("DELETE", &path, Value::Null).await;
    call(
        &app,
        "admin",
        "GET",
        &format!("{path}/events"),
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
}

#[tokio::test]
async fn archive_and_delete_disable_the_corresponding_triggers() {
    let app = TestApp::new().await;
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('a','A','pi','default','test');
 INSERT INTO bot_topics(id,bot_id,title) VALUES ('t','a','Review');
 INSERT INTO schedules(schedule_id,cron_expr,profile_id,workspace_id,prompt,delivery_target_kind,delivery_target_id,delivery_topic_id,enabled,created_at,updated_at) VALUES
 ('current','* * * * *','pi','w','prompt','bot','a','t',1,'a','a');").execute(&app.db).await.unwrap();
    let admin = async |method: &str, path: &str, body: Value| {
        call(&app, "admin", method, path, body, StatusCode::OK).await["data"].clone()
    };
    let mut rule = rule("bot", "a");
    let main = admin("POST", LOCAL, rule.clone()).await;
    rule["delivery_topic_id"] = json!("t");
    let topic = admin("POST", LOCAL, rule).await;
    let topic_path = format!("{LOCAL}/{}", topic.as_str().unwrap());
    let main_path = format!("{LOCAL}/{}", main.as_str().unwrap());
    admin(
        "PATCH",
        "/api/v1/bots/a/topics/t",
        json!({"status":"archived"}),
    )
    .await;
    assert_eq!(
        admin("GET", &topic_path, Value::Null).await["disabled_reason"],
        "topic_archived"
    );
    assert_eq!(admin("GET", &main_path, Value::Null).await["enabled"], true);
    let enabled: bool =
        sqlx::query_scalar("SELECT enabled FROM schedules WHERE schedule_id='current'")
            .fetch_one(&app.db)
            .await
            .unwrap();
    assert!(!enabled);
    let err = call(
        &app,
        "admin",
        "POST",
        &format!("{topic_path}/test"),
        json!({"dry_run":false}),
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(err["error"]["code"], "topic_archived");
    admin("DELETE", "/api/v1/bots/a", Value::Null).await;
    assert_eq!(
        admin("GET", &main_path, Value::Null).await["disabled_reason"],
        "bot_deleted"
    );
}

#[tokio::test]
async fn transfer_while_reading_a_patch_revokes_the_old_session() {
    use tokio_stream::StreamExt;
    let app = TestApp::new().await;
    sqlx::query("INSERT INTO sessions(session_id,client_type,state,session_token) VALUES ('a','pi','idle','pst_v1_a'),('b','pi','idle','pst_v1_b')").execute(&app.db).await.unwrap();
    let created = call(
        &app,
        "a",
        "POST",
        LOCAL,
        rule("session", "a"),
        StatusCode::OK,
    )
    .await;
    let id = created["data"].as_str().unwrap();
    let path = format!("{LOCAL}/{id}");
    let router = app.router();
    let body=tokio_stream::once(format!("{path}/transfer")).then(move |uri|{
 let router=router.clone();
 async move{
 let transfer=Request::post(uri).header(header::AUTHORIZATION,format!("Bearer {TOKEN}")).header(header::CONTENT_TYPE,"application/json")
 .body(Body::from(json!({"delivery_target_kind":"session","delivery_target_id":"b","enable":true}).to_string())).unwrap();
 assert_eq!(router.oneshot(transfer).await.unwrap().status(),StatusCode::OK);
 Ok::<_,std::convert::Infallible>(r#"{"name":"Unauthorized"}"#)
 }
 });
    let patch = Request::patch(&path)
        .header(header::AUTHORIZATION, "Bearer pst_v1_a")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from_stream(body))
        .unwrap();
    assert_eq!(
        app.router().oneshot(patch).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
    let current = call(&app, "b", "GET", &path, Value::Null, StatusCode::OK).await;
    assert_eq!(current["data"]["name"], "Load");
}

#[tokio::test]
async fn webhook_credentials_and_routes_are_scoped() {
    let app = TestApp::new().await;
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES
 ('main','pi','busy','bot','main:owner:00000000-0000-0000-0000-000000000001'),
 ('solo','pi','idle',NULL,NULL);
 INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id) VALUES ('owner','Owner','pi','default','test','main');").execute(&app.db).await.unwrap();
    let secrets = "/api/v1/trigger-secrets";
    let ok = StatusCode::OK;
    let imported = json!({"name":"gh","value":"private-value"});
    for caller in ["solo", "main"] {
        for method in ["GET", "POST"] {
            call(
                &app,
                caller,
                method,
                secrets,
                imported.clone(),
                StatusCode::FORBIDDEN,
            )
            .await;
        }
    }
    for data in [
        imported.clone(),
        json!({"name":"generated","generate":true}),
    ] {
        let result = call(
            &app,
            "admin",
            "POST",
            secrets,
            data.clone(),
            StatusCode::CREATED,
        )
        .await;
        assert_eq!(result["data"], json!({"name":data["name"]}));
    }
    call(
        &app,
        "admin",
        "POST",
        secrets,
        imported,
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(
        call(&app, "admin", "GET", secrets, Value::Null, ok).await["data"],
        json!(["generated", "gh"])
    );
    for (kind, target, caller, other) in [
        ("bot", "owner", "main", "solo"),
        ("session", "solo", "solo", "main"),
    ] {
        let mut data = rule(kind, target);
        data["source_kind"] = json!("webhook");
        data["source_config"] =
            json!({"preset":"github","auth":{"mode":"github_hmac_sha256","secret_name":"gh"}});
        let created = call(&app, "admin", "POST", DASH, data.clone(), ok).await;
        assert!(!created.to_string().contains("private-value"));
        let row = &created["data"];
        assert_eq!(row["cooldown_sec"], 0);
        assert!(row["phase"].is_null() && row["poll_interval_sec"].is_null());
        let hook = &row["webhook"];
        let path = format!("{LOCAL}/{}", row["trigger_id"].as_str().unwrap());
        for (method, suffix) in [
            ("GET", ""),
            ("POST", "/webhook/rotate"),
            ("POST", "/webhook/renew"),
            ("PATCH", ""),
        ] {
            call(
                &app,
                other,
                method,
                &format!("{path}{suffix}"),
                json!({}),
                StatusCode::NOT_FOUND,
            )
            .await;
        }
        let rows = call(
            &app,
            caller,
            "GET",
            "/local/triggers?source_kind=webhook",
            Value::Null,
            ok,
        )
        .await;
        assert_eq!(rows["data"].as_array().unwrap().len(), 1);
        assert_eq!(
            rows["data"][0]["webhook"]["masked_url"],
            "https://edge.test/hooks/***"
        );
        assert!(
            !rows
                .to_string()
                .contains(hook["routing_token"].as_str().unwrap())
        );
        data["source_config"]["dedup"] = json!({"mode":"header"});
        call(
            &app,
            caller,
            "PATCH",
            &path,
            json!({"source_config":data["source_config"]}),
            ok,
        )
        .await;
        let sample = json!({"sample":{"headers":{"X-GitHub-Event":"push"},"body":{}}});
        let preview = call(&app, caller, "POST", &format!("{path}/test"), sample, ok).await;
        assert_eq!(
            preview["data"]["preview"]["evaluation"]["text"],
            "Event: push\n"
        );
        let sent = call(
            &app,
            caller,
            "POST",
            &format!("{path}/test"),
            json!({"dry_run":false}),
            ok,
        )
        .await;
        assert_eq!(sent["data"]["event"]["event_kind"], "test");
        assert_eq!(
            call(&app, caller, "GET", &path, Value::Null, ok).await["data"]["webhook"],
            *hook
        );
        let renewed = call(
            &app,
            caller,
            "POST",
            &format!("{path}/webhook/renew"),
            Value::Null,
            ok,
        )
        .await;
        assert_eq!(renewed["data"]["webhook"]["hook_id"], hook["hook_id"]);
        assert_ne!(renewed["data"]["webhook"]["hook_url"], hook["hook_url"]);
        let rotated = call(
            &app,
            caller,
            "POST",
            &format!("{path}/webhook/rotate"),
            Value::Null,
            ok,
        )
        .await;
        assert_ne!(rotated["data"]["webhook"]["hook_id"], hook["hook_id"]);
    }
}
