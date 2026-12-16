use super::*;

#[tokio::test]
async fn mcp_negotiates_remote_transports_again_on_resume() {
    let mut h = Harness::new(&[("ACP_MCP", "1")]).await;
    let secret = json!({"kind":"secret","value":"acp-private-marker"});
    for input in [
        json!({"name":"Other","clients":["acp/second"],"transport":"stdio","command":"other"}),
        json!({"name":"Local","clients":["acp/first"],"transport":"stdio","command":"tool","args":["serve"],"env":{"KEY":secret}}),
        json!({"name":"Remote","clients":["acp"],"transport":"http","url":"https://example.org","headers":{"Auth":secret}}),
        json!({"name":"Stream","transport":"sse","url":"https://example.org/events","headers":{"Auth":secret}}),
    ] {
        h.app
            .mcp_servers()
            .save(None, serde_json::from_value(input).unwrap())
            .await
            .unwrap();
    }
    let session = h.create("first").await.unwrap();
    h.app
        .session_commands()
        .terminate_session(&session)
        .await
        .unwrap();
    // A bound session resumes its original agent even if selection metadata changes.
    sqlx::query("UPDATE sessions SET metadata=json_set(metadata,'$.acp_agent_id','second') WHERE session_id=?")
        .bind(&session).execute(&h.app.db()).await.unwrap();
    h.release("enable-sse");
    h.app
        .session_commands()
        .resume_session(&session, h.root.path())
        .await
        .unwrap();
    h.restart().await;
    h.wait_ready(&session, 3).await;
    let frames = h.wire();
    let new = frames
        .iter()
        .find(|f| f["method"] == "session/new")
        .unwrap();
    let servers = &new["params"]["mcpServers"];
    assert_eq!(servers.as_array().unwrap().len(), 2);
    assert_eq!(
        servers[0],
        json!({"name":"Local","command":"tool","args":["serve"],"env":[{"name":"KEY","value":true}]})
    );
    assert_eq!(
        servers[1],
        json!({"name":"Remote","type":"http","url":"https://example.org","headers":[{"name":"Auth","value":true}]})
    );
    let loaded = &frames
        .iter()
        .rev()
        .find(|f| f["method"] == "session/load")
        .unwrap()["params"]["mcpServers"];
    assert_eq!(loaded.as_array().unwrap().len(), 3);
    assert_eq!(loaded[0], servers[0]);
    assert_eq!(loaded[1], servers[1]);
    assert_eq!(
        loaded[2],
        json!({"name":"Stream","type":"sse","url":"https://example.org/events","headers":[{"name":"Auth","value":true}]})
    );
    h.stop().await;
}

#[tokio::test]
async fn exited_history_replays_without_mcp_servers() {
    let h = Harness::new(&[("ACP_MCP", "1")]).await;
    h.app
        .mcp_servers()
        .save(
            None,
            serde_json::from_value(json!({
                "name":"Local","transport":"stdio","command":"tool"
            }))
            .unwrap(),
        )
        .await
        .unwrap();
    let session = h.create("first").await.unwrap();
    read_environment(&h, &session).await;
    h.app
        .session_commands()
        .terminate_session(&session)
        .await
        .unwrap();
    h.evict_history_cache(&session).await;
    let before = h.wire();
    let new = before
        .iter()
        .find(|f| f["method"] == "session/new")
        .unwrap();
    assert_eq!(new["params"]["mcpServers"][0]["name"], "Local");

    assert_eq!(h.history(&session).await.unwrap().items.len(), 2);
    let frames = h.wire();
    let replay = frames[before.len()..]
        .iter()
        .find(|f| f["method"] == "session/load")
        .unwrap();
    assert_eq!(replay["params"]["mcpServers"], json!([]));
    h.stop().await;
}

async fn read_environment(h: &Harness, session: &str) {
    let turn = h
        .app
        .turn_commands()
        .start_turn(session, "end_turn".into(), json!({}))
        .await
        .unwrap()
        .unwrap();
    h.release("update-1");
    h.release("release-1");
    h.wait_turn(session, &turn.turn_id, "completed").await;
}

#[tokio::test]
async fn commands_keep_the_session_environment_after_resume() {
    let h = Harness::new(&[
        ("ACP_READ_SESSION_ENV", "1"),
        ("PONTIA_SESSION_ID", "wrong-configured-session"),
    ])
    .await;
    let mut request: CreateSessionRequest = serde_json::from_value(json!({
        "client_type":"acp","workspace":h.root.path(),"metadata":{"acp_agent_id":"first"}
    }))
    .unwrap();
    request
        .runtime_environment
        .insert("ACP_SESSION_MARKER".into(), "owned-by-session".into());
    let result = h
        .app
        .session_commands()
        .create_session(request)
        .await
        .unwrap();
    let session = result.session.session_id;
    read_environment(&h, &session).await;
    h.app
        .session_commands()
        .terminate_session(&session)
        .await
        .unwrap();
    h.app
        .session_commands()
        .resume_session(&session, h.root.path())
        .await
        .unwrap();
    read_environment(&h, &session).await;
    let markers: Vec<_> = h
        .wire()
        .into_iter()
        .filter(|frame| frame.get("session_environment").is_some())
        .map(|frame| frame["test_marker"].clone())
        .collect();
    assert_eq!(
        markers,
        [json!("owned-by-session"), json!("owned-by-session")]
    );
    let values: Vec<_> = h
        .wire()
        .into_iter()
        .filter_map(|frame| frame.get("session_environment").cloned())
        .collect();
    assert_eq!(values, [json!(session), json!(session)]);
    h.stop().await;
}

#[tokio::test]
async fn commands_use_their_own_session_environment_with_a_shared_agent_and_workspace() {
    let h = Harness::new(&[
        ("ACP_READ_SESSION_ENV", "1"),
        ("ACP_UNIQUE_ID", "1"),
        ("PONTIA_RUNTIME_INSTANCE_ID", "wrong-configured-runtime"),
        ("PONTIA_SESSION_ID", "wrong-configured-session"),
    ])
    .await;
    let a = h.create("first").await.unwrap();
    let b = h.create("first").await.unwrap();
    tokio::join!(read_environment(&h, &a), read_environment(&h, &b));
    let readings: Vec<_> = h
        .wire()
        .into_iter()
        .filter(|frame| frame.get("session_environment").is_some())
        .collect();
    assert_eq!(readings.len(), 2);
    for session in [&a, &b] {
        let binding = pontia_agent_control::AgentBindingService::new(h.app.db())
            .binding_for_session(session)
            .await
            .unwrap()
            .unwrap();
        let [_, native] = identity::decode(&binding.client_session_key).unwrap();
        let reading = readings
            .iter()
            .find(|reading| reading["native"] == native)
            .unwrap();
        assert_eq!(reading["session_environment"], *session);
        let view = h.app.queries().get_session(session).await.unwrap().unwrap();
        assert_eq!(reading["runtime"], view.runtimes[0].runtime_id);
    }
    h.stop().await;
}
