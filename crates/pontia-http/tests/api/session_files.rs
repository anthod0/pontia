use super::common::test_app::TestApp;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn fixture() -> TestApp {
    let app = TestApp::new().await;
    sqlx::query("INSERT INTO sessions (session_id, client_type, state) VALUES ('s', 'generic', 'idle'), ('other', 'generic', 'idle')")
        .execute(&app.db).await.unwrap();
    app
}

async fn path_content(
    app: &TestApp,
    session: &str,
    path: &std::path::Path,
    authenticated: bool,
) -> axum::response::Response {
    let mut url = reqwest::Url::parse(&format!(
        "http://localhost/api/v1/sessions/{session}/files/content"
    ))
    .unwrap();
    url.query_pairs_mut()
        .append_pair("path", path.to_str().unwrap());
    let mut request = Request::builder().uri(&url.as_str()["http://localhost".len()..]);
    if authenticated {
        request = request.header("Authorization", "Bearer test-token");
    }
    crate::common::http::router(app.state.clone())
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn path_download_reads_current_file_without_creating_events() {
    let app = fixture().await;
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("报告 #1.txt");
    let mut etags = Vec::new();
    for bytes in [b"original".as_slice(), b"updated"] {
        std::fs::write(&path, bytes).unwrap();
        let response = path_content(&app, "s", &path, true).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()["content-length"],
            bytes.len().to_string()
        );
        assert!(
            response.headers()["content-disposition"]
                .to_str()
                .unwrap()
                .starts_with("attachment; filename*=UTF-8''")
        );
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        assert_eq!(response.headers()["cache-control"], "no-store");
        let etag = response.headers()["etag"].to_str().unwrap().to_owned();
        assert!(etag.starts_with(&format!("W/\"{}-", bytes.len())));
        etags.push(etag);
        assert_eq!(
            response.into_body().collect().await.unwrap().to_bytes(),
            bytes
        );
    }
    assert_ne!(etags[0], etags[1]);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM events")
        .fetch_one(&app.db)
        .await
        .unwrap();
    assert_eq!(count, 0);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        path_content(&app, "s", &path, true).await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn path_download_streams_a_five_mibibyte_preview_without_truncation() {
    let app = fixture().await;
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("preview.bin");
    let content = vec![17; 5 * 1024 * 1024];
    std::fs::write(&path, &content).unwrap();

    let response = path_content(&app, "s", &path, true).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()["content-length"],
        content.len().to_string()
    );
    assert_eq!(
        response.into_body().collect().await.unwrap().to_bytes(),
        content
    );
}

#[tokio::test]
async fn path_download_requires_authentication_session_and_absolute_regular_file_within_size_limit()
{
    let app = fixture().await;
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("report.txt");
    let file = std::fs::File::create(&path).unwrap();
    assert_eq!(
        path_content(&app, "s", &path, false).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        path_content(&app, "missing", &path, true).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        path_content(&app, "s", std::path::Path::new("relative.txt"), true)
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        path_content(&app, "s", workspace.path(), true)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    file.set_len((1 << 30) + 1).unwrap();
    assert_eq!(
        path_content(&app, "s", &path, true).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

#[tokio::test]
async fn path_download_resolves_symlinks_and_rejects_non_regular_files() {
    let app = fixture().await;
    let workspace = tempfile::tempdir().unwrap();
    let target = workspace.path().join("target");
    let path = workspace.path().join("link");
    std::fs::write(&target, b"linked file").unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    let response = path_content(&app, "s", &path, true).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.into_body().collect().await.unwrap().to_bytes(),
        &b"linked file"[..]
    );
    let socket_path = workspace.path().join("socket");
    let _socket = std::os::unix::net::UnixListener::bind(&socket_path).unwrap();
    assert_ne!(
        path_content(&app, "s", &socket_path, true).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn path_download_types_only_recognized_images() {
    let app = fixture().await;
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("图片.svg");
    for (bytes, media_type) in [
        (b"BM".as_slice(), "image/bmp"),
        (b"\0\0\x01\0".as_slice(), "image/x-icon"),
        (b"\0\0\0 ftypavif".as_slice(), "image/avif"),
        (b"\x89PNG\r\n\x1a\nimage".as_slice(), "image/png"),
        (b"<svg onload='alert(1)'/>", "application/octet-stream"),
    ] {
        std::fs::write(&path, bytes).unwrap();
        let response = path_content(&app, "s", &path, true).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["content-type"], media_type);
    }
}

#[tokio::test]
async fn path_head_reports_size_and_type_without_a_body() {
    let app = fixture().await;
    let workspace = tempfile::tempdir().unwrap();
    let path = workspace.path().join("chart.png");
    std::fs::write(&path, b"\x89PNG\r\n\x1a\nimage bytes").unwrap();
    let modified = path
        .metadata()
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let expected_etag = format!("W/\"19-{}\"", modified.as_nanos());
    let head = |path: std::path::PathBuf| {
        let mut url =
            reqwest::Url::parse("http://localhost/api/v1/sessions/s/files/content").unwrap();
        url.query_pairs_mut()
            .append_pair("path", path.to_str().unwrap());
        crate::common::http::router(app.state.clone()).oneshot(
            Request::builder()
                .method("HEAD")
                .uri(&url.as_str()["http://localhost".len()..])
                .header("Authorization", "Bearer test-token")
                .body(Body::empty())
                .unwrap(),
        )
    };
    let get = path_content(&app, "s", &path, true).await;
    assert_eq!(get.headers()["etag"], expected_etag);
    let response = head(path.clone()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-length"], "19");
    assert_eq!(response.headers()["content-type"], "image/png");
    assert_eq!(response.headers()["etag"], expected_etag);
    assert!(
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .is_empty()
    );
    std::fs::remove_file(&path).unwrap();
    assert_eq!(head(path).await.unwrap().status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn path_download_forbids_configured_pontia_home() {
    let app = fixture().await;
    let file = app.pontia_home().path().join("private.txt");
    std::fs::write(&file, b"private").unwrap();
    assert_eq!(
        path_content(&app, "s", &file, true).await.status(),
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn markdown_images_allow_unregistered_and_external_paths() {
    use std::{fs, os::unix::fs::symlink};
    let app = fixture().await;
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let root = base.join("workspace");
    fs::create_dir_all(root.join("docs")).unwrap();
    let doc = root.join("docs/page.md");
    fs::write(&doc, "![photo](../photo.png)").unwrap();
    let png = b"\x89PNG\r\n\x1a\n";
    fs::write(root.join("photo.png"), png).unwrap();
    fs::write(root.join("fake.png"), "<svg/>").unwrap();
    fs::write(base.join("outside.png"), png).unwrap();
    fs::write(base.join("outside.md"), "").unwrap();
    symlink(&base, root.join("escape")).unwrap();
    sqlx::query("INSERT INTO workspaces (workspace_id, canonical_path, display_path) VALUES ('w', ?, 'test')")
        .bind(root.to_str().unwrap()).execute(&app.db).await.unwrap();
    sqlx::query("UPDATE sessions SET workspace_ref = ?, workspace_id = CASE WHEN session_id = 's' THEN 'w' END")
        .bind(root.to_str().unwrap()).execute(&app.db).await.unwrap();

    let request = async |session: &str, document: &std::path::Path, path: &str, auth: bool| {
        let mut url = reqwest::Url::parse(&format!(
            "http://localhost/api/v1/sessions/{session}/files/markdown-image"
        ))
        .unwrap();
        url.query_pairs_mut()
            .append_pair("document", document.to_str().unwrap())
            .append_pair("path", path);
        let mut req = Request::builder().uri(url.path().to_owned() + "?" + url.query().unwrap());
        if auth {
            req = req.header("Authorization", "Bearer test-token");
        }
        crate::common::http::router(app.state.clone())
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
    };
    let image = root.join("photo.png");
    let absolute = image.to_str().unwrap();
    for path in ["../photo.png", absolute] {
        let response = request("s", &doc, path, true).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["content-type"], "image/png");
        assert_eq!(
            response.into_body().collect().await.unwrap().to_bytes(),
            png.as_slice()
        );
    }
    assert_eq!(
        request("s", &doc, absolute, false).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        request("missing", &doc, absolute, true).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        request("other", &doc, absolute, true).await.status(),
        StatusCode::OK
    );
    for path in [
        "../../outside.png",
        "../escape/outside.png",
        base.join("outside.png").to_str().unwrap(),
    ] {
        assert_eq!(
            request("s", &doc, path, true).await.status(),
            StatusCode::OK
        );
    }
    for document in [root.join("escape/outside.md"), base.join("outside.md")] {
        assert_eq!(
            request("s", &document, absolute, true).await.status(),
            StatusCode::OK
        );
    }
    assert_eq!(
        request("s", &image, absolute, true).await.status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request("s", &doc, "../fake.png", true).await.status(),
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    fs::write(root.join("diagram.svg"), "<svg/>").unwrap();
    let svg = request("s", &doc, "../diagram.svg", true).await;
    assert_eq!(svg.headers()["content-type"], "image/svg+xml");
    assert_eq!(svg.headers()["x-content-type-options"], "nosniff");
    assert!(
        svg.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("attachment")
    );
    let file = fs::OpenOptions::new().write(true).open(image).unwrap();
    file.set_len(25 * 1024 * 1024).unwrap();
    assert_eq!(
        request("s", &doc, "../photo.png", true).await.status(),
        StatusCode::OK
    );
    file.set_len(25 * 1024 * 1024 + 1).unwrap();
    assert_eq!(
        request("s", &doc, "../photo.png", true).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

#[tokio::test]
async fn inspect_requires_session_access_and_returns_directory_or_file() {
    use serde_json::{Value, json};
    let app = fixture().await;
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    let child = path.join("z.zip");
    let file = path.join("a #1");
    std::fs::create_dir(&child).unwrap();
    std::fs::write(&file, b"\x89PNG\r\n\x1a\n").unwrap();
    std::fs::write(path.join(".env"), "hidden").unwrap();
    std::os::unix::fs::symlink(path.join(".env"), path.join("alias")).unwrap();
    let inspect = |session: &str, path: &std::path::Path, auth: bool| {
        let mut url = reqwest::Url::parse(&format!(
            "http://localhost/api/v1/sessions/{session}/files/inspect"
        ))
        .unwrap();
        url.query_pairs_mut()
            .append_pair("path", path.to_str().unwrap());
        let mut request = Request::builder().uri(&url.as_str()["http://localhost".len()..]);
        if auth {
            request = request.header("Authorization", "Bearer test-token");
        }
        crate::common::http::router(app.state.clone()).oneshot(request.body(Body::empty()).unwrap())
    };
    for (session, target, auth, status) in [
        ("s", path, false, StatusCode::UNAUTHORIZED),
        ("missing", path, true, StatusCode::NOT_FOUND),
        (
            "s",
            std::path::Path::new("relative"),
            true,
            StatusCode::BAD_REQUEST,
        ),
        ("s", &path.join("alias"), true, StatusCode::OK),
    ] {
        assert_eq!(
            inspect(session, target, auth).await.unwrap().status(),
            status
        );
    }
    for (target, expected) in [
        (
            path,
            json!({"kind":"directory","entries":[{"name":"z.zip","path":child,"kind":"directory"},{"name":".env","path":path.join(".env"),"kind":"file"},{"name":"a #1","path":file,"kind":"file"},{"name":"alias","path":path.join("alias"),"kind":"file"}],"truncated":false}),
        ),
        (
            &child,
            json!({"kind":"directory","entries":[],"truncated":false}),
        ),
        (
            &file,
            json!({"kind":"file","media_type":"image/png","binary":true}),
        ),
    ] {
        let response = inspect("s", target, true).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let body = response.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), expected);
    }
}
