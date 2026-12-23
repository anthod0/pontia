use super::*;

async fn profile_tool(
    app: &Router,
    credential: Option<(&str, &str)>,
    command: Value,
) -> (StatusCode, Value) {
    let body = json!({"command":command});
    let mut request = Request::post("/local/profiles");
    if let Some((header, value)) = credential {
        request = request.header(header, value);
    }
    let response = app
        .clone()
        .oneshot(
            request
                .header("Content-Type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

async fn profile_fixture() -> (Router, sqlx::SqlitePool, tempfile::TempDir, EnvGuard) {
    fixture(json!({"success":true,"data":{"models":[
        {"provider":"p","id":"one","name":"One"}, {"provider":"p","id":"two","name":"Two"}
    ]}}))
    .await
}

#[tokio::test]
async fn profiles_require_the_local_bearer_token() {
    let (app, _, _root, _env) = profile_fixture().await;
    for credential in [
        None,
        Some(("authorization", "Bearer wrong")),
        Some(("authorization", "Bearer pst_v1_unknown")),
    ] {
        for command in [
            json!({"action":"list"}),
            json!({"action":"delete", "input":{"profile_id":"reviewer"}}),
        ] {
            assert_eq!(
                profile_tool(&app, credential, command).await.0,
                StatusCode::UNAUTHORIZED
            );
        }
    }
}

#[tokio::test]
async fn main_and_active_topic_can_manage_profiles_but_helpers_and_archived_topics_cannot() {
    let (app, db, _root, _env) = profile_fixture().await;
    let reference = pontia_bot::identity::BotRole::new_topic_session_reference("owner", "topic");
    sqlx::query("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('owner','Owner','pi','default','test')")
        .execute(&db).await.unwrap();
    for (id, binding, token) in [
        (
            "main",
            pontia_bot::identity::BotRole::Bot.new_session_reference("owner"),
            "pst_v1_main",
        ),
        ("topic", reference.clone(), "pst_v1_topic"),
        (
            "helper",
            pontia_bot::identity::BotRole::Helper.new_session_reference("owner"),
            "pst_v1_helper",
        ),
    ] {
        sqlx::query("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref,session_token) VALUES (?,'pi','idle','bot',?,?)")
            .bind(id).bind(binding).bind(token).execute(&db).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO bot_topics(id,bot_id,title,session_ref) VALUES ('topic','owner','Review',?)",
    )
    .bind(reference)
    .execute(&db)
    .await
    .unwrap();

    sqlx::query("UPDATE bots SET current_session_id='main' WHERE bot_id='owner'")
        .execute(&db)
        .await
        .unwrap();
    let client = json!({"client_type":"pi","client_key":"default"});
    let refresh = json!({"action":"models","input":{"client":client,"refresh":true}});
    for (token, profile_id) in [
        ("Bearer pst_v1_topic", "topic-reviewer"),
        ("Bearer pst_v1_main", "main-reviewer"),
    ] {
        let call = |command| profile_tool(&app, Some(("authorization", token)), command);
        let target = json!({"profile_id":profile_id});
        for command in [
            json!({"action":"clients"}),
            json!({"action":"models","input":{"client":client}}),
            refresh.clone(),
            json!({"action":"create","input":{"profile_id":profile_id,"name":"Reviewer","description":"Review changes","client":client,"model":"p/one"}}),
            json!({"action":"list"}),
            json!({"action":"update","input":{"profile_id":profile_id,"name":"Editor"}}),
        ] {
            let (status, body) = call(command).await;
            assert_eq!(status, StatusCode::OK, "{profile_id}: {body}");
        }
        let show = json!({"action":"show","input":target});
        let (status, body) = call(show.clone()).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["data"]["profile"]["profile_id"], profile_id);
        assert_eq!(body["data"]["profile"]["name"], "Editor");
        assert_eq!(
            call(json!({"action":"delete","input":target})).await.0,
            StatusCode::OK
        );
        assert_eq!(call(show).await.0, StatusCode::NOT_FOUND);
    }
    sqlx::query("UPDATE bot_topics SET status='archived' WHERE id='topic'")
        .execute(&db)
        .await
        .unwrap();
    for token in ["Bearer pst_v1_topic", "Bearer pst_v1_helper"] {
        for command in [
            json!({"action":"list"}),
            refresh.clone(),
            json!({"action":"delete","input":{"profile_id":"topic-reviewer"}}),
        ] {
            let (status, body) = profile_tool(&app, Some(("authorization", token)), command).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        }
    }
}

async fn saved_catalog(db: &sqlx::SqlitePool) -> Value {
    let saved: String = sqlx::query_scalar(
        "SELECT model_catalog FROM agent_clients WHERE client_type='pi' AND client_key='default'",
    )
    .fetch_one(db)
    .await
    .unwrap();
    serde_json::from_str(&saved).unwrap()
}

#[tokio::test]
async fn only_explicit_refresh_replaces_the_catalog_used_for_profile_writes() {
    let (app, db, root, _env) = profile_fixture().await;
    let call = |command| profile_tool(&app, Some(("authorization", "Bearer test-token")), command);
    let client = json!({"client_type":"pi","client_key":"default"});
    assert_eq!(request(&app, "pi/default", true).await.0, StatusCode::OK);
    sqlx::query(
        "UPDATE agent_clients SET model_catalog = json_set(
            model_catalog, '$.models[0].id', 'p/old', '$.models[1].id', 'p/other'
        ) WHERE client_type='pi' AND client_key='default'",
    )
    .execute(&db)
    .await
    .unwrap();
    let old = saved_catalog(&db).await;
    let (status, live) = call(json!({"action":"models","input":{"client":client}})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(live["data"]["models"][0]["id"], "p/one");
    assert_eq!(saved_catalog(&db).await, old);

    let create = json!({"action":"create","input":{"profile_id":"reviewer","name":"Reviewer","description":"Review changes","client":client,"model":"p/one"}});
    assert_eq!(call(create.clone()).await.0, StatusCode::BAD_REQUEST);

    let (status, refreshed) =
        call(json!({"action":"models","input":{"client":client,"refresh":true}})).await;
    assert_eq!(status, StatusCode::OK, "{refreshed}");
    assert_eq!(refreshed["data"], live["data"]);
    assert_eq!(saved_catalog(&db).await["models"], live["data"]["models"]);

    std::fs::write(root.path().join("pi"), "#!/bin/sh\nexit 1\n").unwrap();
    let (status, created) = call(create).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["data"]["profile"]["model"], "p/one");
    let (status, updated) =
        call(json!({"action":"update","input":{"profile_id":"reviewer","model":"p/two"}})).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["data"]["profile"]["model"], "p/two");
}

#[tokio::test]
async fn failed_profile_models_refresh_preserves_the_saved_catalog() {
    let (app, db, root, _env) = profile_fixture().await;
    assert_eq!(request(&app, "pi/default", true).await.0, StatusCode::OK);
    let old = saved_catalog(&db).await;
    std::fs::write(root.path().join("pi"), "#!/bin/sh\nexit 1\n").unwrap();
    let (status, body) = profile_tool(
        &app,
        Some(("authorization", "Bearer test-token")),
        json!({"action":"models","input":{"client":{"client_type":"pi","client_key":"default"},"refresh":true}}),
    ).await;
    assert!(!status.is_success(), "{body}");
    assert_eq!(saved_catalog(&db).await, old);
}

#[tokio::test]
async fn profile_crud_uses_catalog_models_and_preserves_omitted_fields() {
    let (app, db, root, _env) = profile_fixture().await;
    let target = json!({"profile_id":"reviewer"});
    let client = json!({"client_type":"pi","client_key":"default"});
    let input = json!({"profile_id":"reviewer","name":"Reviewer","description":"Review changes","client":client,"model":"p/one","system_prompt":"Review carefully"});
    let create = json!({"action":"create","input":input});
    let call = |command| profile_tool(&app, Some(("authorization", "Bearer test-token")), command);
    let (status, clients) = call(json!({"action":"clients"})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(clients["data"]["clients"].as_array().unwrap().len(), 1);
    assert_eq!(clients["data"]["clients"][0]["client"], "pi/default");
    let (_, catalog) = call(json!({"action":"models","input":{"client":client}})).await;
    assert_eq!(catalog["data"]["models"][0]["id"], "p/one");
    sqlx::query("UPDATE agent_clients SET model_catalog = 'unreadable' WHERE client_type = 'pi'")
        .execute(&db)
        .await
        .unwrap();
    for (key, value) in [
        ("description", json!(" ")),
        ("description", Value::Null),
        ("profile_id", json!("invalid ID")),
        ("model", json!("missing")),
    ] {
        let mut invalid = create.clone();
        invalid["input"][key] = value;
        assert_eq!(call(invalid).await.0, StatusCode::BAD_REQUEST);
    }
    // The missing-model check above warmed the catalog. Further saves must work offline.
    std::fs::remove_file(root.path().join("pi")).unwrap();
    let (status, created) = call(create.clone()).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(call(create).await.0, StatusCode::CONFLICT);
    let (_, shown) = call(json!({"action":"show","input":target})).await;
    assert_eq!(
        shown["data"],
        json!({"profile": {
            "profile_id": "reviewer",
            "name": "Reviewer",
            "description": "Review changes",
            "client_type": "pi",
            "client_key": "default",
            "model": "p/one",
            "reasoning_effort": null,
            "use_yolo": false,
            "system_prompt": "Review carefully",
            "builtin": false,
            "updated_at": created["data"]["profile"]["updated_at"],
        }})
    );
    let (_, list) = call(json!({"action":"list"})).await;
    let summary = list["data"]["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|profile| profile["profile_id"] == "reviewer")
        .unwrap();
    assert_eq!(summary["available"], true);
    assert_eq!(summary["has_system_prompt"], true);
    assert!(summary.get("system_prompt").is_none());
    let patch = |fields: Value| {
        let mut input = target.clone();
        input
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        call(json!({"action":"update","input":input}))
    };
    for fields in [
        json!({}),
        json!({"client":client}),
        json!({"model":"missing"}),
        json!({"description":"a","clear_description":true}),
    ] {
        assert_eq!(patch(fields).await.0, StatusCode::BAD_REQUEST);
    }
    let (status, changed) = patch(json!({"model":"p/two"})).await;
    assert_eq!(status, StatusCode::OK);
    let changed = &changed["data"]["profile"];
    assert_eq!(changed["model"], "p/two");
    for field in [
        "name",
        "description",
        "system_prompt",
        "client_type",
        "client_key",
    ] {
        assert_eq!(changed[field], created["data"]["profile"][field]);
    }
    let (status, changed) =
        patch(json!({"name":"Editor","clear_description":true,"clear_system_prompt":true})).await;
    assert_eq!(status, StatusCode::OK);
    let changed = &changed["data"]["profile"];
    assert_eq!(changed["name"], "Editor");
    assert_eq!(changed["description"], Value::Null);
    assert_eq!(changed["system_prompt"], Value::Null);
    sqlx::query("UPDATE agent_clients SET enabled=0 WHERE client_type='pi'")
        .execute(&db)
        .await
        .unwrap();
    let (_, list) = call(json!({"action":"list"})).await;
    let summary = &list["data"]["profiles"][0];
    assert_eq!(summary["available"], false);
    assert!(
        summary["unavailable_reason"]
            .as_str()
            .is_some_and(|reason| !reason.is_empty())
    );
    assert_eq!(
        call(json!({"action":"delete","input":target})).await.0,
        StatusCode::OK
    );
    for action in ["show", "delete"] {
        assert_eq!(
            call(json!({"action":action,"input":target})).await.0,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(patch(json!({"name":"x"})).await.0, StatusCode::NOT_FOUND);
}
