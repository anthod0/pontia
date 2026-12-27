use crate::{
    common::test_app::TestApp,
    support::http::{get_json, json_response, post_json},
};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

#[tokio::test]
async fn authenticated_changes_persist_and_notify_the_dashboard() {
    let app = TestApp::new().await;
    let router = pontia_http::core_router(app.state.clone());
    let path = "/api/v1/system/settings";
    let patch = |body: Value| {
        Request::patch(path)
            .header("authorization", "Bearer test-token")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let response = router
        .clone()
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        get_json(app.state.clone(), path).await,
        (
            StatusCode::OK,
            json!({"cowork":{"enabled":false},"semantic_search":{"enabled":false}})
        )
    );
    for empty in [json!({}), json!({"cowork":{}})] {
        assert_eq!(
            router.clone().oneshot(patch(empty)).await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
    }
    let stream = pontia_http::dashboard_events_router(app.state.clone(), app.workflows.clone())
        .oneshot(
            Request::get("/api/v1/dashboard/events/stream")
                .header("authorization", "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let mut stream = stream.into_body();
    let enabled = json!({"cowork":{"enabled":true},"semantic_search":{"enabled":false}});
    let response = router
        .clone()
        .oneshot(patch(json!({"cowork":{"enabled":true}})))
        .await
        .unwrap();
    assert_eq!(
        json_response(response).await,
        (StatusCode::OK, enabled.clone())
    );
    let frame = tokio::time::timeout(std::time::Duration::from_secs(3), stream.frame())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
        .into_data()
        .unwrap();
    let data = std::str::from_utf8(&frame)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("data: "))
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(data).unwrap(),
        json!({"kind":"system_settings_changed"})
    );
    let vars = std::collections::HashMap::from([(
        "PONTIA_HOME".into(),
        app.pontia_home().path().display().to_string(),
    )]);
    assert!(
        pontia_config::AppConfig::from_vars(&vars)
            .unwrap()
            .cowork
            .enabled
    );
    std::fs::write(app.pontia_home().path().join("config.toml"), "[").unwrap();
    assert_eq!(
        router
            .clone()
            .oneshot(patch(
                json!({"cowork":{"enabled":false},"semantic_search":{"enabled":false}})
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        get_json(app.state.clone(), path).await,
        (StatusCode::OK, enabled)
    );
}

#[tokio::test]
async fn semantic_settings_control_backfill_and_purge_and_notify_dashboard() {
    const STATUS: &str = "/api/v1/memories/semantic/status";
    const BACKFILL: &str = "/api/v1/memories/semantic/backfill";
    const PURGE: &str = "/api/v1/memories/semantic/purge";
    let app = TestApp::new().await;
    let state = app.state.clone();
    let router = pontia_http::core_router(state.clone());
    let patch = |enabled| {
        router.clone().oneshot(
            Request::patch("/api/v1/system/settings")
                .header("authorization", "Bearer test-token")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"semantic_search":{"enabled":enabled}}).to_string(),
                ))
                .unwrap(),
        )
    };
    for (kind, archived) in [("user", 0), ("fact", 0), ("lesson", 0), ("lesson", 1)] {
        sqlx::query("INSERT INTO bot_memories(id,kind,content,archived,created_by,created_at,updated_at) VALUES(?,?,'部署流程',?,'bot','2026-11-01T00:00:00Z','2026-11-01T00:00:00Z')")
            .bind(format!("{kind}{archived}")).bind(kind).bind(archived).execute(&app.db).await.unwrap();
    }
    let (_, status) = get_json(state.clone(), STATUS).await;
    assert_eq!(status["enabled"], false);
    assert_eq!(status["unindexed"], 2);
    assert_eq!(status["backfill"]["status"], "idle");
    let action =
        |action: &'static str| post_json(state.clone(), BACKFILL, json!({"action":action}));
    assert_eq!(action("start").await.0, StatusCode::BAD_REQUEST);
    let mut stream = pontia_http::dashboard_events_router(state.clone(), app.workflows.clone())
        .oneshot(
            Request::get("/api/v1/dashboard/events/stream")
                .header("authorization", "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
        .into_body();
    let model = app
        .pontia_home()
        .path()
        .join("models/embeddinggemma-300m-q4");
    std::fs::create_dir_all(&model).unwrap();
    // Hold the install lock so even a release build stays offline.
    let lock = std::fs::File::create(model.join("install.lock")).unwrap();
    lock.lock().unwrap();
    assert_eq!(get_json(state.clone(), STATUS).await.1["has_data"], false);
    std::fs::write(model.join("manifest.json"), b"partial").unwrap();
    assert_eq!(patch(true).await.unwrap().status(), StatusCode::OK);
    async fn semantic_event(stream: &mut Body) {
        tokio::time::timeout(std::time::Duration::from_secs(4), async {
            loop {
                let frame = stream.frame().await.unwrap().unwrap().into_data().unwrap();
                if std::str::from_utf8(&frame)
                    .unwrap()
                    .contains("memory_semantic_changed")
                {
                    break;
                }
            }
        })
        .await
        .unwrap();
    }
    semantic_event(&mut stream).await;
    let mut assets = state.settings().assets();
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        assets.wait_for(|a| a.error.is_some()),
    )
    .await
    .unwrap()
    .unwrap();
    let (_, status) = get_json(state.clone(), STATUS).await;
    assert_eq!(status["enabled"], true);
    assert_eq!(status["assets"]["state"], "failed");
    assert_eq!(status["has_data"], true);
    assert!(status["last_error"].is_string());
    assert_eq!(status["backfill"]["status"], "idle");
    assert_eq!(action("start").await.1["backfill"]["total"], 2);
    semantic_event(&mut stream).await;
    let edit = json!({"action":"update","input":{"id":"fact0","content":"更新部署流程","kind":"fact","importance":"normal"}});
    assert_eq!(
        post_json(state.clone(), "/api/v1/memories/graph", edit)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT memory_id FROM bot_memory_embedding_queue")
            .fetch_one(&app.db)
            .await
            .unwrap(),
        "fact0"
    );
    assert_eq!(action("pause").await.1["backfill"]["status"], "paused");
    assert_eq!(action("resume").await.1["backfill"]["status"], "running");
    assert_eq!(patch(false).await.unwrap().status(), StatusCode::OK);
    assert_eq!(
        get_json(state.clone(), STATUS).await.1["backfill"]["status"],
        "paused"
    );
    assert_eq!(action("cancel").await.1["backfill"]["status"], "idle");
    std::fs::remove_file(model.join("manifest.json")).unwrap();
    sqlx::query("INSERT INTO bot_memory_embeddings(memory_id,chunk_index,model_id,content_hash,quant_format,dim,vector) VALUES('fact0',0,'embeddinggemma-300m-q4',zeroblob(32),'i8_scale',768,zeroblob(772))").execute(&app.db).await.unwrap();
    let (_, status) = get_json(state.clone(), STATUS).await;
    assert_eq!(status["indexed"], 1);
    assert_eq!(status["has_data"], true);
    assert_eq!(patch(true).await.unwrap().status(), StatusCode::OK);
    assert_eq!(action("start").await.1["backfill"]["status"], "running");
    let (code, status) = post_json(state.clone(), PURGE, json!({})).await;
    assert_eq!(code, StatusCode::OK, "{status}");
    assert_eq!(status["enabled"], false);
    assert_eq!(status["has_data"], false);
    assert_eq!(status["unindexed"], 2);
    assert_eq!(status["backfill"]["status"], "idle");
    assert!(!model.exists());
    semantic_event(&mut stream).await;
}
