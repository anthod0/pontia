use pontia_core::{Error, Result};
use serde::Deserialize;
use std::time::Duration;
use url::Url;

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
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

impl Client {
    pub fn new(url: &str, password: Option<String>) -> Result<Self> {
        let mut base = Url::parse(url).map_err(|error| {
            Error::Unavailable(format!("invalid OpenCode service URL: {error}"))
        })?;
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        Ok(Self {
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(2))
                .timeout(Duration::from_secs(2))
                .build()
                .map_err(|error| Error::Unavailable(error.to_string()))?,
            base,
            password,
        })
    }

    pub async fn info(&self) -> Result<ServerInfo> {
        let url = self
            .base
            .join("api/info")
            .map_err(|error| Error::Unavailable(error.to_string()))?;
        let mut request = self.http.get(url);
        if let Some(password) = &self.password {
            request = request.basic_auth("opencode", Some(password));
        }
        let response = request.send().await.map_err(|error| {
            Error::Unavailable(format!("OpenCode service probe failed: {error}"))
        })?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(Error::Unavailable(format!(
                "OpenCode service probe returned HTTP {}",
                response.status()
            )));
        }
        response.json().await.map_err(|error| {
            Error::Unavailable(format!(
                "OpenCode service returned invalid /api/info: {error}"
            ))
        })
    }
}
