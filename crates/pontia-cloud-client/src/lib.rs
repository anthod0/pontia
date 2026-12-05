use std::{collections::HashMap, path::Path, time::Duration};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{Client, Response, StatusCode, Url};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Deserialize, PartialEq)]
pub struct DeviceHeartbeat {
    pub heartbeat_secs: std::num::NonZeroU32,
    #[serde(default)]
    pub bound_local_bot_ids: Vec<String>,
}

pub fn auth_origin(vars: &HashMap<String, String>) -> Result<Url, String> {
    let origin = pontia_config::auth_origin(vars).map_err(|error| error.to_string())?;
    Url::parse(&origin).map_err(|error| format!("PONTIA_AUTH_ORIGIN is invalid: {error}"))
}

pub fn valid_credential(value: &str) -> bool {
    let Some(value) = value.strip_prefix("ptr_v1_") else {
        return false;
    };
    let Some((session_id, secret)) = value.split_once('_') else {
        return false;
    };
    let valid_session_id = Uuid::parse_str(session_id)
        .is_ok_and(|parsed| parsed.get_version_num() == 7 && parsed.to_string() == session_id);
    let valid_secret = URL_SAFE_NO_PAD
        .decode(secret)
        .is_ok_and(|decoded| decoded.len() == 32 && URL_SAFE_NO_PAD.encode(decoded) == secret);
    valid_session_id && valid_secret
}

#[derive(Deserialize)]
struct StoredCredential<'a> {
    #[serde(borrow)]
    token: &'a str,
}

pub fn saved_token(home: &Path) -> Result<Option<String>, String> {
    let path = home.join("auth.json");
    let contents = match std::fs::read(&path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read the login credential: {error}")),
    };
    let stored = serde_json::from_slice::<StoredCredential<'_>>(&contents)
        .map_err(|_| "invalid saved credential; run `pontia login` again".to_string())?;
    if !valid_credential(stored.token) {
        return Err("invalid saved credential; run `pontia login` again".to_string());
    }
    Ok(Some(stored.token.to_owned()))
}

#[cfg(feature = "docker-e2e")]
pub fn http_client_builder(
    builder: reqwest::ClientBuilder,
) -> Result<reqwest::ClientBuilder, String> {
    let Some(path) = std::env::var_os("PONTIA_DOCKER_E2E_CA_CERT") else {
        return Ok(builder);
    };
    let pem = std::fs::read(path)
        .map_err(|error| format!("failed to read Docker E2E CA certificate: {error}"))?;
    let certificate = reqwest::Certificate::from_pem(&pem)
        .map_err(|error| format!("invalid Docker E2E CA certificate: {error}"))?;
    Ok(builder.add_root_certificate(certificate))
}

#[cfg(not(feature = "docker-e2e"))]
pub fn http_client_builder(
    builder: reqwest::ClientBuilder,
) -> Result<reqwest::ClientBuilder, String> {
    Ok(builder)
}

pub struct CloudClient {
    origin: Url,
    token: String,
    http: Client,
}

#[derive(Debug)]
pub enum RequestError {
    Transport(reqwest::Error),
    Unauthorized(Box<Response>),
    NotFound(Box<Response>),
    RateLimited(Box<Response>),
    HttpError(Box<Response>),
}

impl RequestError {
    pub fn into_response(self) -> Result<Response, reqwest::Error> {
        match self {
            Self::Transport(error) => Err(error),
            Self::Unauthorized(response)
            | Self::NotFound(response)
            | Self::RateLimited(response)
            | Self::HttpError(response) => Ok(*response),
        }
    }
}

impl CloudClient {
    pub fn load(home: &Path, vars: &HashMap<String, String>) -> Result<Option<Self>, String> {
        let Some(token) = saved_token(home)? else {
            return Ok(None);
        };
        Self::new(auth_origin(vars)?, token).map(Some)
    }

    pub fn new(origin: Url, token: String) -> Result<Self, String> {
        let http = http_client_builder(Client::builder())?
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            origin,
            token,
            http,
        })
    }

    pub fn origin(&self) -> &Url {
        &self.origin
    }

    pub fn http(&self) -> &Client {
        &self.http
    }

    pub async fn post_json(
        &self,
        path: &str,
        body: &impl Serialize,
    ) -> Result<Response, RequestError> {
        let mut url = self.origin.clone();
        url.set_path(path);
        self.send(self.http.post(url).json(body)).await
    }

    pub async fn heartbeat(&self, device: Uuid) -> Result<DeviceHeartbeat, RequestError> {
        self.post_json(
            &format!("/api/remote/cowork/devices/{device}/heartbeat"),
            &(),
        )
        .await?
        .json()
        .await
        .map_err(RequestError::Transport)
    }

    fn device_bot_url(&self, device: Uuid, bot: &str) -> Url {
        let mut url = self.origin.clone();
        url.path_segments_mut()
            .expect("HTTP origin")
            .clear()
            .extend([
                "api",
                "remote",
                "cowork",
                "devices",
                &device.to_string(),
                "bots",
                bot,
            ]);
        url
    }

    pub async fn update_bot_status(
        &self,
        device: Uuid,
        bot: &str,
        status: &str,
    ) -> Result<Response, RequestError> {
        let mut url = self.device_bot_url(device, bot);
        url.path_segments_mut().expect("HTTP origin").push("status");
        self.send(
            self.http
                .put(url)
                .json(&serde_json::json!({"work_status": status})),
        )
        .await
    }

    pub async fn update_bot_metadata(
        &self,
        device: Uuid,
        bot: &str,
        metadata: &impl Serialize,
    ) -> Result<Response, RequestError> {
        self.send(
            self.http
                .patch(self.device_bot_url(device, bot))
                .json(metadata),
        )
        .await
    }

    pub async fn delete_bot(&self, device: Uuid, bot: &str) -> Result<Response, RequestError> {
        self.send(self.http.delete(self.device_bot_url(device, bot)))
            .await
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> Result<Response, RequestError> {
        let response = request
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(RequestError::Transport)?;
        match response.status() {
            status if status.is_success() => Ok(response),
            StatusCode::UNAUTHORIZED => Err(RequestError::Unauthorized(Box::new(response))),
            StatusCode::NOT_FOUND => Err(RequestError::NotFound(Box::new(response))),
            StatusCode::TOO_MANY_REQUESTS => Err(RequestError::RateLimited(Box::new(response))),
            _ => Err(RequestError::HttpError(Box::new(response))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, http::HeaderMap, routing::post};

    #[tokio::test]
    async fn posts_authenticated_heartbeat_and_isolates_http_and_transport_failures() {
        let device = Uuid::now_v7();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().route(
            &format!("/api/remote/cowork/devices/{device}/heartbeat"),
            post(|headers: HeaderMap| async move {
                let auth = headers["authorization"].to_str().unwrap();
                let code = auth.strip_prefix("Bearer ").unwrap().parse().unwrap();
                (StatusCode::from_u16(code).unwrap(), Json(serde_json::json!({"heartbeat_secs": 60, "lease_ttl_secs": 180, "active": true})))
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        for code in [200, 401, 404, 429] {
            let client = CloudClient::new(origin.parse().unwrap(), code.to_string()).unwrap();
            assert_eq!(
                client
                    .heartbeat(device)
                    .await
                    .ok()
                    .map(|h| (h.heartbeat_secs.get(), h.bound_local_bot_ids)),
                (code == 200).then(|| (60, Vec::new()))
            );
        }
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
        let client = CloudClient::new(origin.parse().unwrap(), "200".into()).unwrap();
        assert!(client.heartbeat(device).await.is_err());
    }

    #[test]
    fn loads_saved_credentials_and_configured_origin() {
        let dir = tempfile::tempdir().unwrap();
        let vars = HashMap::from([("PONTIA_AUTH_ORIGIN".into(), "https://cloud.example".into())]);
        let path = dir.path().join("auth.json");
        assert!(CloudClient::load(dir.path(), &vars).unwrap().is_none());
        std::fs::write(&path, r#"{"token":"invalid"}"#).unwrap();
        assert!(CloudClient::load(dir.path(), &vars).is_err());
        let token = format!(
            "ptr_v1_0199791c-6600-7000-8000-000000000001_{}",
            URL_SAFE_NO_PAD.encode([7u8; 32])
        );
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({"token":token})).unwrap(),
        )
        .unwrap();
        let client = CloudClient::load(dir.path(), &vars).unwrap().unwrap();
        assert_eq!(client.origin().as_str(), "https://cloud.example/");
        assert_eq!(client.token, token);
    }

    #[tokio::test]
    async fn classifies_rejections_and_preserves_their_bodies() {
        use axum::extract::Path;
        let app = Router::new().route(
            "/{status}",
            post(|Path(status): Path<u16>| async move {
                (StatusCode::from_u16(status).unwrap(), "reason")
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = CloudClient::new(origin, "token".into()).unwrap();
        for code in [401, 404, 429, 503] {
            let error = client.post_json(&code.to_string(), &()).await.unwrap_err();
            assert!(matches!(
                (code, &error),
                (401, RequestError::Unauthorized(_))
                    | (404, RequestError::NotFound(_))
                    | (429, RequestError::RateLimited(_))
                    | (503, RequestError::HttpError(_))
            ));
            let response = error.into_response().unwrap();
            assert_eq!(response.status().as_u16(), code);
            assert_eq!(response.text().await.unwrap(), "reason");
        }
    }
}
