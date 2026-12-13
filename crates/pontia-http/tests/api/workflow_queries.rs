use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use pontia_workflow::repository::{CreateWorkflowNodeRecord, CreateWorkflowRecord};
use serde_json::Value;
use tower::ServiceExt;

use crate::common::test_app::TestApp;

fn node(id: &str, step_index: i64, phase: &str, title: &str) -> CreateWorkflowNodeRecord {
    CreateWorkflowNodeRecord {
        node_id: id.to_string(),
        workflow_id: "wf_observe".to_string(),
        node_key: id.to_string(),
        depends_on: if step_index > 0 {
            vec!["node_a".to_string()]
        } else {
            vec![]
        },
        step_index,
        phase: phase.to_string(),
        title: title.to_string(),
        instructions: "Observe it".to_string(),
        execution_profile_id: None,
    }
}

async fn get(app: &TestApp, uri: &str) -> (StatusCode, Value) {
    let response = app
        .router()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(header::AUTHORIZATION, "Bearer test-token")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    let status = response.status();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).expect("JSON response"),
    )
}

#[tokio::test]
async fn external_workflow_context_returns_active_node_details() {
    let mut clients = crate::common::clients::clients();
    clients.register(pontia_client_acp::registration());
    let app = TestApp::builder().clients(clients).build().await;
    let mut current = node("node_context", 0, "Build", "Implement");
    current.instructions = "Implement the requested change.".to_string();
    current.execution_profile_id = Some("writer".to_string());
    app.workflows
        .clone()
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("origin".into()),
                workflow_id: "wf_observe".to_string(),
                title: "Context workflow".to_string(),
                cwd: app.workspace().path().display().to_string(),
                state: "running".to_string(),
            },
            vec![current],
        )
        .await
        .expect("create workflow");
    sqlx::raw_sql(
        r#"INSERT INTO agent_profiles(profile_id,name,client_type,client_key,model)
           VALUES ('writer','Technical writer','codex','default','profile-model');
           INSERT INTO sessions(session_id,client_type,state,metadata)
           VALUES ('session_context','acp','busy','{"acp_agent_id":"grok","model":"grok-4.1"}');"#,
    )
    .execute(&app.db)
    .await
    .expect("create node execution configuration");
    app.workflows
        .bind_node_session("node_context", "session_context")
        .await
        .expect("bind node session");
    let (status, body) = get(&app, "/api/v1/workflows/wf_observe/context").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let context = &body["data"]["context"];
    assert_eq!(context["workflow"]["workflow_id"], "wf_observe");
    assert_eq!(context["workflow"]["initiator_session_id"], "origin");
    assert_eq!(
        context["active_nodes"][0]["instructions"],
        "Implement the requested change."
    );
    assert_eq!(context["active_nodes"][0]["id"], "node_context");
    assert_eq!(context["active_nodes"][0]["node_id"], "node_context");
    assert_eq!(context["workflow"]["active_node_ids"][0], "node_context");
    assert_eq!(context["workflow"]["nodes"][0]["id"], "node_context");
    assert_eq!(
        context["workflow"]["nodes"][0]["instructions"],
        "Implement the requested change."
    );
    assert_eq!(
        context["workflow"]["nodes"][0]["execution_profile_id"],
        "writer"
    );
    assert_eq!(
        context["workflow"]["nodes"][0]["execution_profile_name"],
        "Technical writer"
    );
    assert_eq!(context["workflow"]["nodes"][0]["client_type"], "acp");
    assert_eq!(context["workflow"]["nodes"][0]["client_key"], "grok");
    assert_eq!(context["workflow"]["nodes"][0]["model"], "grok-4.1");
    assert_eq!(
        context["workflow"]["nodes"][0]["depends_on"],
        serde_json::json!([])
    );
}

#[tokio::test]
async fn external_workflow_context_resolves_builtin_profile_details() {
    let app = TestApp::new().await;
    let mut current = node("node_builtin", 0, "Build", "Implement");
    current.execution_profile_id = Some("pi".to_string());
    app.workflows
        .clone()
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("origin".into()),
                workflow_id: "wf_observe".into(),
                title: "Built-in profile".into(),
                cwd: app.workspace().path().display().to_string(),
                state: "pending".into(),
            },
            vec![current],
        )
        .await
        .expect("create workflow");

    let (status, body) = get(&app, "/api/v1/workflows/wf_observe/context").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let node = &body["data"]["context"]["workflow"]["nodes"][0];
    assert_eq!(node["execution_profile_name"], "Pi");
    assert_eq!(node["client_type"], "pi");
    assert_eq!(node["client_key"], "default");
    assert_eq!(node["model"], Value::Null);
}

#[tokio::test]
async fn failed_workflow_context_identifies_the_failed_and_cancelled_nodes() {
    let app = TestApp::new().await;
    let mut second = node("node_b", 1, "Build", "Second branch");
    second.depends_on.clear();
    app.workflows
        .clone()
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("origin".into()),
                workflow_id: "wf_observe".into(),
                title: "Failed workflow".into(),
                cwd: app.workspace().path().display().to_string(),
                state: "running".into(),
            },
            vec![node("node_a", 0, "Build", "First branch"), second],
        )
        .await
        .expect("create workflow");
    sqlx::query(
        "INSERT INTO sessions(session_id, client_type, state, application_id) VALUES
         ('session_a', 'generic', 'busy', 'workflow'),
         ('session_b', 'generic', 'busy', 'workflow')",
    )
    .execute(&app.db)
    .await
    .expect("create sessions");
    app.workflows
        .bind_node_session("node_a", "session_a")
        .await
        .expect("bind first node");
    app.workflows
        .bind_node_session("node_b", "session_b")
        .await
        .expect("bind second node");
    app.workflows
        .fail_unfinished_workflow_node(
            "wf_observe",
            "node_a",
            &pontia_core::domain::FailureInfo::from_message("first branch failed"),
        )
        .await
        .expect("fail workflow");

    let (status, body) = get(&app, "/api/v1/workflows/wf_observe/context").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let context = &body["data"]["context"];
    assert_eq!(
        context["workflow"]["active_node_ids"],
        serde_json::json!(["node_a"])
    );
    assert_eq!(context["active_nodes"][0]["id"], "node_a");
    assert_eq!(context["active_nodes"][0]["status"], "failed");
    assert_eq!(context["workflow"]["nodes"][0]["status"], "failed");
    assert_eq!(
        context["workflow"]["nodes"][0]["failure_message"],
        "first branch failed"
    );
    assert_eq!(
        context["workflow"]["failure"]["summary"],
        "first branch failed"
    );
    assert_eq!(
        context["workflow"]["nodes"][0]["failure"],
        context["workflow"]["failure"]
    );
    assert_eq!(context["workflow"]["nodes"][1]["status"], "cancelled");
}

#[tokio::test]
async fn invalid_legacy_phase_returns_a_context_conflict() {
    let app = TestApp::new().await;
    app.workflows
        .clone()
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("origin".into()),
                workflow_id: "wf_observe".to_string(),
                title: "Legacy workflow".to_string(),
                cwd: app.workspace().path().display().to_string(),
                state: "pending".to_string(),
            },
            vec![node("node_a", 0, "", "Legacy")],
        )
        .await
        .expect("create legacy workflow");

    let (status, body) = get(&app, "/api/v1/workflows/wf_observe/context").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "state_conflict");
}

#[tokio::test]
async fn workflow_list_filters_by_bot_and_initiating_session() {
    let app = TestApp::new().await;
    sqlx::raw_sql(
        "INSERT INTO workflows
         (workflow_id,title,cwd,state,initiator_session_id,target_kind,target_application_id,target_id)
         VALUES
         ('wf_alpha_a','Alpha A','/work','running','session_a','application','bot','alpha'),
         ('wf_alpha_b','Alpha B','/work','paused','session_b','application','bot','alpha'),
         ('wf_topic','Topic','/work','running','session_t','application','bot_topic','alpha:t'),
         ('wf_sibling','Sibling','/work','running','session_s','application','bot_topic','alpha:s'),
         ('wf_beta_a','Beta A','/work','running','session_a','application','bot','beta');
         INSERT INTO workflow_nodes
         (node_id,workflow_id,node_key,depends_on,step_index,phase,title,instructions,completed_at)
         VALUES
         ('node_alpha_a','wf_alpha_a','build','[]',0,'Build','Build','Work',NULL),
         ('node_alpha_b','wf_alpha_b','review','[]',0,'Review','Review','Work',NULL),
         ('node_beta_a','wf_beta_a','plan','[]',0,'Plan','Plan','Work',CURRENT_TIMESTAMP);",
    )
    .execute(&app.db)
    .await
    .unwrap();

    let (status, body) = get(&app, "/api/v1/workflows?bot_id=alpha").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["workflows"].as_array().unwrap().len(), 2);
    assert_eq!(body["data"]["workflows"][0]["workflow_id"], "wf_alpha_b");
    assert_eq!(body["data"]["workflows"][1]["current_phase_name"], "Build");

    let (status, body) = get(&app, "/api/v1/workflows?bot_id=alpha&topic_id=t").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["workflows"].as_array().unwrap().len(), 1);
    assert_eq!(body["data"]["workflows"][0]["workflow_id"], "wf_topic");

    let (status, body) = get(&app, "/api/v1/workflows?bot_id=alpha&session_id=session_a").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["workflows"].as_array().unwrap().len(), 1);
    assert_eq!(body["data"]["workflows"][0]["workflow_id"], "wf_alpha_a");
    assert_eq!(body["data"]["workflows"][0]["agent_total_count"], 1);
}

#[tokio::test]
async fn session_workflow_relationship_distinguishes_initiators_and_agent_nodes() {
    let app = TestApp::new().await;
    sqlx::raw_sql(
        "INSERT INTO sessions(session_id, client_type, state) VALUES
         ('ordinary', 'generic', 'idle'),
         ('origin', 'generic', 'idle'),
         ('agent', 'generic', 'busy')",
    )
    .execute(&app.db)
    .await
    .expect("create sessions");
    app.workflows
        .create_definition(
            CreateWorkflowRecord {
                initiator_session_id: Some("origin".into()),
                workflow_id: "wf_observe".into(),
                title: "Related workflow".into(),
                cwd: app.workspace().path().display().to_string(),
                state: "running".into(),
            },
            vec![node("node_a", 0, "Build", "Build")],
        )
        .await
        .expect("create workflow");
    app.workflows
        .bind_node_session("node_a", "agent")
        .await
        .expect("bind Agent Node Session");

    let (status, body) = get(&app, "/api/v1/sessions/ordinary/workflow").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["workflow"]["has_related_workflows"], false);
    assert_eq!(body["data"]["workflow"]["agent_node"], Value::Null);

    let (status, body) = get(&app, "/api/v1/sessions/origin/workflow").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["workflow"]["has_related_workflows"], true);
    assert_eq!(body["data"]["workflow"]["agent_node"], Value::Null);

    let (status, body) = get(&app, "/api/v1/sessions/agent/workflow").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["workflow"]["has_related_workflows"], true);
    assert_eq!(
        body["data"]["workflow"]["agent_node"],
        serde_json::json!({"workflow_id":"wf_observe", "node_id":"node_a"})
    );

    let (status, body) = get(&app, "/api/v1/sessions/missing/workflow").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn workflow_list_returns_node_statuses() {
    let app = TestApp::new().await;
    sqlx::raw_sql(
        "INSERT INTO workflows
         (workflow_id,title,cwd,state,initiator_session_id,target_kind,target_id)
         VALUES
         ('wf_running','Running','/work','running','origin','session','origin'),
         ('wf_blocked','Blocked','/work','blocked','origin','session','origin'),
         ('wf_failed','Failed','/work','failed','origin','session','origin');
         INSERT INTO sessions(session_id,client_type,state,application_id)
         VALUES ('session_waiting','generic','waiting_for_interaction','workflow');
         INSERT INTO workflow_nodes
         (node_id,workflow_id,node_key,depends_on,step_index,phase,title,instructions,session_id,completed_at,blocked_reason,failure_message)
         VALUES
         ('node_done','wf_running','done','[]',0,'Plan','Plan','Work',NULL,CURRENT_TIMESTAMP,NULL,NULL),
         ('node_waiting','wf_running','waiting','[\"done\"]',1,'Build','Build','Work','session_waiting',NULL,NULL,NULL),
         ('node_pending','wf_running','pending','[\"waiting\"]',2,'Review','Review','Work',NULL,NULL,NULL,NULL),
         ('node_blocked','wf_blocked','blocked','[]',0,'Build','Build','Work',NULL,NULL,'placeholder',NULL),
         ('node_failed','wf_failed','failed','[]',0,'Test','Test','Work',NULL,NULL,NULL,'placeholder');",
    )
    .execute(&app.db)
    .await
    .expect("create workflow list fixtures");
    let (status, body) = get(&app, "/api/v1/workflows?session_id=origin").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let workflows = body["data"]["workflows"].as_array().expect("workflows");
    let workflow = |id: &str| {
        workflows
            .iter()
            .find(|workflow| workflow["workflow_id"] == id)
            .unwrap_or_else(|| panic!("missing {id}"))
    };
    let running = workflow("wf_running");
    assert_eq!(running.get("origin"), Some(&Value::Null));
    assert_eq!(running["agent_completed_count"], 1);
    assert_eq!(running["agent_active_count"], 1);
    assert_eq!(running["agent_total_count"], 3);
    assert_eq!(running["current_phase_name"], "Build");
    assert_eq!(
        running["node_statuses"],
        serde_json::json!([
            {"id": "done", "node_id": "node_done", "status": "completed"},
            {"id": "waiting", "node_id": "node_waiting", "status": "waiting_for_interaction"},
            {"id": "pending", "node_id": "node_pending", "status": "pending"}
        ])
    );
    assert_eq!(
        workflow("wf_blocked")["node_statuses"][0]["status"],
        "blocked"
    );
    assert_eq!(
        workflow("wf_failed")["node_statuses"][0]["status"],
        "failed"
    );
}

#[tokio::test]
async fn scheduled_workflow_exposes_origin_in_list_and_context() {
    let app = TestApp::new().await;
    sqlx::raw_sql(
        "INSERT INTO workflows(workflow_id,title,cwd,state,origin_application_id,origin_ref)
         VALUES ('wf_nightly','Nightly','/work','pending','schedule','nightly-slot');
         INSERT INTO workflow_nodes(node_id,workflow_id,node_key,step_index,phase,title,instructions)
         VALUES ('node_a','wf_nightly','build',0,'Build','Build','Build it');"
    ).execute(&app.db).await.unwrap();
    let (status, list) = get(&app, "/api/v1/workflows").await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let (status, context) = get(&app, "/api/v1/workflows/wf_nightly/context").await;
    assert_eq!(status, StatusCode::OK, "{context}");
    for workflow in [
        &list["data"]["workflows"][0],
        &context["data"]["context"]["workflow"],
    ] {
        assert_eq!(workflow.get("initiator_session_id"), Some(&Value::Null));
        assert_eq!(
            workflow["origin"],
            serde_json::json!({"application_id":"schedule", "reference":"nightly-slot"})
        );
    }
}
