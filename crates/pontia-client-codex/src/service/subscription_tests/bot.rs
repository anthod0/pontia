use super::*;

#[tokio::test]
async fn thread_start_resume_and_turn_start_apply_bot_policy() {
    let fixture = Fixture::create(None, "bot", None).await;
    *fixture.configuration.lock().await = json!({"approval_policy":"never","sandbox_mode":"read-only","mcp_servers":{"test":{"command":"test"}}});
    fixture.dispatch_first_input().await;
    fixture
        .app
        .session_commands()
        .terminate_session(&fixture.session)
        .await
        .unwrap();
    fixture
        .app
        .session_commands()
        .resume_session(&fixture.session, fixture.root.path())
        .await
        .unwrap();
    {
        let requests = fixture.thread_requests.lock().await;
        assert_eq!(requests.len(), 2);
        for (request, method) in requests.iter().zip(["thread/start", "thread/resume"]) {
            assert_eq!(request["method"], method);
            assert_eq!(request["params"]["approvalPolicy"], "untrusted");
            assert_eq!(request["params"]["sandbox"], "danger-full-access");
            let config = &request["params"]["config"];
            assert_eq!(config["approval_policy"], "untrusted");
            assert_eq!(config["sandbox_mode"], "danger-full-access");
            assert_eq!(config["mcp_servers"]["test"]["enabled"], false);
            assert_eq!(
                config["skills.config"],
                json!([{"name":"example","enabled":false}])
            );
        }
    }
    {
        let inputs = fixture.inputs.lock().await;
        assert_eq!(inputs[0]["approvalPolicy"], "untrusted");
        assert_eq!(
            inputs[0]["sandboxPolicy"],
            json!({"type":"dangerFullAccess"})
        );
    }
    fixture.shutdown().await;
}

#[tokio::test]
async fn bot_automatically_decides_only_the_correlated_file_changes() {
    let mut fixture = Fixture::create(None, "bot", None).await;
    fixture.dispatch_first_input().await;
    let (shutdown, observer) = fixture.start_observer().await;
    let inside = json!({"kind":{"type":"add"},"path":"nested/file"});
    let outside = json!({"kind":{"type":"delete"},"path":"../outside"});
    let moved = json!({"kind":{"type":"update","move_path":"../outside"},"path":"original"});
    let renamed = json!({"kind":{"type":"update","move_path":"renamed"},"path":"original"});
    let cases = [
        (json!([inside, renamed]), "accept"),
        (json!([inside, outside]), "decline"),
        (json!([moved]), "decline"),
        (json!([inside, {"kind":{"type":"update"}}]), "decline"),
        (
            json!([{"kind":{"type":"update","move_path":42},"path":"original"}]),
            "decline",
        ),
        (json!([]), "decline"),
        (Value::Null, "decline"),
    ];
    for (id, (changes, decision)) in cases.into_iter().enumerate() {
        if !changes.is_null() {
            fixture.notifications.send(json!({"method":"item/started","params":{
                "threadId":"thread-one","turnId":"turn-one","item":{"id":id.to_string(),"type":"fileChange","changes":changes}
            }})).unwrap();
        }
        assert_decision(
            &mut fixture,
            id,
            "item/fileChange/requestApproval",
            decision,
        )
        .await;
    }
    assert_decision(
        &mut fixture,
        10,
        "item/commandExecution/requestApproval",
        "accept",
    )
    .await;
    assert!(
        fixture
            .app
            .interactions()
            .list(&fixture.session, None, 200, None)
            .await
            .unwrap()
            .interactions
            .is_empty()
    );
    shutdown.send(true).unwrap();
    observer.await.unwrap();
    fixture.shutdown().await;
}

async fn assert_decision(fixture: &mut Fixture, id: usize, method: &str, decision: &str) {
    fixture.notifications.send(json!({"method":method,"id":id,"params":{
        "threadId":"thread-one","turnId":"turn-one","itemId":id.to_string(),"grantRoot":fixture.root.path()
    }})).unwrap();
    let reply = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        fixture.approval_replies.recv(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(reply, json!({"id":id,"result":{"decision":decision}}));
}

#[test]
fn file_change_paths_expire_with_the_item_or_turn_and_are_scoped_to_both() {
    let mut cache = crate::service::interactions::FileChanges::default();
    let mut item = json!({"method":"item/started","params":{
        "threadId":"thread","turnId":"turn","item":{"type":"fileChange","id":"patch",
            "changes":[{"kind":{"type":"update","move_path":"after"},"path":"before"}]}
    }});
    let request = json!({"method":"item/fileChange/requestApproval","params":{
        "threadId":"thread","turnId":"turn","itemId":"patch"
    }});
    cache.observe(&item);
    for key in ["threadId", "turnId", "itemId"] {
        let mut unrelated = request.clone();
        unrelated["params"][key] = json!("other");
        assert!(cache.observe(&unrelated).is_none());
    }
    assert_eq!(
        cache.observe(&request).unwrap(),
        ["before", "after"].map(std::path::PathBuf::from)
    );
    item["method"] = json!("item/completed");
    cache.observe(&item);
    assert!(cache.observe(&request).is_none());
    item["method"] = json!("item/started");
    cache.observe(&item);
    cache.observe(
        &json!({"method":"turn/completed","params":{"threadId":"thread","turn":{"id":"turn"}}}),
    );
    assert!(cache.observe(&request).is_none());
}
