use futures_util::{SinkExt, StreamExt};
use pontia_client_codex::runtime::protocol::Connection;
use serde_json::{Value, json};
use tokio::{
    net::UnixListener,
    time::{Duration, timeout},
};
use tokio_tungstenite::{
    accept_async, accept_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

#[tokio::test]
async fn correlates_out_of_order_responses_and_leaves_questions_to_tui() {
    let root = tempfile::tempdir().unwrap();
    let socket = root.path().join("server.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut wire = accept_async(stream).await.unwrap();
        let init: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(init["method"], "initialize");
        wire.send(Message::Text(
            json!({"id":init["id"],"result":{"userAgent":"pontia/0.156.1","codexHome":"/tmp","platformFamily":"unix","platformOs":"linux"}}).to_string().into(),
        ))
        .await
        .unwrap();
        let initialized: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(initialized["method"], "initialized");
        let first: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        let second: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        wire.send(Message::Text(json!({"id":70,"method":"item/tool/requestUserInput","params":{"threadId":"thread","isBlocking":true}}).to_string().into())).await.unwrap();
        for request in [second, first] {
            wire.send(Message::Text(
                json!({"id":request["id"],"result":{"method":request["method"]}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        }
        // There is no automatic answer, cancellation or denial from the observer.
        assert!(
            timeout(Duration::from_millis(50), wire.next())
                .await
                .is_err()
        );
    });
    let connection = Connection::connect(&socket).await.unwrap();
    let mut events = connection.events.subscribe();
    let (first, second) = tokio::join!(
        connection.call("turn/start", json!({})),
        connection.call("thread/read", json!({}))
    );
    assert_eq!(first.unwrap()["method"], "turn/start");
    assert_eq!(second.unwrap()["method"], "thread/read");
    assert_eq!(
        events.recv().await.unwrap()["method"],
        "item/tool/requestUserInput"
    );
    server.await.unwrap();
}

#[tokio::test]
async fn disconnect_after_sending_input_returns_uncertainty_without_retry() {
    let root = tempfile::tempdir().unwrap();
    let socket = root.path().join("server.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut wire = accept_async(stream).await.unwrap();
        let init: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        wire.send(Message::Text(
            json!({"id":init["id"],"result":{"userAgent":"pontia/0.156.1","codexHome":"/tmp","platformFamily":"unix","platformOs":"linux"}}).to_string().into(),
        ))
        .await
        .unwrap();
        wire.next().await.unwrap().unwrap();
        let input: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(input["method"], "turn/start");
        drop(wire);
        assert!(
            timeout(Duration::from_millis(80), listener.accept())
                .await
                .is_err()
        );
    });
    let connection = Connection::connect(&socket).await.unwrap();
    let error = connection
        .call("turn/start", json!({"input":"hello"}))
        .await
        .unwrap_err();
    assert!(matches!(error, pontia_core::Error::ControlUnknown(_)));
    server.await.unwrap();
    assert!(!connection.is_connected());
}

#[tokio::test]
async fn reasoning_effort_waits_for_the_native_settings_confirmation() {
    let root = tempfile::tempdir().unwrap();
    let socket = root.path().join("server.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let (confirm, confirmed) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut wire = accept_async(stream).await.unwrap();
        let init: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        wire.send(Message::Text(
            json!({"id":init["id"],"result":{"userAgent":"codex/test","codexHome":"/tmp","platformFamily":"unix","platformOs":"linux"}}).to_string().into(),
        ))
        .await
        .unwrap();
        wire.next().await.unwrap().unwrap();
        let request: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(request["method"], "thread/settings/update");
        assert_eq!(
            request["params"],
            json!({"threadId":"thread","effort":"high"})
        );
        wire.send(Message::Text(
            json!({"id":request["id"],"result":{}}).to_string().into(),
        ))
        .await
        .unwrap();
        confirmed.await.unwrap();
        wire.send(Message::Text(
            json!({"method":"thread/settings/updated","params":{"threadId":"thread","threadSettings":{"model":"model","effort":"low"}}}).to_string().into(),
        ))
        .await
        .unwrap();
    });
    let connection = Connection::connect(&socket).await.unwrap();
    let mut events = connection.events.subscribe();
    connection
        .call(
            "thread/settings/update",
            json!({"threadId":"thread","effort":"high"}),
        )
        .await
        .unwrap();
    assert!(matches!(
        events.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Empty)
    ));
    confirm.send(()).unwrap();
    let confirmation = timeout(Duration::from_secs(1), events.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(confirmation["method"], "thread/settings/updated");
    assert_eq!(confirmation["params"]["threadSettings"]["effort"], "low");
    server.await.unwrap();
}

#[tokio::test]
async fn native_rejection_is_distinct_from_an_unconfirmed_request() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("socket");
    let listener = UnixListener::bind(&path).unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut wire = accept_async(stream).await.unwrap();
        let init: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        wire.send(Message::Text(
            json!({"id":init["id"],"result":{"userAgent":"pontia/0.156.1","codexHome":"/tmp","platformFamily":"unix","platformOs":"linux"}}).to_string().into(),
        ))
        .await
        .unwrap();
        wire.next().await.unwrap().unwrap();
        let input: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        wire.send(Message::Text(
            json!({"id":input["id"],"error":{"code":-32000,"message":"Turn is no longer active"}})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    });
    let connection = Connection::connect(&path).await.unwrap();
    let error = connection
        .call("turn/steer", json!({"expectedTurnId":"old"}))
        .await
        .unwrap_err();
    assert!(matches!(error, pontia_core::Error::StateConflict(_)));
    server.await.unwrap();
}

#[tokio::test]
async fn daemon_version_metadata_does_not_gate_control() {
    for user_agent in [
        Some(json!("codex/0.155.1")),
        Some(json!("codex/0.157.0")),
        Some(json!("codex/dev build")),
        Some(json!("custom-daemon")),
        Some(json!("codex/")),
        Some(json!(42)),
        None,
    ] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("socket");
        let listener = UnixListener::bind(&path).unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut wire = accept_async(stream).await.unwrap();
            let init: Value =
                serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap())
                    .unwrap();
            let mut metadata =
                json!({"codexHome":"/tmp","platformFamily":"unix","platformOs":"linux"});
            if let Some(user_agent) = user_agent {
                metadata["userAgent"] = user_agent;
            }
            wire.send(Message::Text(
                json!({"id":init["id"],"result":metadata})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
            let initialized: Value =
                serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap())
                    .unwrap();
            assert_eq!(initialized["method"], "initialized");
            let request: Value =
                serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap())
                    .unwrap();
            assert_eq!(request["method"], "thread/read");
            wire.send(Message::Text(
                json!({"id":request["id"],"result":{"thread":{"id":"thread-a"}}})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
        });
        let connection = Connection::connect(&path).await.unwrap();
        let result = connection
            .call("thread/read", json!({"threadId":"thread-a"}))
            .await
            .unwrap();
        assert_eq!(result["thread"]["id"], "thread-a");
        server.await.unwrap();
        connection.close().await;
    }
}

#[tokio::test]
async fn invalid_daemon_metadata_never_receives_control_requests() {
    for metadata in [
        json!({}),
        json!({"userAgent":"codex/0.156.1","codexHome":"relative","platformFamily":"unix","platformOs":"linux"}),
    ] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("socket");
        let listener = UnixListener::bind(&path).unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut wire = accept_async(stream).await.unwrap();
            let init: Value =
                serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap())
                    .unwrap();
            wire.send(Message::Text(
                json!({"id":init["id"],"result":metadata})
                    .to_string()
                    .into(),
            ))
            .await
            .unwrap();
            assert!(!matches!(
                timeout(Duration::from_secs(1), wire.next()).await.unwrap(),
                Some(Ok(Message::Text(_)))
            ));
        });
        assert!(matches!(
            Connection::connect(&path).await,
            Err(pontia_core::Error::Unavailable(_))
        ));
        server.await.unwrap();
    }
}

#[tokio::test]
async fn accepts_single_websocket_frame_larger_than_default_16_mib_limit() {
    let root = tempfile::tempdir().unwrap();
    let socket = root.path().join("large-frame.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let payload_len = 17 * 1024 * 1024;
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let config = WebSocketConfig::default()
            .max_frame_size(None)
            .max_message_size(None);
        let mut wire = accept_async_with_config(stream, Some(config))
            .await
            .unwrap();
        let init: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        wire.send(Message::Text(
            json!({"id":init["id"],"result":{"userAgent":"codex/test","codexHome":"/tmp","platformFamily":"unix","platformOs":std::env::consts::OS}}).to_string().into(),
        ))
        .await
        .unwrap();
        wire.next().await.unwrap().unwrap();
        let resume: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(resume["method"], "thread/resume");
        let large_blob = "A".repeat(payload_len);
        wire.send(Message::Text(
            json!({"id":resume["id"],"result":{"thread":{"id":"thread-large","rollout":large_blob}}})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
        let read: Value =
            serde_json::from_str(wire.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(read["method"], "thread/read");
        wire.send(Message::Text(
            json!({"id":read["id"],"result":{"thread":{"id":"thread-large"}}})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    });

    let connection = Connection::connect(&socket).await.unwrap();
    let resumed = connection
        .call("thread/resume", json!({"threadId":"thread-large"}))
        .await
        .unwrap();
    assert_eq!(resumed["thread"]["id"], "thread-large");
    assert_eq!(
        resumed["thread"]["rollout"].as_str().map(str::len),
        Some(payload_len)
    );
    assert!(connection.is_connected());

    let read = connection
        .call("thread/read", json!({"threadId":"thread-large"}))
        .await
        .unwrap();
    assert_eq!(read["thread"]["id"], "thread-large");
    server.await.unwrap();
    connection.close().await;
}
