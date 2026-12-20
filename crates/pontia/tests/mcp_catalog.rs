use axum::{Json, Router, http::HeaderMap, routing::get};
use serde_json::json;

#[tokio::test]
async fn bot_catalog_prints_only_prefixed_ids_and_status() {
    let root = tempfile::tempdir().unwrap();
    let app = Router::new().route(
        "/local/mcp/catalog",
        get(|headers: HeaderMap| async move {
            assert_eq!(headers["authorization"], "Bearer bot-token");
            Json(json!({"data":[["linear","connected"],["github","available"],["spaceship","available"]]}))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_pontia"))
        .args(["mcp", "catalog"])
        .env("PONTIA_HOME", root.path())
        .env("PONTIA_SESSION_TOKEN", "bot-token")
        .env("PONTIA_BOT_API_ADDR", addr.to_string())
        .output()
        .await
        .unwrap();
    server.abort();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        b"mcp:linear connected\nmcp:github available\nmcp:spaceship available\n"
    );
}

#[tokio::test]
async fn create_declares_secret_slots_and_returns_a_card_reference() {
    let root = tempfile::tempdir().unwrap();
    let app = Router::new()
        .route(
            "/local/mcp/servers",
            axum::routing::post(|Json(input): Json<serde_json::Value>| async move {
                assert_eq!(
                    input["headers"]["Authorization"],
                    json!({"kind":"placeholder"})
                );
                assert_eq!(input["query_secrets"]["key"], json!({"kind":"placeholder"}));
                assert_eq!(input["enabled"], false);
                Json(json!({"data":{"mcp_server":{"id":"mcp_1"}}}))
            }),
        )
        .route(
            "/local/mcp/servers/mcp_1",
            axum::routing::get(|| async {
                Json(json!({"data":{"mcp_server":{"id":"mcp_1","preset_id":"github"}}}))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_pontia"))
        .args([
            "mcp",
            "create",
            "--name",
            "docs",
            "--transport",
            "http",
            "--url",
            "https://example.org",
            "--secret-header",
            "Authorization",
            "--secret-query",
            "key",
            "--json",
        ])
        .env("PONTIA_HOME", root.path())
        .env("PONTIA_SESSION_TOKEN", "bot-token")
        .env("PONTIA_BOT_API_ADDR", addr.to_string())
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let data: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(data["connect_app"], "mcp-server:mcp_1");
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_pontia"))
        .args(["mcp", "get", "mcp_1", "--json"])
        .env("PONTIA_HOME", root.path())
        .env("PONTIA_SESSION_TOKEN", "bot-token")
        .env("PONTIA_BOT_API_ADDR", addr.to_string())
        .output()
        .await
        .unwrap();
    server.abort();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let data: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(data["connect_app"], "mcp:github");
}
