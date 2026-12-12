use super::{
    common::test_app::TestApp,
    support::http::{get_json, json_response},
};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt};
use tower::ServiceExt;
const COLLECTION: &str = "/api/v1/secrets";

async fn put(
    app: &TestApp,
    name: &str,
    value: &[u8],
    overwrite: bool,
) -> (StatusCode, serde_json::Value) {
    let request = Request::put(format!("{COLLECTION}/{name}?overwrite={overwrite}"))
        .header("Authorization", "Bearer test-token")
        .header("Content-Type", "application/octet-stream")
        .body(Body::from(value.to_vec()))
        .unwrap();
    json_response(app.router().oneshot(request).await.unwrap()).await
}

#[tokio::test]
async fn saves_original_bytes_and_preserves_path_on_confirmed_overwrite() {
    let app = TestApp::new().await;
    let value = b" original\r\nbytes\xff\0\n ";
    let (status, saved) = put(&app, "%20Dev.json%20", value, false).await;
    assert_eq!(status, StatusCode::OK);
    let dir = app.pontia_home().path().join("secrets");
    let path = dir.join("Dev.json");
    assert_eq!(saved["data"]["path"], path.to_str().unwrap());
    assert_eq!(fs::read(&path).unwrap(), value);
    assert_eq!(
        fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(saved["data"]["masked_preview"], "••••");
    assert_eq!(
        put(&app, "dev.JSON", b"replacement-token", false).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(fs::read(&path).unwrap(), value);
    let (status, updated) = put(&app, "dev.JSON", b"replacement-token", true).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["data"]["name"], "Dev.json");
    assert!(updated["data"]["created_at"].is_string());
    assert_eq!(updated["data"]["masked_preview"], "repl••••oken");
    assert_eq!(fs::read(&path).unwrap(), b"replacement-token");
    let (_, list) = get_json(app.state.clone(), COLLECTION).await;
    assert_eq!(list["data"]["secrets"], json!([updated["data"]]));
    let response = app
        .router()
        .oneshot(
            Request::delete("/api/v1/secrets/DEV.json")
                .header("Authorization", "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(json_response(response).await.0, StatusCode::OK);
    assert!(!path.exists());
    assert_eq!(
        get_json(app.state.clone(), COLLECTION).await.1["data"]["secrets"],
        json!([])
    );
}

#[tokio::test]
async fn serializes_competing_creates() {
    let app = TestApp::new().await;
    let dir = app.pontia_home().path().join("secrets");
    let (first, second) = tokio::join!(
        put(&app, "Dev", b"first", false),
        put(&app, "dEV", b"second", false)
    );
    let mut statuses = [first.0, second.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    let (_, list) = get_json(app.state.clone(), COLLECTION).await;
    assert_eq!(list["data"]["secrets"].as_array().unwrap().len(), 1);
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
}

#[tokio::test]
async fn manages_manual_files_and_ignores_hidden_files_and_links() {
    let app = TestApp::new().await;
    let dir = app.pontia_home().path().join("secrets");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Manual");
    fs::write(&path, b"123456789").unwrap();
    fs::write(dir.join(".hidden"), b"hidden").unwrap();
    std::os::unix::fs::symlink(&path, dir.join("Link")).unwrap();
    let (_, list) = get_json(app.state.clone(), COLLECTION).await;
    assert_eq!(list["data"]["secrets"].as_array().unwrap().len(), 1);
    assert_eq!(list["data"]["secrets"][0]["name"], "Manual");
    assert_eq!(list["data"]["secrets"][0]["masked_preview"], "12••••89");
    assert_eq!(
        put(&app, "MANUAL", b"other", false).await.0,
        StatusCode::CONFLICT
    );
    fs::write(&path, b"987654321").unwrap();
    assert_eq!(
        get_json(app.state.clone(), COLLECTION).await.1["data"]["secrets"][0]["masked_preview"],
        "98••••21"
    );
    for (name, status) in [("link", StatusCode::NOT_FOUND), ("manual", StatusCode::OK)] {
        let response = app
            .router()
            .oneshot(
                Request::delete(format!("{COLLECTION}/{name}"))
                    .header("Authorization", "Bearer test-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
    }
    assert!(!path.exists());
    assert!(dir.join("Link").is_symlink());
    assert_eq!(
        get_json(app.state.clone(), COLLECTION).await.1["data"]["secrets"],
        json!([])
    );
}

#[tokio::test]
async fn single_value_requires_auth_and_returns_uncached_original_bytes() {
    let app = TestApp::new().await;
    let value = b"\xef\xbb\xbfline\r\n\xff";
    let dir = app.pontia_home().path().join("secrets");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Dev"), value).unwrap();
    std::os::unix::fs::symlink(dir.join("Dev"), dir.join("Link")).unwrap();
    for (name, authenticated, expected) in [
        ("Dev", false, StatusCode::UNAUTHORIZED),
        ("Link", true, StatusCode::NOT_FOUND),
        ("dEv", true, StatusCode::OK),
    ] {
        let mut request = Request::get(format!("{COLLECTION}/{name}/value"));
        if authenticated {
            request = request.header("Authorization", "Bearer test-token");
        }
        let response = app
            .router()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
        if expected == StatusCode::OK {
            assert_eq!(response.headers()["cache-control"], "no-store");
            assert_eq!(
                axum::body::to_bytes(response.into_body(), 65536)
                    .await
                    .unwrap()
                    .as_ref(),
                value
            );
        }
    }
}

#[tokio::test]
async fn pages_secrets_and_checks_names_outside_the_first_page() {
    let app = TestApp::new().await;
    let dir = app.pontia_home().path().join("secrets");
    fs::create_dir(&dir).unwrap();
    for index in 0..201 {
        fs::write(dir.join(format!("Key{index:03}")), b"value").unwrap();
    }
    let get = |query: &str| {
        let state = app.state.clone();
        let url = format!("{COLLECTION}{query}");
        async move { get_json(state, &url).await }
    };
    let (_, first) = get("").await;
    assert_eq!(first["data"]["secrets"].as_array().unwrap().len(), 50);
    assert_eq!(first["data"]["next_cursor"], "Key049");
    let (_, rest) = get("?cursor=Key049&limit=200").await;
    assert_eq!(rest["data"]["secrets"].as_array().unwrap().len(), 151);
    assert_eq!(rest["data"]["secrets"][0]["name"], "Key050");
    assert_eq!(rest["data"]["next_cursor"], json!(null));
    let (_, matched) = get("?name=kEy200&limit=1").await;
    assert_eq!(matched["data"]["secrets"][0]["name"], "Key200");
    for query in ["?limit=0", "?limit=201", "?limit=-1", "?cursor=.."] {
        assert_eq!(get(query).await.0, StatusCode::BAD_REQUEST);
    }
}
