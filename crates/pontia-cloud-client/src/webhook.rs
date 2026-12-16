use super::{CloudClient, RequestError};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Serialize)]
struct WebhookTokenRequest {
    hook_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    ttl_sec: Option<u64>,
}

#[derive(Deserialize)]
pub struct WebhookToken {
    pub token: String,
    pub edge_id: Uuid,
    pub edge_origin: String,
    pub hook_url: String,
    pub bearer_url: String,
    pub expires_at: String,
}

impl CloudClient {
    pub async fn issue_webhook_token(
        &self,
        device_id: Uuid,
        hook_id: Uuid,
        ttl_sec: Option<u64>,
    ) -> Result<WebhookToken, RequestError> {
        self.post_json(
            &format!("/api/remote/devices/{device_id}/webhook-tokens"),
            &WebhookTokenRequest { hook_id, ttl_sec },
        )
        .await?
        .json()
        .await
        .map_err(RequestError::Transport)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, http::HeaderMap, routing::post};
    use serde_json::{Value, json};

    #[tokio::test]
    async fn issues_authenticated_webhook_tokens_with_optional_ttl() {
        let device = Uuid::now_v7();
        let hook = Uuid::now_v7();
        let edge = Uuid::now_v7();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().route(
            &format!("/api/remote/devices/{device}/webhook-tokens"),
            post(move |headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], "Bearer credential");
                assert_eq!(body["hook_id"], hook.to_string());
                let token = match body.get("ttl_sec") {
                    None => "default",
                    Some(value) if value == 7200 => "custom",
                    _ => panic!("unexpected TTL"),
                };
                Json(json!({
                    "token": token, "edge_id": edge, "edge_origin": "https://edge.example",
                    "hook_url": format!("https://edge.example/hooks/{token}"),
                    "bearer_url": "https://edge.example/hooks", "expires_at": "2027-01-01T00:00:00.000Z"
                }))
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = CloudClient::new(origin.parse().unwrap(), "credential".into()).unwrap();
        for (ttl, expected) in [(None, "default"), (Some(7200), "custom")] {
            let result = client.issue_webhook_token(device, hook, ttl).await.unwrap();
            assert_eq!(result.edge_id, edge);
            assert_eq!(result.token, expected);
        }
        server.abort();
    }
}
