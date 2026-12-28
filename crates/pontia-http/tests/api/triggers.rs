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

#[tokio::test]
async fn github_org_suggestions_require_dashboard_authentication() {
    let app = TestApp::new().await;
    call(
        &app,
        "invalid",
        "GET",
        &format!("{DASH}/github/orgs"),
        Value::Null,
        StatusCode::UNAUTHORIZED,
    )
    .await;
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
        let catalog = call(
            &app,
            caller,
            "GET",
            "/local/triggers/catalog",
            Value::Null,
            ok,
        )
        .await;
        assert_eq!(
            catalog["data"],
            json!([
                ["load", format!("triggers={count}")],
                ["path_watch", "available"],
                ["rss", "available"],
                ["webhook", "available"],
                ["github", "available"],
                ["stripe", "available"],
                ["linear", "available"],
                ["paddle", "available"],
                ["sentry", "available"],
                ["shopify", "available"],
                ["x_stream", "available"]
            ])
        );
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
    let names = "/local/triggers/secrets";
    call(
        &app,
        "invalid",
        "GET",
        names,
        Value::Null,
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let secrets = "/api/v1/trigger-secrets";
    let ok = StatusCode::OK;
    let imported = json!({"name":"gh","value":"private-value"});
    call(
        &app,
        "invalid",
        "POST",
        secrets,
        imported.clone(),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    for caller in ["solo", "main"] {
        let path = format!("{secrets}/{caller}");
        let created = call(
            &app,
            caller,
            "POST",
            secrets,
            json!({"name":caller,"value":"original"}),
            StatusCode::CREATED,
        )
        .await;
        assert_eq!(created["data"], json!({"name":caller}));
        call(
            &app,
            caller,
            "POST",
            secrets,
            json!({"name":caller,"value":"replacement"}),
            StatusCode::CONFLICT,
        )
        .await;
        for (method, endpoint, body) in [
            ("GET", secrets, Value::Null),
            ("GET", path.as_str(), Value::Null),
            ("DELETE", path.as_str(), Value::Null),
            ("POST", secrets, json!({"name":"generated","generate":true})),
        ] {
            call(&app, caller, method, endpoint, body, StatusCode::FORBIDDEN).await;
        }
        assert_eq!(
            call(&app, "admin", "GET", &path, Value::Null, ok).await["data"]["value"],
            "original"
        );
        call(&app, "admin", "DELETE", &path, Value::Null, ok).await;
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
    for caller in ["solo", "main", "admin"] {
        let reply = call(&app, caller, "GET", names, Value::Null, ok).await;
        assert_eq!(reply["data"], json!(["generated", "gh"]));
        assert!(!reply.to_string().contains("private-value"));
    }
    assert_eq!(
        call(&app, "admin", "GET", secrets, Value::Null, ok).await["data"],
        json!(["generated", "gh"])
    );
    assert_eq!(
        call(
            &app,
            "admin",
            "GET",
            &format!("{secrets}/gh"),
            Value::Null,
            ok
        )
        .await["data"],
        json!({"name":"gh","value":"private-value"})
    );
    for (name, status) in [
        ("missing", StatusCode::NOT_FOUND),
        ("bad%2Fname", StatusCode::BAD_REQUEST),
    ] {
        call(
            &app,
            "admin",
            "GET",
            &format!("{secrets}/{name}"),
            Value::Null,
            status,
        )
        .await;
    }
    call(
        &app,
        "admin",
        "DELETE",
        &format!("{secrets}/generated"),
        Value::Null,
        ok,
    )
    .await;
    assert_eq!(
        call(&app, "admin", "GET", secrets, Value::Null, ok).await["data"],
        json!(["gh"])
    );
    let mut stripe = rule("bot", "owner");
    stripe["source_kind"] = json!("stripe");
    stripe["source_config"] = json!({"secret_name":"gh","events":["payment_intent.succeeded"]});
    call(&app, "admin", "POST", DASH, stripe, StatusCode::BAD_REQUEST).await;
    for kind in ["stripe", "linear", "paddle", "shopify", "sentry", "webhook"] {
        let mut pending = rule("bot", "owner");
        pending["source_kind"] = json!(kind);
        pending["disabled"] = json!(kind == "stripe");
        let config = |name: &str| {
            if kind == "webhook" {
                json!({"preset":"generic","auth":{"mode":"hmac_sha256","secret_name":name}})
            } else {
                json!({"secret_name":name})
            }
        };
        pending["source_config"] = config("");
        let created = call(&app, "admin", "POST", DASH, pending, ok).await;
        assert_eq!(created["data"]["enabled"], false);
        let id = created["data"]["trigger_id"].as_str().unwrap();
        assert!(created["data"]["webhook"]["hook_url"].is_string());
        call(
            &app,
            "admin",
            "POST",
            &format!("{DASH}/{id}/enable"),
            json!({}),
            StatusCode::BAD_REQUEST,
        )
        .await;
        call(
            &app,
            "admin",
            "PATCH",
            &format!("{DASH}/{id}"),
            json!({"enable":true}),
            StatusCode::BAD_REQUEST,
        )
        .await;
        let saved = call(
            &app,
            "admin",
            "PATCH",
            &format!("{DASH}/{id}"),
            json!({"source_config":config("gh"),"enable":true}),
            ok,
        )
        .await;
        assert_eq!(saved["data"]["enabled"], true);
        assert!(!saved.to_string().contains("private-value"));
        assert_eq!(
            created["data"]["webhook"]["hook_url"],
            saved["data"]["webhook"]["hook_url"]
        );
        call(
            &app,
            "admin",
            "DELETE",
            &format!("{DASH}/{id}"),
            Value::Null,
            ok,
        )
        .await;
    }
    let mut linear = rule("bot", "owner");
    linear["source_kind"] = json!("linear");
    linear["source_config"] = json!({"secret_name":"gh"});
    let created = call(&app, "admin", "POST", DASH, linear.clone(), ok).await;
    assert_eq!(created["data"]["source_config"], linear["source_config"]);
    assert!(created["data"]["webhook"]["hook_url"].is_string());
    assert!(!created.to_string().contains("private-value"));
    let conflict = call(
        &app,
        "admin",
        "DELETE",
        &format!("{secrets}/gh"),
        Value::Null,
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(conflict["error"]["code"], "secret_in_use");
    linear["source_config"]["events"] = json!(["Issue"]);
    call(&app, "admin", "POST", DASH, linear, StatusCode::BAD_REQUEST).await;
    let mut paddle = rule("bot", "owner");
    paddle["source_kind"] = json!("paddle");
    paddle["source_config"] = json!({"secret_name":"gh","events":["transaction.completed"]});
    call(
        &app,
        "admin",
        "POST",
        DASH,
        paddle.clone(),
        StatusCode::BAD_REQUEST,
    )
    .await;
    paddle["source_config"] = json!({"secret_name":"gh"});
    let created = call(&app, "admin", "POST", DASH, paddle, ok).await;
    assert!(created["data"]["webhook"]["hook_url"].is_string());
    assert!(!created.to_string().contains("private-value"));
    for (kind, target, caller, other) in [
        ("bot", "owner", "main", "solo"),
        ("session", "solo", "solo", "main"),
    ] {
        let mut data = rule(kind, target);
        data["source_kind"] = json!("webhook");
        data["source_config"] =
            json!({"preset":"generic","auth":{"mode":"hmac_sha256","secret_name":"gh"}});
        let created = call(&app, "admin", "POST", DASH, data.clone(), ok).await;
        assert!(!created.to_string().contains("private-value"));
        let row = &created["data"];
        assert_eq!(row["cooldown_sec"], 0);
        assert!(row["phase"].is_null() && row["poll_interval_sec"].is_null());
        let hook = &row["webhook"];
        let path = format!("{LOCAL}/{}", row["trigger_id"].as_str().unwrap());
        for (method, suffix) in [("GET", ""), ("POST", "/webhook/rotate"), ("PATCH", "")] {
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
            "https://cloud.test/api/hooks/***"
        );
        assert!(
            !rows
                .to_string()
                .contains(hook["hook_url"].as_str().unwrap())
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
        let sample = json!({"sample":{"headers":{"X-Webhook-Event":"push"},"body":{}}});
        let preview = call(&app, caller, "POST", &format!("{path}/test"), sample, ok).await;
        assert_eq!(
            preview["data"]["preview"]["evaluation"]["text"],
            "Event: push\n{}"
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

#[tokio::test]
async fn github_manifest_requires_remote_access() {
    use crate::common::http::{TestDispatcher, conversations};
    let app = TestApp::new().await;
    let router = pontia_http::trigger_dashboard_router(
        1234,
        app.state.clone(),
        pontia_trigger::TriggerService::new(app.state.control().clone()),
        conversations(&app.state),
        TestDispatcher,
    );
    let url = "http://localhost:1234/dashboard/triggers/new";
    let req = Request::post(format!("{DASH}/github/manifest-sessions"))
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"redirect_url":url,"setup_url":url}).to_string(),
        ))
        .unwrap();
    let (status, reply) = json_response(router.oneshot(req).await.unwrap()).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(reply["error"]["code"], "remote_access_required");
}

#[tokio::test]
async fn github_apps_fan_out_and_unlink_without_losing_history() {
    use pontia_trigger::FileSecrets;
    use std::sync::Arc;
    let app = TestApp::new().await;
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state) VALUES ('solo','pi','idle'),('other','pi','idle')").execute(&app.db).await.unwrap();
    let apps = format!("{DASH}/github/apps");
    let sessions = format!("{DASH}/github/manifest-sessions");
    let complete = format!("{sessions}/complete");
    let path = format!("{apps}/demo");
    let ok = StatusCode::OK;
    for (method, url) in [
        ("GET", apps.clone()),
        ("POST", sessions.clone()),
        ("POST", complete.clone()),
        ("POST", format!("{path}/refresh")),
        ("POST", format!("{path}/secret")),
        ("POST", format!("{path}/rotate")),
        ("DELETE", format!("{path}?force=true")),
    ] {
        call(
            &app,
            "solo",
            method,
            &url,
            Value::Null,
            StatusCode::FORBIDDEN,
        )
        .await;
    }
    let url = "http://localhost:1234/dashboard/triggers/new";
    call(
        &app,
        "admin",
        "POST",
        &sessions,
        json!({"redirect_url":"https://evil.test/triggers/new","setup_url":url}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let reply = call(
        &app,
        "admin",
        "POST",
        &sessions,
        json!({"redirect_url":url,"setup_url":url,"org":"org"}),
        ok,
    )
    .await;
    let session = &reply["data"];
    assert!(
        session["action_url"]
            .as_str()
            .unwrap()
            .starts_with("https://github.com/organizations/org/settings/apps/new?state=")
    );
    assert_eq!(session["manifest"]["public"], false);
    let state = &session["state"];
    call(
        &app,
        "admin",
        "POST",
        &complete,
        json!({"state":state,"code":"../bad"}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    // Replay an already converted session. The provider tests exercise the initial exchange against a loopback GitHub stub.
    sqlx::query("INSERT INTO github_apps(app_record_id,github_app_id,slug,name,owner_login,owner_type,html_url,secret_name,hook_id,hook_url)
        SELECT 'demo',1,'demo','Demo','org','Organization','https://github.com/apps/demo','demo',hook_id,hook_url FROM github_manifest_sessions WHERE state=?")
        .bind(state.as_str().unwrap()).execute(&app.db).await.unwrap();
    sqlx::query("UPDATE github_manifest_sessions SET completed_app_record_id='demo'")
        .execute(&app.db)
        .await
        .unwrap();
    let replay = call(
        &app,
        "admin",
        "POST",
        &complete,
        json!({"state":state,"code":"code"}),
        ok,
    )
    .await;
    assert_eq!(
        replay["data"]["settings_url"],
        "https://github.com/organizations/org/settings/apps/demo"
    );
    assert!(!replay.to_string().contains("route-"));
    let list = call(&app, "admin", "GET", &apps, Value::Null, ok).await;
    assert_eq!(list["data"], json!([replay["data"]]));
    let local = call(
        &app,
        "solo",
        "GET",
        &format!("{LOCAL}/github/apps"),
        Value::Null,
        ok,
    )
    .await;
    assert_eq!(
        local["data"],
        json!([{"app_record_id":"demo","name":"Demo","slug":"demo","installed_repos":[]}])
    );
    FileSecrets::github_apps(app.state.pontia_home())
        .import("demo.pem", b"test-key")
        .unwrap();
    assert_eq!(replay["data"]["subscribed_events"], Value::Null);
    let failure = call(
        &app,
        "admin",
        "POST",
        &format!("{path}/refresh"),
        Value::Null,
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert!(!failure.to_string().contains("test-key"));
    let saved = call(
        &app,
        "admin",
        "POST",
        &format!("{path}/secret"),
        json!({"value":"newkey"}),
        ok,
    )
    .await;
    assert!(!saved.to_string().contains("newkey"));
    let mut rule = rule("session", "solo");
    rule["source_kind"] = json!("github");
    rule["source_config"] = json!({"app_id":"demo","events":["push"]});
    call(
        &app,
        "other",
        "POST",
        LOCAL,
        rule.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    let first = call(&app, "solo", "POST", LOCAL, rule.clone(), ok).await;
    rule["name"] = json!("another");
    let second = call(&app, "admin", "POST", DASH, rule, ok).await;
    assert_eq!(second["data"]["source_kind"], "github");
    assert_eq!(second["data"]["phase"], Value::Null);
    let ids = [
        first["data"].as_str().unwrap(),
        second["data"]["trigger_id"].as_str().unwrap(),
    ];
    let hidden = call(
        &app,
        "other",
        "GET",
        &format!("{LOCAL}?source_kind=github"),
        Value::Null,
        ok,
    )
    .await;
    assert_eq!(hidden["data"], json!([]));
    call(
        &app,
        "other",
        "GET",
        &format!("{LOCAL}/{}", ids[0]),
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    let service = pontia_trigger::TriggerService::new(app.state.control().clone())
        .with_secrets(Arc::new(FileSecrets::new(app.state.pontia_home())))
        .with_webhooks(
            Arc::new(crate::common::http::TestRoutes),
            tokio::sync::watch::channel(false).1,
        );
    let hook = service
        .github_app("demo")
        .await
        .unwrap()
        .webhook
        .hook_id
        .parse()
        .unwrap();
    let request = Request::post("/")
        .header("x-github-event", "push")
        .header("x-github-delivery", "delivery")
        .header(
            "x-hub-signature-256",
            "sha256=2272d01f2f36eab09bcb5c01d0b54256bfc543f73f705578fa213ac134339e01",
        )
        .body(Body::from("{}"))
        .unwrap();
    assert_eq!(
        service.handle_webhook(hook, request).await.status(),
        StatusCode::ACCEPTED
    );
    let rotated = call(
        &app,
        "admin",
        "POST",
        &format!("{path}/rotate"),
        Value::Null,
        ok,
    )
    .await;
    assert_eq!(rotated["data"]["webhook"]["trigger_count"], 2);
    assert!(
        rotated["data"]["webhook"]["hook_url"]
            .as_str()
            .unwrap()
            .starts_with("https://cloud.test/api/hooks/")
    );
    assert_eq!(
        service
            .handle_webhook(hook, Request::new(Body::empty()))
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let conflict = call(
        &app,
        "admin",
        "DELETE",
        &path,
        Value::Null,
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(conflict["error"]["code"], "app_in_use");
    assert_eq!(conflict["meta"]["trigger_count"], 2);
    call(
        &app,
        "admin",
        "DELETE",
        &format!("{path}?force=true"),
        Value::Null,
        ok,
    )
    .await;
    assert!(
        !app.state
            .pontia_home()
            .join("trigger-secrets/github-apps/demo")
            .exists()
    );
    for id in ids {
        let row = call(
            &app,
            "solo",
            "GET",
            &format!("{LOCAL}/{id}"),
            Value::Null,
            ok,
        )
        .await;
        assert_eq!(row["data"]["enabled"], false);
        assert_eq!(row["data"]["disabled_reason"], "target_unavailable");
        assert_eq!(service.events(id, 10, None).await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn x_stream_preview_uses_only_a_secret_reference() {
    let app = TestApp::new().await;
    sqlx::query("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES('b','B','pi','default','test')").execute(&app.db).await.unwrap();
    call(
        &app,
        "admin",
        "POST",
        "/api/v1/trigger-secrets",
        json!({"name":"x-app","value":"private-token"}),
        StatusCode::CREATED,
    )
    .await;
    let mut input = rule("bot", "b");
    input["source_kind"] = json!("x_stream");
    input["source_config"] = json!({"secret_name":"x-app","rule":"pontia lang:en"});
    let created = call(&app, "admin", "POST", DASH, input.clone(), StatusCode::OK).await;
    let row = &created["data"];
    assert_eq!(row["source_config"], input["source_config"]);
    assert!(!created.to_string().contains("private-token"));
    let path = format!("{LOCAL}/{}/test", row["trigger_id"].as_str().unwrap());
    let reply = call(
        &app,
        "admin",
        "POST",
        &path,
        json!({"dry_run":true}),
        StatusCode::OK,
    )
    .await;
    assert!(
        reply["data"]["preview"]["message"]
            .as_str()
            .unwrap()
            .contains("https://x.com/i/status/")
    );
}

#[tokio::test]
async fn only_chat_trigger_creation_notifies_the_origin() {
    use super::common::generic_client::GenericClientTestScope;
    use pontia_agent_control::{client_contract, clients::ClientRegistry};
    let scope = GenericClientTestScope::new().await;
    let mut generic = client_contract::test_registration();
    let pi = pontia_client_pi::registration();
    generic.configuration = pi.configuration;
    generic.instructions = pi.instructions;
    let mut clients = ClientRegistry::default();
    clients.register(generic);
    let app = TestApp::builder().clients(clients).build().await;
    client_contract::seed_model_catalog(&app.db, "generic", "default", &["test"]).await;
    sqlx::query("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('ops','Ops','generic','default','test')")
        .execute(&app.db).await.unwrap();

    let mut input = rule("bot", "ops");
    call(&app, "admin", "POST", DASH, input.clone(), StatusCode::OK).await;
    input["notify_target"] = json!({"bot_id":"ops"});
    call(
        &app,
        "admin",
        "POST",
        LOCAL,
        input.clone(),
        StatusCode::FORBIDDEN,
    )
    .await;
    let created = call(&app, "admin", "POST", DASH, input, StatusCode::OK).await;
    let id = created["data"]["trigger_id"].as_str().unwrap();
    assert!(created["data"].get("notify_target").is_none());
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while scope.recorded_inputs().is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let inputs = scope.recorded_inputs();
    assert_eq!(inputs.len(), 1);
    assert!(
        inputs[0]
            .input
            .starts_with("<source type=\"system_notification\" />\n\n")
    );
    assert!(inputs[0].input.contains(id));
}

#[tokio::test]
async fn secret_mutations_wake_x_streams() {
    use crate::common::http::{TestDispatcher, conversations};
    use axum::extract::ConnectInfo;
    use std::{net::SocketAddr, time::Duration};

    let app = TestApp::new().await;
    let service = pontia_trigger::TriggerService::new(app.state.control().clone());
    let wake = service.x_stream_wakeup();
    let router = pontia_http::trigger_dashboard_router(
        1234,
        app.state.clone(),
        service,
        conversations(&app.state),
        TestDispatcher,
    );
    for (method, path, body, status) in [
        (
            "POST",
            "/api/v1/trigger-secrets",
            json!({"name":"key","value":"test"}),
            StatusCode::CREATED,
        ),
        (
            "DELETE",
            "/api/v1/trigger-secrets/key",
            Value::Null,
            StatusCode::OK,
        ),
    ] {
        let changed = wake.notified();
        let req = Request::builder()
            .method(method)
            .uri(path)
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 1234))))
            .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        assert_eq!(router.clone().oneshot(req).await.unwrap().status(), status);
        tokio::time::timeout(Duration::from_secs(1), changed)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn archived_bot_is_read_only_and_automations_stay_disabled_after_restore() {
    let app = TestApp::new().await;
    sqlx::raw_sql("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('a','A','pi','default','test'),('b','B','pi','default','test');
 INSERT INTO bot_topics(id,bot_id,title,pinned_at) VALUES ('t','a','Review','2026-01-01T00:00:00Z');
 INSERT INTO schedules(schedule_id,cron_expr,profile_id,workspace_id,prompt,delivery_target_kind,delivery_target_id,delivery_topic_id,enabled,created_at,updated_at) VALUES
 ('main','* * * * *','pi','w','prompt','bot','a',NULL,1,'a','a'),
 ('topic','* * * * *','pi','w','prompt','bot','a','t',1,'a','a');").execute(&app.db).await.unwrap();
    let admin = async |method: &str, path: &str, body: Value| {
        call(&app, "admin", method, path, body, StatusCode::OK).await["data"].clone()
    };
    let mut target = rule("bot", "a");
    admin("POST", LOCAL, target.clone()).await;
    target["delivery_topic_id"] = json!("t");
    admin("POST", LOCAL, target.clone()).await;
    let archived = admin("POST", "/api/v1/bots/a/archive", Value::Null).await;
    assert!(archived["bot"]["archived_at"].is_string());
    assert_eq!(
        admin("GET", "/api/v1/bots", Value::Null).await["bots"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        admin("GET", "/api/v1/bots?include_archived=true", Value::Null).await["bots"][1],
        archived["bot"]
    );
    admin("GET", "/api/v1/bots/a", Value::Null).await;
    for (path, body, code) in [
        ("/api/v1/bots/b/archive", Value::Null, "last_active_bot"),
        (
            "/api/v1/bots/a/messages",
            json!({"content":"hello"}),
            "bot_archived",
        ),
        (
            "/api/v1/bots/a/messages",
            json!({"content":"hello","topic_id":"t"}),
            "bot_archived",
        ),
        (LOCAL, target, "bot_archived"),
    ] {
        let reply = call(&app, "admin", "POST", path, body, StatusCode::CONFLICT).await;
        assert_eq!(reply["error"]["code"], code);
    }
    let restored = admin("POST", "/api/v1/bots/a/unarchive", Value::Null).await;
    assert!(restored["bot"]["archived_at"].is_null());
    for sql in [
        "SELECT count(*) FROM triggers WHERE NOT enabled AND disabled_reason='bot_archived'",
        "SELECT count(*) FROM schedules WHERE NOT enabled",
    ] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(&app.db)
                .await
                .unwrap(),
            2
        );
    }
    assert!(
        sqlx::query_scalar::<_, bool>(
            "SELECT pinned AND status='open' FROM bot_topics WHERE id='t'"
        )
        .fetch_one(&app.db)
        .await
        .unwrap()
    );
    admin("POST", "/api/v1/bots/a/archive", Value::Null).await;
    admin("DELETE", "/api/v1/bots/a", Value::Null).await;
}
