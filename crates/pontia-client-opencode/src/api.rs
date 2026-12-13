use pontia_core::{Error, Result};
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};
use url::Url;

const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct Client {
    probe_http: reqwest::Client,
    http: reqwest::Client,
    stream_http: reqwest::Client,
    base: Url,
    password: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ServerInfo {
    pub version: String,
    pub pid: u32,
    #[serde(default)]
    pub urls: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ApiError {
    pub status: Option<StatusCode>,
    pub message: String,
    pub timed_out: bool,
}

#[derive(Clone, Debug)]
pub struct MessagePage {
    pub data: Vec<Value>,
    pub next: Option<String>,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

impl Client {
    pub fn new(url: &str, password: Option<String>) -> Result<Self> {
        let mut base = Url::parse(url).map_err(|error| {
            Error::Unavailable(format!("invalid OpenCode service URL: {error}"))
        })?;
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        let stream_http = reqwest::Client::builder()
            .connect_timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|error| Error::Unavailable(error.to_string()))?;
        Ok(Self {
            probe_http: reqwest::Client::builder()
                .connect_timeout(PROBE_TIMEOUT)
                .timeout(PROBE_TIMEOUT)
                .build()
                .map_err(|error| Error::Unavailable(error.to_string()))?,
            http: reqwest::Client::builder()
                .connect_timeout(REQUEST_TIMEOUT)
                .timeout(REQUEST_TIMEOUT)
                .build()
                .map_err(|error| Error::Unavailable(error.to_string()))?,
            stream_http,
            base,
            password,
        })
    }

    pub async fn info(&self) -> Result<ServerInfo> {
        let request = self
            .request(&self.probe_http, Method::GET, "api/info")
            .map_err(|error| Error::Unavailable(error.to_string()))?;
        let response = self.send(request).await.map_err(|error| {
            Error::Unavailable(format!("OpenCode service probe failed: {error}"))
        })?;
        serde_json::from_value(response).map_err(|error| {
            Error::Unavailable(format!(
                "OpenCode service returned invalid /api/info: {error}"
            ))
        })
    }

    pub async fn create_session(&self, body: Value) -> std::result::Result<Value, ApiError> {
        self.json_result(Method::POST, "api/session", Some(body))
            .await
    }

    pub async fn session(&self, native: &str) -> Result<Option<Value>> {
        match self
            .json_result(Method::GET, &format!("api/session/{native}"), None)
            .await
        {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.status == Some(StatusCode::NOT_FOUND) => Ok(None),
            Err(error) => Err(Error::Unavailable(error.to_string())),
        }
    }

    pub async fn active_sessions(&self) -> Result<BTreeMap<String, Value>> {
        let value = self.json(Method::GET, "api/session/active", None).await?;
        serde_json::from_value(value)
            .map_err(|error| Error::Unavailable(format!("invalid active sessions: {error}")))
    }

    pub async fn set_environment(
        &self,
        native: &str,
        variables: &BTreeMap<String, String>,
    ) -> Result<()> {
        self.no_content(
            Method::PUT,
            &format!("api/session/{native}/environment"),
            Some(json!({"variables":variables})),
        )
        .await
    }

    pub async fn set_instructions(&self, native: &str, value: Value) -> Result<()> {
        self.no_content(
            Method::PUT,
            &format!("api/experimental/session/{native}/instructions/entries/pontia"),
            Some(json!({"value":value})),
        )
        .await
    }

    pub async fn prompt(&self, native: &str, body: Value) -> std::result::Result<Value, ApiError> {
        self.json_result(
            Method::POST,
            &format!("api/session/{native}/prompt"),
            Some(body),
        )
        .await
    }

    pub async fn interrupt(&self, native: &str) -> std::result::Result<bool, ApiError> {
        let value = self
            .json_result(
                Method::POST,
                &format!("api/session/{native}/interrupt"),
                None,
            )
            .await?;
        value["interrupted"]
            .as_bool()
            .ok_or_else(|| ApiError::invalid("interrupt response has no interrupted flag"))
    }

    pub async fn messages(&self, native: &str) -> Result<Vec<Value>> {
        let mut messages = Vec::new();
        let mut cursor = None;
        let mut seen = std::collections::HashSet::new();
        loop {
            let page = self.message_page(native, cursor.as_deref()).await?;
            messages.extend(page.data);
            let Some(next) = page.next else {
                break;
            };
            if !seen.insert(next.clone()) {
                return Err(Error::Unavailable(
                    "OpenCode repeated the message history cursor".into(),
                ));
            }
            cursor = Some(next);
        }
        Ok(messages)
    }

    async fn message_page(&self, native: &str, cursor: Option<&str>) -> Result<MessagePage> {
        let query = {
            let mut serializer = url::form_urlencoded::Serializer::new(String::new());
            serializer.append_pair("limit", "200");
            if let Some(cursor) = cursor {
                serializer.append_pair("cursor", cursor);
            } else {
                serializer.append_pair("order", "asc");
            }
            serializer.finish()
        };
        let request = self
            .request(
                &self.http,
                Method::GET,
                &format!("api/session/{native}/message?{query}"),
            )
            .map_err(|error| Error::Unavailable(error.to_string()))?;
        let value = self
            .send_response(request)
            .await
            .map_err(|error| Error::Unavailable(error.to_string()))?;
        let data = value["data"].as_array().cloned().ok_or_else(|| {
            Error::Unavailable("OpenCode message response has no data array".into())
        })?;
        Ok(MessagePage {
            data,
            next: value["cursor"]["next"].as_str().map(str::to_owned),
        })
    }

    pub async fn fork_session(
        &self,
        native: &str,
        before: Option<&str>,
    ) -> std::result::Result<Value, ApiError> {
        let mut body = json!({});
        if let Some(before) = before {
            body["before"] = json!(before);
        }
        self.json_result(
            Method::POST,
            &format!("api/session/{native}/fork"),
            Some(body),
        )
        .await
    }

    pub async fn models(&self, directory: &str) -> Result<Vec<Value>> {
        self.location_list("api/model", directory).await
    }

    pub(crate) async fn reload(&self) -> Result<()> {
        self.no_content(Method::POST, "api/location/reload", None)
            .await
    }

    pub async fn default_model(&self, directory: &str) -> Result<Value> {
        self.location_json("api/model/default", directory).await
    }

    pub async fn integrations(&self, directory: &str) -> Result<Vec<Value>> {
        self.location_list("api/integration", directory).await
    }

    pub async fn providers(&self, directory: &str) -> Result<Vec<Value>> {
        self.location_list("api/provider", directory).await
    }

    pub async fn connect_key(&self, integration: &str, directory: &str, body: Value) -> Result<()> {
        self.location_no_content(
            Method::POST,
            &format!(
                "api/integration/{}/connect/key",
                encode_segment(integration)
            ),
            directory,
            Some(body),
        )
        .await
    }

    pub async fn start_oauth(
        &self,
        integration: &str,
        directory: &str,
        body: Value,
    ) -> Result<Value> {
        self.location_json_result(
            Method::POST,
            &format!(
                "api/integration/{}/connect/oauth",
                encode_segment(integration)
            ),
            directory,
            Some(body),
        )
        .await
    }

    pub async fn complete_oauth(
        &self,
        integration: &str,
        attempt: &str,
        directory: &str,
        code: &str,
    ) -> Result<()> {
        self.location_no_content(
            Method::POST,
            &format!(
                "api/integration/{}/connect/oauth/{}/complete",
                encode_segment(integration),
                encode_segment(attempt),
            ),
            directory,
            Some(json!({"code":code})),
        )
        .await
    }

    pub async fn cancel_oauth(
        &self,
        integration: &str,
        attempt: &str,
        directory: &str,
    ) -> Result<()> {
        self.location_no_content(
            Method::DELETE,
            &format!(
                "api/integration/{}/connect/oauth/{}",
                encode_segment(integration),
                encode_segment(attempt),
            ),
            directory,
            None,
        )
        .await
    }

    pub async fn remove_credential(&self, credential: &str) -> Result<()> {
        self.no_content(
            Method::DELETE,
            &format!("api/credential/{}", encode_segment(credential)),
            None,
        )
        .await
    }

    pub async fn set_model(&self, native: &str, model: Value) -> Result<()> {
        self.no_content(
            Method::POST,
            &format!("api/session/{native}/model"),
            Some(json!({"model":model})),
        )
        .await
    }

    pub async fn compact(&self, native: &str) -> Result<()> {
        self.no_content(
            Method::POST,
            &format!("api/session/{native}/compact"),
            Some(json!({})),
        )
        .await
    }

    pub async fn permission_requests(&self, directory: &str) -> Result<Vec<Value>> {
        self.location_list("api/permission/request", directory)
            .await
    }

    pub async fn reply_permission(
        &self,
        native: &str,
        request: &str,
        decision: &str,
        message: Option<&str>,
    ) -> Result<()> {
        let mut body = json!({"decision":decision});
        if let Some(message) = message {
            body["message"] = json!(message);
        }
        self.no_content(
            Method::POST,
            &format!("api/session/{native}/permission/{request}/reply"),
            Some(body),
        )
        .await
    }

    pub async fn forms(&self, directory: &str) -> Result<Vec<Value>> {
        self.location_list("api/form", directory).await
    }

    pub async fn reply_form(&self, native: &str, form: &str, answer: Value) -> Result<()> {
        self.no_content(
            Method::POST,
            &format!("api/session/{native}/form/{form}/reply"),
            Some(json!({"answer":answer})),
        )
        .await
    }

    pub async fn cancel_form(&self, native: &str, form: &str, message: &str) -> Result<()> {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("message", message)
            .finish();
        self.no_content(
            Method::DELETE,
            &format!("api/session/{native}/form/{form}?{query}"),
            None,
        )
        .await
    }

    pub async fn event_stream(&self) -> std::result::Result<reqwest::Response, ApiError> {
        self.open_stream("api/event").await
    }

    pub async fn log_stream(
        &self,
        native: &str,
        after: u64,
    ) -> std::result::Result<reqwest::Response, ApiError> {
        self.open_stream(&format!(
            "api/experimental/session/{native}/log?after={after}"
        ))
        .await
    }

    async fn open_stream(&self, path: &str) -> std::result::Result<reqwest::Response, ApiError> {
        let request = self.request(&self.stream_http, Method::GET, path)?;
        let response = request.send().await.map_err(ApiError::transport)?;
        if !response.status().is_success() {
            return Err(ApiError::response(response).await);
        }
        Ok(response)
    }

    async fn json(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value> {
        self.json_result(method, path, body)
            .await
            .map_err(|error| Error::Unavailable(error.to_string()))
    }

    async fn location_list(&self, path: &str, directory: &str) -> Result<Vec<Value>> {
        let value = self.location_json(path, directory).await?;
        value
            .as_array()
            .cloned()
            .ok_or_else(|| Error::Unavailable("OpenCode list response is not an array".into()))
    }

    async fn location_json(&self, path: &str, directory: &str) -> Result<Value> {
        self.location_json_result(Method::GET, path, directory, None)
            .await
    }

    async fn location_json_result(
        &self,
        method: Method,
        path: &str,
        directory: &str,
        body: Option<Value>,
    ) -> Result<Value> {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("location[directory]", directory)
            .finish();
        self.json(method, &format!("{path}?{query}"), body).await
    }

    async fn location_no_content(
        &self,
        method: Method,
        path: &str,
        directory: &str,
        body: Option<Value>,
    ) -> Result<()> {
        self.location_json_result(method, path, directory, body)
            .await
            .map(drop)
    }

    async fn json_result(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> std::result::Result<Value, ApiError> {
        let mut request = self.request(&self.http, method, path)?;
        if let Some(body) = body {
            request = request.json(&body);
        }
        self.send(request).await
    }

    async fn no_content(&self, method: Method, path: &str, body: Option<Value>) -> Result<()> {
        self.json_result(method, path, body)
            .await
            .map(|_| ())
            .map_err(|error| Error::Unavailable(error.to_string()))
    }

    fn request(
        &self,
        client: &reqwest::Client,
        method: Method,
        path: &str,
    ) -> std::result::Result<reqwest::RequestBuilder, ApiError> {
        let url = self
            .base
            .join(path)
            .map_err(|error| ApiError::invalid(error.to_string()))?;
        let request = client.request(method, url);
        Ok(match &self.password {
            Some(password) => request.basic_auth("opencode", Some(password)),
            None => request,
        })
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> std::result::Result<Value, ApiError> {
        let value = self.send_response(request).await?;
        Ok(value.get("data").cloned().unwrap_or(value))
    }

    async fn send_response(
        &self,
        request: reqwest::RequestBuilder,
    ) -> std::result::Result<Value, ApiError> {
        let response = request.send().await.map_err(ApiError::transport)?;
        if !response.status().is_success() {
            return Err(ApiError::response(response).await);
        }
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(Value::Null);
        }
        response.json().await.map_err(ApiError::transport)
    }
}

fn encode_segment(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

impl ApiError {
    fn invalid(message: impl Into<String>) -> Self {
        Self {
            status: None,
            message: message.into(),
            timed_out: false,
        }
    }

    fn transport(error: reqwest::Error) -> Self {
        Self {
            status: error.status(),
            message: error.to_string(),
            timed_out: error.is_timeout(),
        }
    }

    async fn response(response: reqwest::Response) -> Self {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        Self {
            status: Some(status),
            message: if text.is_empty() {
                format!("OpenCode returned HTTP {status}")
            } else {
                format!("OpenCode returned HTTP {status}: {text}")
            },
            timed_out: false,
        }
    }
}
