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

const DASHBOARD: &str = "/api/v1/schedules";
const BASE: &str = "/local/schedules";

#[tokio::test]
async fn old_local_schedule_paths_are_removed() {
    let app = TestApp::new().await;
    let router = app.router();
    for suffix in [
        "",
        "/id",
        "/id/enable",
        "/id/disable",
        "/id/run",
        "/id/runs",
    ] {
        let request = Request::get(format!("/api/v1/local/schedules{suffix}"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            router.clone().oneshot(request).await.unwrap().status(),
            StatusCode::NOT_FOUND,
            "{suffix}"
        );
    }
}

#[tokio::test]
async fn schedules_require_a_valid_bearer_token() {
    let (state, _home) = TestApp::builder().build_state().await;
    let router = crate::common::http::router(state);
    for builder in [
        Request::get(BASE),
        Request::get(BASE).header(header::AUTHORIZATION, "Bearer wrong"),
        Request::get(BASE).header(header::AUTHORIZATION, "Bearer pst_v1_unknown"),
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
    lifecycle(BASE).await;
}

#[tokio::test]
async fn dashboard_schedule_lifecycle_and_execution_session_ownership() {
    lifecycle(DASHBOARD).await;
}

async fn lifecycle(base: &str) {
    let _scope = GenericClientTestScope::new().await;
    let mut generic = client_contract::test_registration();
    generic.configuration = pontia_client_pi::registration().configuration;
    let mut clients = ClientRegistry::default();
    clients.register(generic);
    let app = TestApp::builder().clients(clients).build().await;
    pontia_agent_control::client_contract::seed_model_catalog(
        &app.db,
        "generic",
        "default",
        &["test"],
    )
    .await;
    for (id, name) in [("worker", "Scheduled worker"), ("reviewer", "Reviewer")] {
        app.state
            .control()
            .agent_profiles()
            .create(
                UpsertAgentProfileRequest {
                    profile_id: id.into(),
                    name: name.into(),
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
    }
    let workspace = workspace_id(&app.state).await;
    sqlx::query("UPDATE workspaces SET name='Test workspace' WHERE workspace_id=?")
        .bind(&workspace)
        .execute(&app.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO sessions(session_id,client_type,title,state) VALUES ('parent','generic','Target session','idle')")
        .execute(&app.db).await.unwrap();
    let router = app.router();
    let call = async |method: &str, path: &str, body: Value, status| {
        let req = Request::builder()
            .method(method)
            .uri(
                if path.starts_with("/api/") || path.starts_with("/local/") {
                    path.into()
                } else {
                    format!("{base}{path}")
                },
            )
            .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let (actual, reply) = json_response(router.clone().oneshot(req).await.unwrap()).await;
        assert_eq!(actual, status, "{method} {path}: {reply}");
        reply.get("data").cloned().unwrap_or(reply)
    };
    let ok = StatusCode::OK;
    let create = json!({
        "cron_expr": "* * * * *", "profile_id": "worker", "workspace_id": workspace,
        "prompt": "original", "delivery_target_kind": "session", "delivery_target_id": "parent"
    });
    for mode in ["bot", "memory"] {
        let mut invalid = create.clone();
        invalid["mode"] = json!(mode);
        call("POST", BASE, invalid, StatusCode::BAD_REQUEST).await;
    }
    let id = call("POST", BASE, create, ok).await;
    let path = format!("/{}", id.as_str().unwrap());
    assert_eq!(call("GET", "", Value::Null, ok).await[0]["schedule_id"], id);
    if base == DASHBOARD {
        let listed = &call("GET", "", Value::Null, ok).await[0];
        let detail = call("GET", &path, Value::Null, ok).await;
        for schedule in [listed, &detail] {
            assert_eq!(schedule["target_name"], "Target session");
            assert_eq!(schedule["target_state"], "idle");
            assert_eq!(schedule["profile_name"], "Scheduled worker");
            assert_eq!(schedule["workspace_name"], "Test workspace");
            assert_eq!(schedule["workspace_id"], workspace);
            assert_eq!(schedule["last_run"], Value::Null);
            assert!(schedule["next_run_at"].is_string());
            assert_eq!(
                schedule["device_timezone"],
                pontia_schedule::cron::device_timezone(
                    schedule["next_run_at"].as_str().unwrap().parse().unwrap()
                )
            );
        }
    }
    call("POST", &format!("{path}/disable"), Value::Null, ok).await;
    if base == DASHBOARD {
        let options = call("GET", "/profiles", Value::Null, ok).await;
        assert!(options.as_array().unwrap().contains(&json!({
            "profile_id":"reviewer","name":"Reviewer","client_type":"generic","client_key":"default","model":"test"
        })));
        for invalid in [
            json!({}),
            json!({"profile_id":"reviewer","nodes":[]}),
            json!({"prompt":"  \n"}),
            json!({"prompt":"new","cron_expr":"0 0 * * *"}),
            json!({"prompt":"new","nodes":[]}),
            json!({"nodes":[{"id":"x","instructions":"new"}]}),
        ] {
            call("PATCH", &path, invalid, StatusCode::BAD_REQUEST).await;
        }
        assert_eq!(
            call("GET", &path, Value::Null, ok).await["prompt"],
            "original"
        );
        call("PATCH", &path, json!({"profile_id":"reviewer"}), ok).await;
        let edited = call("GET", &path, Value::Null, ok).await;
        assert_eq!(edited["profile_id"], "reviewer");
        assert_eq!(edited["prompt"], "original");
        call(
            "PATCH",
            &path,
            json!({"profile_id":"worker","prompt":"both"}),
            ok,
        )
        .await;
        let edited = call("GET", &path, Value::Null, ok).await;
        assert_eq!(edited["profile_id"], "worker");
        assert_eq!(edited["prompt"], "both");

        let workflow = call(
            "POST",
            BASE,
            json!({
                "kind":"workflow","cron_expr":"* * * * *","workspace_id":workspace,"disabled":true,
                "delivery_target_kind":"session","delivery_target_id":"parent",
                "workflow_spec":{"title":"Report","nodes":[
                  {"id":"a","phase":"Write","title":"Draft","instructions":"Write","execution_profile_id":"worker"},
                  {"id":"b","phase":"Review","title":"Check","instructions":"Read","execution_profile_id":"worker","depends_on":["a"]}
                ]}
            }),
            ok,
        ).await;
        let workflow_path = format!("/{}", workflow.as_str().unwrap());
        call(
            "PATCH",
            &workflow_path,
            json!({"nodes":[
              {"id":"b","execution_profile_id":"reviewer"},
              {"id":"a","instructions":"Draft"}
            ]}),
            ok,
        )
        .await;
        let nodes = &call("GET", &workflow_path, Value::Null, ok).await["workflow"]["nodes"];
        assert_eq!(nodes[0]["instructions"], "Draft");
        assert_eq!(nodes[0]["execution_profile_id"], "worker");
        assert_eq!(nodes[1]["instructions"], "Read");
        assert_eq!(nodes[1]["execution_profile_name"], "Reviewer");
        call(
            "PATCH",
            &workflow_path,
            json!({"nodes":[
              {"id":"b","execution_profile_id":"worker","instructions":"Publish"}
            ]}),
            ok,
        )
        .await;
        let node = &call("GET", &workflow_path, Value::Null, ok).await["workflow"]["nodes"][1];
        assert_eq!(node["execution_profile_id"], "worker");
        assert_eq!(node["instructions"], "Publish");
        call("DELETE", &workflow_path, Value::Null, ok).await;
    }
    assert_eq!(
        call("PATCH", &path, json!({"prompt":"updated"}), ok).await,
        id
    );
    call(
        "PATCH",
        &format!("{BASE}{path}"),
        json!({"delivery_target_id":"other"}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    let view = call("GET", &path, Value::Null, ok).await;
    let task = if base == BASE {
        &view["schedule"]
    } else {
        &view
    };
    assert_eq!(task["enabled"], false);
    assert_eq!(task["prompt"], "updated");
    assert_eq!(task["delivery_target_id"], "parent");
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
    sqlx::query("INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('ops','Ops','generic','default','test')")
        .execute(&app.db).await.unwrap();
    let bot_schedule = call(
        "POST",
        BASE,
        json!({
            "cron_expr":"* * * * *", "profile_id":"worker", "workspace_id":workspace,
            "prompt":"Bot report", "delivery_target_kind":"bot", "delivery_target_id":"previous"
        }),
        ok,
    )
    .await;
    let bot_path = format!("/{}", bot_schedule.as_str().unwrap());
    let destination = json!({"bot_id":"ops"});
    let transferred = if base == BASE {
        call("PATCH", &bot_path, json!({"destination": destination}), ok).await
    } else {
        call("POST", &format!("{bot_path}/transfer"), destination, ok).await
    };
    assert_eq!(transferred, bot_schedule);
    let record = call("GET", &bot_path, Value::Null, ok).await;
    assert_eq!(
        record.get("schedule").unwrap_or(&record)["delivery_target_id"],
        "ops"
    );
    call("DELETE", &path, Value::Null, ok).await;
    call("GET", &path, Value::Null, StatusCode::NOT_FOUND).await;
    if base == DASHBOARD {
        let ownership = json!({"application_id":"schedule", "schedule_id":id, "scheduled_for":run["scheduled_for"], "device_timezone":run["device_timezone"]});
        let session = call(
            "GET",
            &format!("/api/v1/sessions/{session_id}"),
            Value::Null,
            ok,
        )
        .await;
        assert_eq!(session["session"]["ownership"], ownership);
        let overview = call(
            "GET",
            "/api/v1/sessions/overview?sections=list",
            Value::Null,
            ok,
        )
        .await;
        let sessions = overview["groups"]["list"]["sessions"].as_array().unwrap();
        let owner = |id| {
            sessions
                .iter()
                .find(|s| s["session_id"] == id)
                .unwrap()
                .get("ownership")
        };
        assert_eq!(owner(session_id), Some(&ownership));
        assert_eq!(owner("parent"), Some(&Value::Null));
        let parent = call("GET", "/api/v1/sessions/parent", Value::Null, ok).await;
        assert_eq!(parent["session"].get("ownership"), Some(&Value::Null));
    }
}

#[tokio::test]
async fn dashboard_schedule_routes_require_authentication() {
    let app = TestApp::new().await;
    let router = app.router();
    for (method, path) in [
        ("GET", ""),
        ("GET", "/id"),
        ("PATCH", "/id"),
        ("GET", "/id/runs"),
        ("POST", "/id/run"),
        ("POST", "/id/enable"),
        ("POST", "/id/disable"),
        ("POST", "/id/transfer"),
        ("DELETE", "/id"),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(format!("{DASHBOARD}{path}"))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            router.clone().oneshot(request).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }
}

#[tokio::test]
async fn dashboard_schedule_resolves_builtin_profile_name() {
    use crate::support::http::get_router_json;

    let app = TestApp::new().await;
    sqlx::query(
        "INSERT INTO schedules
         (schedule_id,cron_expr,profile_id,workspace_id,prompt,delivery_target_kind,delivery_target_id,enabled,created_at,updated_at)
         VALUES ('builtin','* * * * *','pi','missing','prompt','session','missing',0,'a','a')",
    )
    .execute(&app.db)
    .await
    .expect("create schedule");

    let (status, body) = get_router_json(app.router(), &format!("{DASHBOARD}/builtin")).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["profile_name"], "Pi");
}

#[tokio::test]
async fn dashboard_bot_target_and_run_history_use_persisted_outcomes() {
    use crate::support::http::get_router_json;
    let app = TestApp::new().await;
    sqlx::raw_sql("
        INSERT INTO bots(bot_id,name,client_type,client_key,model) VALUES ('b','Night watch','generic','default','test');
        INSERT INTO schedules(schedule_id,cron_expr,profile_id,workspace_id,prompt,delivery_target_kind,delivery_target_id,enabled,created_at,updated_at) VALUES ('s','* * * * *','p','w','prompt','bot','b',0,'a','a');
        INSERT INTO sessions(session_id,client_type,state) VALUES
            ('r','generic','busy'), ('c','generic','exited'), ('f','generic','exited'),
            ('i','generic','exited'), ('e','generic','exited');
        INSERT INTO turns(turn_id,session_id,state) VALUES
            ('r','r','running'), ('old','r','completed'), ('c','c','completed'),
            ('f','f','failed'), ('i','i','interrupted');
        UPDATE sessions SET state='error', failure=json_object('category','network','summary','Timed out') WHERE session_id='e';
        UPDATE turns SET failure=json_object('category','quota','summary','Token limit','code','429') WHERE turn_id='f';
        INSERT INTO events(event_id,session_id,turn_id,source,client_type,event_type,occurred_at) VALUES
            ('cs','c','c','test','generic','turn.started','2026-01-01T10:00:00Z'),
            ('ce','c','c','test','generic','turn.completed','2026-01-01T10:00:01.250Z'),
            ('fs','f','f','test','generic','turn.started','2026-01-01T10:00:00Z'),
            ('fe','f','f','test','generic','turn.failed','2026-01-01T10:00:02Z'),
            ('ie','i','i','test','generic','turn.interrupted','2026-01-01T10:00:03Z');
    ").execute(&app.db).await.unwrap();
    for (minute, session) in ["missing", "e", "i", "f", "c", "r"].iter().enumerate() {
        sqlx::query("INSERT INTO schedule_runs(run_id,schedule_id,session_id,scheduled_for,created_at) VALUES (?, 's', ?, ?, 'a')")
            .bind(format!("run-{session}"))
            .bind(session)
            .bind(format!("2026-01-01T10:{minute:02}:00.000Z"))
            .execute(&app.db)
            .await
            .unwrap();
    }
    let read = async |suffix: &str| {
        let (status, body) = get_router_json(app.router(), &format!("{DASHBOARD}/s{suffix}")).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["data"].clone()
    };
    let view = read("").await;
    assert_eq!(view["target_name"], "Night watch");
    assert_eq!(view["target_state"], json!({"kind":"idle"}));
    let runs = read("/runs").await;
    let rows = runs.as_array().unwrap();
    assert_eq!(rows.len(), 6);
    assert_eq!(view["last_run"], rows[0]);
    for (row, (id, status, duration)) in rows.iter().zip([
        ("r", "running", None),
        ("c", "completed", Some(1250)),
        ("f", "failed", Some(2000)),
        ("i", "interrupted", None),
        ("e", "error", None),
        ("missing", "session_unavailable", None),
    ]) {
        assert_eq!(row["session_id"], id);
        assert_eq!(row["status"], status);
        assert_eq!(row.get("duration_ms"), Some(&json!(duration)));
    }
    assert_eq!(rows[4]["failure"]["summary"], "Timed out");
    assert_eq!(rows[2]["failure"]["code"], "429");
    assert_eq!(rows[2]["failure"]["summary"], "Token limit");
    assert_eq!(read("/runs?limit=2").await, json!(&rows[..2]));
    sqlx::query("DELETE FROM bots WHERE bot_id='b'")
        .execute(&app.db)
        .await
        .unwrap();
    let deleted = read("").await;
    assert_eq!(deleted["delivery_target_id"], "b");
    assert_eq!(deleted.get("target_state"), Some(&Value::Null));
    assert_eq!(deleted.get("target_name"), Some(&Value::Null));
}

#[tokio::test]
async fn dashboard_workflow_schedule_resolves_nodes_and_distinguishes_skipped_slots() {
    use crate::support::http::get_router_json;
    let app = TestApp::new().await;
    sqlx::raw_sql(r#"
        INSERT INTO schedules(schedule_id,kind,overlap_policy,cron_expr,workspace_id,workflow_spec,delivery_target_kind,delivery_target_id,enabled,created_at,updated_at)
        VALUES ('s','workflow','skip','* * * * *','w','{"title":"Nightly","nodes":[{"id":"build","title":"Build","phase":"CI","instructions":"Run build","execution_profile_id":"pi"}]}','bot','current',0,'a','a');
        INSERT INTO workflows(workflow_id,title,cwd,state,target_kind,target_application_id,target_id,started_at,completed_at)
        VALUES ('wf_build','Nightly','/work','completed','application','bot_topic','old:review','2026-01-01T00:00:00Z','2026-01-01T00:00:02Z');
        INSERT INTO workflow_nodes(node_id,workflow_id,node_key,step_index,title,instructions,phase,completed_at)
        VALUES ('n','wf_build','build',0,'Build','Run build','CI','2026-01-01T00:00:02Z');
        INSERT INTO schedule_runs(run_id,schedule_id,workflow_id,skip_reason,scheduled_for,created_at) VALUES
            ('build','s','wf_build',NULL,'2026-01-01T00:00:00Z','a'),
            ('skip','s',NULL,'overlap_active','2026-01-01T00:01:00Z','b');
    "#).execute(&app.db).await.unwrap();
    let (status, detail) = get_router_json(app.router(), &format!("{DASHBOARD}/s")).await;
    assert_eq!(status, StatusCode::OK);
    let schedule = &detail["data"];
    assert_eq!(schedule["kind"], "workflow");
    assert_eq!(schedule["overlap_policy"], "skip");
    assert_eq!(schedule["workflow"]["title"], "Nightly");
    assert_eq!(
        schedule["workflow"]["nodes"][0]["execution_profile_name"],
        "Pi"
    );
    assert_eq!(schedule.get("prompt"), Some(&Value::Null));
    let (status, history) = get_router_json(app.router(), &format!("{DASHBOARD}/s/runs")).await;
    assert_eq!(status, StatusCode::OK);
    let skipped = &history["data"][0];
    assert_eq!(schedule["last_run"], *skipped);
    assert_eq!(skipped["status"], "skipped");
    assert_eq!(skipped["skip_reason"], "overlap_active");
    let run = &history["data"][1];
    assert_eq!(run["workflow_id"], "wf_build");
    assert_eq!(
        run["workflow_bot_destination"],
        json!({"bot_id":"old","topic_id":"review"})
    );
    assert_eq!(run["status"], "completed");
    assert_eq!(
        run["workflow_progress"],
        json!({"state":"completed","completed":1,"total":1})
    );
    assert_eq!(run["duration_ms"], 2000);

    let failure = json!({"category":"model","summary":"Context limit reached","retryable":false});
    sqlx::query("UPDATE workflows SET state='failed', failure_message=?, failure=? WHERE workflow_id='wf_build'")
        .bind("Context limit reached").bind(failure.to_string()).execute(&app.db).await.unwrap();
    let (status, history) = get_router_json(app.router(), &format!("{DASHBOARD}/s/runs")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(history["data"][1]["failure"], failure);
    assert_eq!(history["data"][1]["status"], "failed");
    assert_eq!(history["data"][0].get("failure"), Some(&Value::Null));
}

#[tokio::test]
async fn session_bearers_scope_schedules_and_profile_writes() {
    let app = TestApp::new().await;
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES
        ('main','pi','busy','bot','main:owner:00000000-0000-0000-0000-000000000001'),('helper','pi','busy','bot','helper:owner:00000000-0000-0000-0000-000000000001');
        INSERT INTO bots(bot_id,name,client_type,client_key,model,current_session_id) VALUES ('owner','Owner','pi','default','test','main');
        INSERT INTO schedules(schedule_id,cron_expr,profile_id,workspace_id,prompt,delivery_target_kind,delivery_target_id,enabled,created_at,updated_at) VALUES
        ('owned','* * * * *','pi','w','prompt','bot','owner',0,'a','a'),
        ('foreign','* * * * *','pi','w','prompt','bot','other',0,'a','a');").execute(&app.db).await.unwrap();
    let router = app.router();
    let call = async |session: &str, method: &str, path: &str, body: Value| {
        let token: String =
            sqlx::query_scalar("SELECT session_token FROM sessions WHERE session_id=?")
                .bind(session)
                .fetch_one(&app.db)
                .await
                .unwrap();
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        json_response(router.clone().oneshot(request).await.unwrap()).await
    };
    let (status, list) = call("main", "GET", BASE, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["data"].as_array().unwrap().len(), 1);
    assert_eq!(list["data"][0]["schedule_id"], "owned");
    sqlx::raw_sql("INSERT INTO sessions(session_id,client_type,state,application_id,application_ref) VALUES ('topic','pi','busy','bot','topic:owner:t:00000000-0000-0000-0000-000000000002');
        INSERT INTO bot_topics(id,bot_id,title,session_ref) VALUES ('t','owner','Review','topic:owner:t:00000000-0000-0000-0000-000000000002');
        INSERT INTO schedules(schedule_id,cron_expr,profile_id,workspace_id,prompt,delivery_target_kind,delivery_target_id,delivery_topic_id,enabled,created_at,updated_at) VALUES
        ('current','* * * * *','pi','w','prompt','bot','owner','t',0,'a','a'),
        ('sibling','* * * * *','pi','w','prompt','bot','owner','other',0,'a','a');").execute(&app.db).await.unwrap();
    for (session, path) in [("main", "/local/schedules?topic_id=t"), ("topic", BASE)] {
        let (status, list) = call(session, "GET", path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list["data"].as_array().unwrap().len(), 1);
        assert_eq!(list["data"][0]["schedule_id"], "current");
    }
    for (session, destination) in [
        ("topic", json!({"bot_id":"owner"})),
        ("topic", json!({"bot_id":"owner", "topic_id":"other"})),
        ("main", json!({"bot_id":"other"})),
    ] {
        assert_eq!(
            call(
                session,
                "PATCH",
                "/local/schedules/current",
                json!({"destination":destination})
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
    }
    for path in ["/local/schedules/owned", "/local/schedules/sibling"] {
        assert_eq!(
            call("topic", "DELETE", path, Value::Null).await.0,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(call("topic","POST",BASE,json!({"cron_expr":"* * * * *","profile_id":"pi","workspace_id":"w","prompt":"prompt","delivery_target_kind":"bot","delivery_target_id":"owner","delivery_topic_id":"other"})).await.0,StatusCode::FORBIDDEN);
    assert_eq!(
        call("main", "DELETE", "/local/schedules/foreign", Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call("helper", "DELETE", "/local/schedules/owned", Value::Null)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(call("main","POST",BASE,json!({"cron_expr":"* * * * *","profile_id":"pi","workspace_id":"w","prompt":"prompt","delivery_target_kind":"bot","delivery_target_id":"other"})).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        call(
            "helper",
            "POST",
            "/local/profiles",
            json!({"session_id":"main","command":{"action":"delete","input":{"profile_id":"x"}}})
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            "main",
            "POST",
            "/local/profiles",
            json!({"command":{"action":"list"}})
        )
        .await
        .0,
        StatusCode::OK
    );
}
