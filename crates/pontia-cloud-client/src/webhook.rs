use super::{CloudClient, RequestError};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
struct Route {
    hook_url: String,
}

impl CloudClient {
    pub async fn create_webhook_route(
        &self,
        device: Uuid,
        hook: Uuid,
    ) -> Result<String, RequestError> {
        self.post_json(
            &format!("/api/remote/devices/{device}/webhook-routes"),
            &json!({"action":"create","hook_id":hook}),
        )
        .await?
        .json::<Route>()
        .await
        .map(|route| route.hook_url)
        .map_err(RequestError::Transport)
    }
    pub async fn delete_webhook_route(&self, device: Uuid, hook: Uuid) -> Result<(), RequestError> {
        self.post_json(
            &format!("/api/remote/devices/{device}/webhook-routes"),
            &json!({"action":"delete","hook_id":hook}),
        )
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, http::HeaderMap, routing::post};
    use serde_json::{Value, json};

    #[tokio::test]
    async fn manages_authenticated_webhook_routes() {
        let device = Uuid::now_v7();
        let hook = Uuid::now_v7();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().route(
            &format!("/api/remote/devices/{device}/webhook-routes"),
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    assert_eq!(headers["authorization"], "Bearer credential");
                    assert_eq!(body["hook_id"], hook.to_string());
                    match body["action"].as_str().unwrap() {
                        "create" => Json(json!({"hook_url":"https://cloud.test/api/hooks/demo"})),
                        "delete" => Json(json!({})),
                        _ => panic!("unexpected action"),
                    }
                },
            ),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = CloudClient::new(origin.parse().unwrap(), "credential".into()).unwrap();
        assert_eq!(
            client.create_webhook_route(device, hook).await.unwrap(),
            "https://cloud.test/api/hooks/demo"
        );
        client.delete_webhook_route(device, hook).await.unwrap();
        server.abort();
    }
}
