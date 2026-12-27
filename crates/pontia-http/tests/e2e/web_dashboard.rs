use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
    routing::get,
};
use http_body_util::BodyExt;
use tower::ServiceExt;

use pontia_config::DashboardConfig;
use pontia_http::{
    self as http,
    dashboard::{ResolvedDashboard, resolve_dashboard},
};

use crate::common::test_app::TestApp;

async fn test_state_with_dashboard(
    dashboard: ResolvedDashboard,
) -> (http::HttpState, tempfile::TempDir) {
    let (app_state, pontia_home) = TestApp::builder()
        .database_name("dashboard.db")
        .external_api_token(Some("test-token".to_owned()))
        .build_state()
        .await;
    (http::HttpState::new(app_state, dashboard), pontia_home)
}

#[tokio::test]
async fn dashboard_and_preview_shell_have_distinct_embedding_policies() {
    let (_dir, root) = build_local_dashboard("dashboard", "custom.js");
    std::fs::write(root.join("file-preview.htm"), "<iframe sandbox></iframe>").unwrap();
    let (state, _home) = test_state_with_dashboard(ResolvedDashboard::available(root)).await;
    let app = crate::common::http::router(state);
    for (path, frame_options, ancestors) in [
        ("/dashboard", "DENY", "'none'"),
        ("/dashboard/devices", "DENY", "'none'"),
        ("/dashboard/assets/missing.js", "DENY", "'none'"),
        ("/dashboard/file-preview.htm", "SAMEORIGIN", "'self'"),
    ] {
        let response = app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let headers = response.headers();
        assert_eq!(headers["x-frame-options"], frame_options);
        let policy = headers["content-security-policy"].to_str().unwrap();
        assert!(policy.contains(&format!("frame-ancestors {ancestors}")));
        if frame_options == "DENY" {
            // Self-hosted edges may use any HTTPS origin; form posts stay limited to previews.
            assert!(policy.contains("frame-src 'self' http: https: blob:;"));
            assert!(policy.contains("object-src 'none';"));
            assert!(policy.contains("connect-src 'self' https://get.pontia.dev https:;"));
            assert!(policy.contains("media-src 'self' blob:;"));
            assert!(policy.contains("form-action 'self' https:;"));
        } else {
            assert_eq!(
                policy,
                "frame-ancestors 'self'; object-src 'none'; form-action https: http:"
            );
        }
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["referrer-policy"], "strict-origin");
        assert!(
            headers["permissions-policy"]
                .to_str()
                .unwrap()
                .contains("camera=()")
        );
    }
}

#[tokio::test]
async fn dashboard_serves_configured_local_entrypoint() {
    let (_dir, root) = build_local_dashboard("custom dashboard", "custom.js");

    let (state, _pontia_home) =
        test_state_with_dashboard(ResolvedDashboard::available(root.clone())).await;
    let response = crate::common::http::router(state)
        .oneshot(
            Request::builder()
                .uri("/dashboard")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CACHE_CONTROL),
        Some(&header::HeaderValue::from_static("no-cache")),
    );
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    let html = std::str::from_utf8(&body).expect("utf8 html");
    assert!(html.contains("custom dashboard"));

    let (state, _pontia_home) = test_state_with_dashboard(ResolvedDashboard::available(root)).await;
    let response = crate::common::http::router(state)
        .oneshot(
            Request::builder()
                .uri("/dashboard/assets/custom.js")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("asset response");

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn dashboard_serves_files_from_configured_dist_root() {
    let (_dir, root) = build_local_dashboard("custom dashboard", "custom.js");
    let logo_dir = root.join("logo");
    std::fs::create_dir_all(&logo_dir).expect("logo dir");
    std::fs::write(logo_dir.join("mark.png"), b"png-bytes").expect("logo file");

    let (state, _pontia_home) = test_state_with_dashboard(ResolvedDashboard::available(root)).await;
    let response = crate::common::http::router(state)
        .oneshot(
            Request::builder()
                .uri("/dashboard/logo/mark.png")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .expect("content-type");
    assert_eq!(content_type, "image/png");
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    assert_eq!(&body[..], b"png-bytes");
}

#[tokio::test]
async fn dashboard_serves_pwa_files_with_required_headers() {
    let (_dir, root) = build_local_dashboard("custom dashboard", "custom.js");
    std::fs::write(root.join("manifest.webmanifest"), b"{}").expect("manifest");
    std::fs::write(root.join("service-worker.js"), b"// worker").expect("service worker");

    for (path, expected_content_type) in [
        ("manifest.webmanifest", "application/manifest+json"),
        ("service-worker.js", "text/javascript; charset=utf-8"),
    ] {
        let (state, _pontia_home) =
            test_state_with_dashboard(ResolvedDashboard::available(root.clone())).await;
        let response = crate::common::http::router(state)
            .oneshot(
                Request::builder()
                    .uri(format!("/dashboard/{path}"))
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");

        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE),
            Some(&header::HeaderValue::from_static(expected_content_type)),
            "{path}",
        );
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL),
            Some(&header::HeaderValue::from_static("no-cache")),
            "{path}",
        );
    }
}

#[tokio::test]
async fn dashboard_spa_fallback_serves_entrypoint_for_nested_routes() {
    let (_dir, root) = build_local_dashboard("custom dashboard", "custom.js");

    for path in [
        "/dashboard/",
        "/dashboard/overview",
        "/dashboard/chat/example",
    ] {
        let (state, _pontia_home) =
            test_state_with_dashboard(ResolvedDashboard::available(root.clone())).await;
        let response = crate::common::http::router(state)
            .oneshot(
                Request::builder()
                    .uri(path)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");

        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let html = std::str::from_utf8(&body).expect("utf8 html");
        assert!(html.contains("custom dashboard"), "{path}");
    }
}

#[tokio::test]
async fn dashboard_reports_unavailable_remote_without_cache() {
    let (status, message) = request_dashboard(ResolvedDashboard::unavailable(
        "failed to refresh remote dashboard".to_string(),
    ))
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(message.contains("failed to refresh remote dashboard"));
}

#[tokio::test]
async fn missing_dashboard_config_reports_that_dashboard_is_not_configured() {
    let pontia_home = tempfile::tempdir().expect("pontia home");
    let dashboard = resolve_dashboard(&DashboardConfig { source: None }, pontia_home.path()).await;
    let (status, message) = request_dashboard(dashboard).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(message.contains("Dashboard source is not configured"));
}

#[tokio::test]
async fn configured_local_dashboard_without_index_reports_missing_entrypoint() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dashboard = resolve_dashboard(
        &DashboardConfig {
            source: Some(dir.path().display().to_string()),
        },
        dir.path(),
    )
    .await;
    let (status, message) = request_dashboard(dashboard).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(message.contains("dashboard entrypoint not found"));
}

#[tokio::test]
async fn local_dashboard_source_does_not_expand_tilde() {
    let pontia_home = tempfile::tempdir().expect("pontia home");
    let dashboard = resolve_dashboard(
        &DashboardConfig {
            source: Some("~/pontia-dashboard-must-not-expand".to_string()),
        },
        pontia_home.path(),
    )
    .await;
    let (status, message) = request_dashboard(dashboard).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(message.contains("~/pontia-dashboard-must-not-expand/index.html"));
}

#[cfg(unix)]
#[tokio::test]
async fn remote_dashboard_rejects_a_symlinked_pontia_home_before_cache_access() {
    let temp = tempfile::tempdir().expect("temporary filesystem boundary");
    let real_home = temp.path().join("real-pontia-home");
    let linked_home = temp.path().join("linked-pontia-home");
    std::fs::create_dir(&real_home).expect("real Pontia home");
    std::os::unix::fs::symlink(&real_home, &linked_home).expect("Pontia home symlink");

    let dashboard = resolve_dashboard(
        &DashboardConfig {
            source: Some("http://127.0.0.1:9/dashboard.zip".to_string()),
        },
        &linked_home,
    )
    .await;
    let (status, message) = request_dashboard(dashboard).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(message.contains("Pontia home"), "{message}");
    assert!(!real_home.join("cache").exists());
}

#[tokio::test]
async fn remote_dashboard_serves_targz_with_root_directory_entry() {
    let (_dir, root) = build_local_dashboard("release dashboard", "release.js");
    let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let mut archive = tar::Builder::new(encoder);
    archive
        .append_dir_all(".", &root)
        .expect("archive dashboard");
    let bytes = archive
        .into_inner()
        .expect("finish tar")
        .finish()
        .expect("finish gzip");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind archive server");
    let addr = listener.local_addr().expect("local addr");
    let server = tokio::spawn(async move {
        let app = Router::new().route(
            "/pontia-dashboard.tar.gz",
            get(move || {
                let bytes = bytes.clone();
                async move { bytes }
            }),
        );
        axum::serve(listener, app).await.expect("archive server");
    });

    let pontia_home = tempfile::tempdir().expect("pontia home");
    let dashboard = resolve_dashboard(
        &DashboardConfig {
            source: Some(format!("http://{addr}/pontia-dashboard.tar.gz")),
        },
        pontia_home.path(),
    )
    .await;
    server.abort();
    let (state, _pontia_home) = test_state_with_dashboard(dashboard).await;
    let app = crate::common::http::router(state);
    for (url, file) in [
        ("/dashboard", "index.html"),
        ("/dashboard/assets/release.js", "assets/release.js"),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(url)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK, "{url}");
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        assert_eq!(
            &body[..],
            std::fs::read(root.join(file)).expect("source file")
        );
    }
}

#[tokio::test]
async fn remote_dashboard_refreshes_cache_and_falls_back_when_refresh_fails() {
    let archive = build_dashboard_zip("remote dashboard", "remote.js");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind archive server");
    let addr = listener.local_addr().expect("local addr");
    let server = tokio::spawn(async move {
        let app = Router::new().route(
            "/dashboard.zip",
            get(move || {
                let archive = archive.clone();
                async move { ([(header::CONTENT_TYPE, "application/zip")], archive) }
            }),
        );
        axum::serve(listener, app).await.expect("archive server");
    });

    let pontia_home = tempfile::tempdir().expect("pontia home");
    let config = DashboardConfig {
        source: Some(format!("http://{addr}/dashboard.zip")),
    };
    let dashboard = resolve_dashboard(&config, pontia_home.path()).await;
    let html = request_dashboard_html(dashboard).await;
    assert!(html.contains("remote dashboard"));
    assert!(
        pontia_home
            .path()
            .join("cache/dashboard/current/dist/index.html")
            .is_file()
    );

    server.abort();

    let dashboard = resolve_dashboard(&config, pontia_home.path()).await;
    let html = request_dashboard_html(dashboard).await;
    assert!(html.contains("remote dashboard"));
}

async fn request_dashboard_html(dashboard: ResolvedDashboard) -> String {
    let (status, html) = request_dashboard(dashboard).await;
    assert_eq!(status, StatusCode::OK);
    html
}

async fn request_dashboard(dashboard: ResolvedDashboard) -> (StatusCode, String) {
    let (state, _pontia_home) = test_state_with_dashboard(dashboard).await;
    let response = crate::common::http::router(state)
        .oneshot(
            Request::builder()
                .uri("/dashboard")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    let status = response.status();
    let body = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    (
        status,
        std::str::from_utf8(&body).expect("utf8 html").to_string(),
    )
}

fn build_local_dashboard(
    html_text: &str,
    script_name: &str,
) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("custom-dashboard");
    let assets = root.join("assets");
    std::fs::create_dir_all(&assets).expect("assets dir");
    std::fs::write(
        root.join("index.html"),
        format!(
            r#"<html><head><script src="/dashboard/assets/{script_name}"></script></head><body>{html_text}</body></html>"#
        ),
    )
    .expect("index");
    std::fs::write(assets.join(script_name), "console.log('custom');").expect("asset");
    (dir, root)
}

fn build_dashboard_zip(html_text: &str, script_name: &str) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut bytes);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("dist/index.html", options)
            .expect("index entry");
        std::io::Write::write_all(
            &mut zip,
            format!(
                r#"<html><head><script src="/dashboard/assets/{script_name}"></script></head><body>{html_text}</body></html>"#
            )
            .as_bytes(),
        )
        .expect("index body");
        zip.start_file(format!("dist/assets/{script_name}"), options)
            .expect("asset entry");
        std::io::Write::write_all(&mut zip, b"console.log('remote');").expect("asset body");
        zip.finish().expect("finish zip");
    }
    bytes.into_inner()
}
