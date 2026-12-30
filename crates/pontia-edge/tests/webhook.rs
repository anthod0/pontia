mod support;

use axum::{
    body::Body,
    http::{Request, StatusCode},
    response::Response,
};
use http_body_util::BodyExt;
use serde_json::json;
use support::{EDGE_ID, TestEdge, signed_jwt};
use uuid::Uuid;

fn claims(device: Uuid, hook: Uuid) -> serde_json::Value {
    let now = jsonwebtoken::get_current_timestamp();
    json!({"aud":EDGE_ID,"device_id":device,"hook_id":hook,"iat":now,"exp":now+31_536_000})
}

#[tokio::test]
async fn authenticates_before_offline_lookup_and_rejects_ambiguous_credentials() {
    let server = TestEdge::start().await;
    let url = format!("{}/hooks", server.edge_origin);
    let device = Uuid::now_v7();
    let claims = claims(device, Uuid::now_v7());
    let sign = |claims: &serde_json::Value| signed_jwt("pontia-webhook+jwt", claims, &[5; 32]);
    let token = sign(&claims);
    let path = format!("{url}/{token}");
    for req in [
        server.http.post(&url).bearer_auth(&token),
        server.http.post(&path),
    ] {
        let response = req.send().await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(
            !response
                .headers()
                .contains_key("access-control-allow-origin")
        );
    }
    for req in [
        server.http.post(&url),
        server.http.post(&path).bearer_auth(&token),
        server
            .http
            .post(&path)
            .header("authorization", "Basic invalid"),
        server.http.post(&url).bearer_auth(server.token(device)),
        server
            .http
            .post(&url)
            .bearer_auth(signed_jwt("JWT", &claims, &[5; 32])),
        server
            .http
            .post(&url)
            .bearer_auth(signed_jwt("pontia-webhook+jwt", &claims, &[6; 32])),
    ] {
        assert_eq!(req.send().await.unwrap().status(), StatusCode::UNAUTHORIZED);
    }
    for (name, value) in [
        ("aud", json!(Uuid::now_v7())),
        ("hook_id", json!(Uuid::nil())),
        ("device_id", json!(Uuid::new_v4())),
        ("exp", json!(0)),
        ("iat", json!(jsonwebtoken::get_current_timestamp() + 60)),
    ] {
        let mut invalid = claims.clone();
        invalid[name] = value;
        assert_eq!(
            server
                .http
                .post(&url)
                .bearer_auth(sign(&invalid))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        server.http.get(&path).send().await.unwrap().status(),
        StatusCode::METHOD_NOT_ALLOWED
    );
}

#[tokio::test]
async fn forwards_signed_route_raw_bytes_and_custom_headers() {
    let server = TestEdge::start().await;
    let device = Uuid::now_v7();
    let hook = Uuid::now_v7();
    let token = signed_jwt("pontia-webhook+jwt", &claims(device, hook), &[5; 32]);
    let url = format!("{}/hooks", server.edge_origin);
    let _device = server
        .device(device, move |req: Request<Body>| async move {
            assert_eq!(req.uri().to_string(), format!("/webhook/v1/{hook}"));
            assert_eq!(req.headers()["x-hub-signature-256"], "sha256=test");
            assert_eq!(req.headers()["x-github-event"], "push");
            assert_eq!(req.headers()["custom-signature"], "signed");
            assert_eq!(req.headers()["x-webhook-token"], "shared");
            if req.headers().contains_key("custom-sender") {
                assert_eq!(req.headers()["authorization"], "Bearer sender");
            } else {
                assert!(!req.headers().contains_key("authorization"));
            }
            for key in [
                "x-pontia-webhook-authorization",
                "cookie",
                "x-pontia-preview-token",
                "x-webhook-secret",
            ] {
                assert!(!req.headers().contains_key(key));
            }
            assert_eq!(
                req.into_body().collect().await.unwrap().to_bytes().as_ref(),
                b"\xff\x00\r\n"
            );
            Response::builder()
                .status(202)
                .header("set-cookie", "bad")
                .body(Body::empty())
                .unwrap()
        })
        .await;
    for req in [
        server.http.post(&url).bearer_auth(&token),
        server
            .http
            .post(&url)
            .bearer_auth(&token)
            .header("custom-sender", "yes")
            .header("x-pontia-webhook-authorization", "Bearer sender"),
        server
            .http
            .post(format!("{url}/{token}"))
            .header("x-pontia-webhook-authorization", "spoof"),
    ] {
        let response = req
            .header("x-hub-signature-256", "sha256=test")
            .header("x-github-event", "push")
            .header("cookie", "bad")
            .header("x-pontia-preview-token", "bad")
            .header("x-webhook-secret", "bad")
            .header("x-webhook-token", "shared")
            .header("custom-signature", "signed")
            .body(&b"\xff\x00\r\n"[..])
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert!(!response.headers().contains_key("set-cookie"));
    }
    let response = server
        .http
        .post(url)
        .bearer_auth(token)
        .body(vec![0; pontia_tunnel::protocol::MAX_WEBHOOK_BYTES + 1])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
}
