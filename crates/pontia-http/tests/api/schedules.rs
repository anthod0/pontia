use crate::{
    common::{
        generic_client::GenericClientTestScope,
        test_app::{TestApp, workspace_id},
    },
    support::http::{TOKEN, json_response},
};
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use pontia_agent_control::{UpsertAgentProfileRequest, client_contract, clients::ClientRegistry};
use serde_json::{Value, json};
use tower::ServiceExt;

const BASE: &str = "/api/v1/local/schedules";

#[tokio::test]
async fn schedules_require_local_credentials_and_reject_bot_credentials() {
    let (state, _home) = TestApp::builder().build_state().await;
    let router = crate::common::http::router(state);
    for builder in [
        Request::get(BASE),
        Request::get(BASE).header(header::AUTHORIZATION, "Bearer wrong"),
        Request::get(BASE)
            .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header("x-pontia-bot-tool-token", "bot-secret"),
    ] {
        let response = router
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn local_schedule_lifecycle() {
    let _scope = GenericClientTestScope::new().await;
    let mut generic = client_contract::test_registration();
    generic.configuration = pontia_client_pi::registration().configuration;
    let mut clients = ClientRegistry::default();
    clients.register(generic);
    let app = TestApp::builder().clients(clients).build().await;
    app.state
        .control()
        .agent_profiles()
        .create(
            UpsertAgentProfileRequest {
                profile_id: "worker".into(),
                name: "worker".into(),
                description: None,
                client_type: Some("generic".into()),
                client_key: Some("default".into()),
                model: Some("test".into()),
                reasoning_effort: None,
                use_yolo: false,
                system_prompt: None,
            },
            None,
        )
        .await
        .unwrap();
    let router = app.router();
    let call = async |method: &str, path: &str, body: Value, status| {
        let req = Request::builder()
            .method(method)
            .uri(format!("{BASE}{path}"))
            .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let (actual, reply) = json_response(router.clone().oneshot(req).await.unwrap()).await;
        assert_eq!(actual, status, "{method} {path}: {reply}");
        reply["data"].clone()
    };
    let ok = StatusCode::OK;
    let id = call("POST", "", json!({
        "cron_expr": "* * * * *", "profile_id": "worker", "workspace_id": workspace_id(&app.state).await,
        "prompt": "original", "delivery_target_kind": "session", "delivery_target_id": "parent"
    }), ok).await;
    let path = format!("/{}", id.as_str().unwrap());
    assert_eq!(call("GET", "", Value::Null, ok).await[0]["schedule_id"], id);
    call("POST", &format!("{path}/disable"), Value::Null, ok).await;
    call("PATCH", &path, json!({"prompt":"updated"}), ok).await;
    call(
        "PATCH",
        &path,
        json!({"delivery_target_id":"other"}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let view = call("GET", &path, Value::Null, ok).await;
    assert_eq!(view["schedule"]["enabled"], false);
    assert_eq!(view["schedule"]["prompt"], "updated");
    assert_eq!(view["schedule"]["delivery_target_id"], "parent");
    assert!(view["next_run_at"].is_null());
    let run = call("POST", &format!("{path}/run"), Value::Null, ok).await;
    let run_id = run["run_id"].as_str().unwrap();
    let session_id = run["session_id"].as_str().unwrap();
    let runs = call("GET", &format!("{path}/runs?limit=1"), Value::Null, ok).await;
    assert_eq!(runs[0]["run_id"], run_id);
    assert_eq!(runs[0]["session_id"], session_id);
    call(
        "GET",
        &format!("{path}/runs?limit=0"),
        Value::Null,
        StatusCode::BAD_REQUEST,
    )
    .await;
    call("POST", &format!("{path}/enable"), Value::Null, ok).await;
    let view = call("GET", &path, Value::Null, ok).await;
    assert!(view["next_run_at"].is_string());
    assert_eq!(view["last_run"]["run_id"], run_id);
    call("DELETE", &path, Value::Null, ok).await;
    call("GET", &path, Value::Null, StatusCode::NOT_FOUND).await;
}
