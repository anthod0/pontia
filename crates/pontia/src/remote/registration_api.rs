use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};

use super::device_config::uuid_v7;
use super::{Device, Edge};
use crate::login;

pub(super) const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Serialize)]
struct RegistrationRequest<'a> {
    name: &'a str,
    edge_id: &'a str,
    e2e_public_key: &'a str,
    e2e_key_version: u64,
    e2e_key_proof: &'a str,
}

#[derive(Serialize)]
struct DeviceEditRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    handle: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    edge_id: Option<&'a str>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct E2eConfig {
    pub(super) registration_proof_public_key: String,
    pub(super) capability_verification_key: String,
}

pub(super) struct RegistrationApi<'a> {
    pub(super) client: &'a Client,
    pub(super) origin: &'a Url,
    pub(super) credential: &'a str,
}

pub(super) fn remote_client() -> Result<Client, String> {
    let builder = Client::builder().timeout(REQUEST_TIMEOUT);
    // Loopback Cloud fixtures must not route through the host's proxy settings.
    #[cfg(test)]
    let builder = builder.no_proxy();
    login::http_client_builder(builder)?
        .build()
        .map_err(|error| format!("failed to create the remote registration HTTP client: {error}"))
}

pub(super) fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.trim() != name || name.chars().any(char::is_control) {
        return Err("device name must be non-empty and contain no surrounding whitespace or control characters".to_string());
    }
    Ok(())
}

pub(super) fn validate_handle(handle: &str) -> Result<(), String> {
    if !valid_device_handle(handle) || reserved_device_handle(handle) {
        return Err("device handle must be 4 to 48 characters, start with a lowercase ASCII letter, contain only lowercase ASCII letters, numbers, hyphens, or underscores, and not be reserved".to_string());
    }
    Ok(())
}

fn reserved_device_handle(value: &str) -> bool {
    matches!(
        value,
        "about"
            | "account"
            | "accounts"
            | "admin"
            | "api"
            | "assets"
            | "auth"
            | "authorization"
            | "authorize"
            | "billing"
            | "callback"
            | "callbacks"
            | "chat"
            | "connect"
            | "contact"
            | "dashboard"
            | "device"
            | "devices"
            | "docs"
            | "download"
            | "downloads"
            | "edge"
            | "edges"
            | "health"
            | "healthz"
            | "help"
            | "install"
            | "invite"
            | "invites"
            | "legal"
            | "login"
            | "logout"
            | "oauth"
            | "pricing"
            | "privacy"
            | "profile"
            | "profiles"
            | "register"
            | "security"
            | "session"
            | "sessions"
            | "settings"
            | "signin"
            | "signout"
            | "signup"
            | "static"
            | "status"
            | "support"
            | "system"
            | "terms"
            | "user"
            | "users"
            | "verify"
            | "webhook"
            | "webhooks"
            | "workflow"
            | "workflows"
            | "workspace"
            | "workspaces"
    )
}

impl RegistrationApi<'_> {
    pub(super) async fn e2e_config(&self) -> Result<E2eConfig, String> {
        let response = self
            .client
            .get(endpoint(self.origin, "api/remote/e2e-config")?)
            .bearer_auth(self.credential)
            .send()
            .await
            .map_err(|error| uncertain("fetch E2E configuration", error))?;
        if response.status() == StatusCode::UNAUTHORIZED {
            return Err(login_required());
        }
        if !response.status().is_success() {
            return Err(format!(
                "the cloud rejected the E2E configuration request ({})",
                response.status()
            ));
        }
        let config: E2eConfig = response
            .json()
            .await
            .map_err(|_| "the cloud returned invalid E2E configuration".to_string())?;
        if !valid_key(&config.registration_proof_public_key)
            || !valid_key(&config.capability_verification_key)
        {
            return Err("the cloud returned invalid E2E configuration".to_string());
        }
        Ok(config)
    }

    pub(super) async fn unregister_device(&self, device_id: &str) -> Result<(), String> {
        let response = self
            .client
            .delete(endpoint(
                self.origin,
                &format!("api/remote/devices/{device_id}"),
            )?)
            .bearer_auth(self.credential)
            .send()
            .await
            .map_err(|error| uncertain("unregister the device", error))?;
        match response.status() {
            StatusCode::NO_CONTENT | StatusCode::NOT_FOUND => Ok(()),
            StatusCode::UNAUTHORIZED => Err(login_required()),
            StatusCode::CONFLICT => Err(
                "the configured device ID is registered to a different user; refusing to remove it"
                    .to_string(),
            ),
            status => Err(format!(
                "the cloud rejected device unregistration ({status}); the configured device ID was preserved"
            )),
        }
    }

    pub(super) async fn find_device(&self, device_id: &str) -> Result<Option<Device>, String> {
        let response = self
            .client
            .get(endpoint(
                self.origin,
                &format!("api/remote/devices/{device_id}"),
            )?)
            .bearer_auth(self.credential)
            .send()
            .await
            .map_err(|error| uncertain("query device registration", error))?;
        match response.status() {
            StatusCode::OK => parse_device(response, device_id).await.map(Some),
            StatusCode::NOT_FOUND => Ok(None),
            StatusCode::UNAUTHORIZED => Err(login_required()),
            StatusCode::CONFLICT => Err(
                "the configured device ID is already registered to a different user; refusing to replace it"
                    .to_string(),
            ),
            status => Err(format!(
                "the cloud rejected the device registration query ({status}); the configured device ID was preserved"
            )),
        }
    }

    pub(super) async fn edit_device(
        &self,
        device_id: &str,
        name: Option<&str>,
        handle: Option<&str>,
        edge_id: Option<&str>,
    ) -> Result<Device, String> {
        let response = self
            .client
            .patch(endpoint(
                self.origin,
                &format!("api/remote/devices/{device_id}"),
            )?)
            .bearer_auth(self.credential)
            .json(&DeviceEditRequest {
                name,
                handle,
                edge_id,
            })
            .send()
            .await
            .map_err(|error| uncertain("update the device profile", error))?;
        match response.status() {
            StatusCode::OK => parse_device(response, device_id).await,
            StatusCode::UNAUTHORIZED => Err(login_required()),
            StatusCode::NOT_FOUND => Err(
                "the configured remote device is not registered to the logged-in user; run `pontia remote enable`"
                    .to_string(),
            ),
            StatusCode::CONFLICT => {
                let body: serde_json::Value = response.json().await.map_err(|_| "Cloud returned an invalid device update error".to_string())?;
                match body["error"].as_str() {
                    Some("handle_conflict") => Err("the device handle is already in use by another device".into()),
                    Some("edge_not_found") => Err("the selected Edge is no longer available; use `pontia remote edges`".into()),
                    _ => Err("Cloud rejected the device update due to a conflict".into()),
                }
            }
            StatusCode::BAD_REQUEST => {
                Err("the cloud rejected the device name, handle, or Edge".to_string())
            }
            status => Err(format!(
                "the cloud rejected the device profile update ({status}); the result is unknown"
            )),
        }
    }

    pub(super) async fn fetch_edges(&self) -> Result<Vec<Edge>, String> {
        let response = self
            .client
            .get(endpoint(self.origin, "api/remote/edges")?)
            .bearer_auth(self.credential)
            .send()
            .await
            .map_err(|error| uncertain("fetch available edges", error))?;
        if response.status() == StatusCode::UNAUTHORIZED {
            return Err(login_required());
        }
        if !response.status().is_success() {
            return Err(format!(
                "the cloud rejected the available Edge request ({})",
                response.status()
            ));
        }
        let edges: Vec<Edge> = response
            .json()
            .await
            .map_err(|_| "the cloud returned an invalid available Edge list".to_string())?;
        if edges
            .iter()
            .any(|edge| !uuid_v7(&edge.id) || edge.name.is_empty())
        {
            return Err("the cloud returned an invalid available Edge list".to_string());
        }
        Ok(edges)
    }

    pub(super) async fn register_device(
        &self,
        device_id: &str,
        name: &str,
        edge_id: &str,
        e2e_public_key: &str,
        e2e_key_version: u64,
        e2e_key_proof: &str,
    ) -> Result<Device, String> {
        let response = self
            .client
            .put(endpoint(
                self.origin,
                &format!("api/remote/devices/{device_id}"),
            )?)
            .bearer_auth(self.credential)
            .json(&RegistrationRequest {
                name,
                edge_id,
                e2e_public_key,
                e2e_key_version,
                e2e_key_proof,
            })
            .send()
            .await
            .map_err(|error| uncertain("register the device", error))?;
        match response.status() {
            StatusCode::OK | StatusCode::CREATED => parse_device(response, device_id).await,
            StatusCode::UNAUTHORIZED => Err(login_required()),
            StatusCode::CONFLICT => Err(
                "the selected edge is no longer available or the device registration conflicts with an existing device; run the command again to check its status"
                    .to_string(),
            ),
            StatusCode::BAD_REQUEST => {
                Err("the cloud rejected the device registration data".to_string())
            }
            status => Err(format!(
                "the cloud rejected device registration ({status}); the configured device ID was preserved"
            )),
        }
    }
}

async fn parse_device(response: reqwest::Response, expected_id: &str) -> Result<Device, String> {
    let device: Device = response.json().await.map_err(|_| uncertain_result())?;
    if device.id != expected_id
        || !uuid_v7(&device.id)
        || !uuid_v7(&device.edge_id)
        || validate_name(&device.name).is_err()
        || device.edge_name.trim().is_empty()
        || !valid_device_handle(&device.handle)
        || reserved_device_handle(&device.handle)
        || device.e2e_key_version == 0
        || !valid_key(&device.e2e_public_key)
        || !valid_key(&device.capability_verification_key)
    {
        return Err(uncertain_result());
    }
    Ok(device)
}

fn valid_key(value: &str) -> bool {
    URL_SAFE_NO_PAD
        .decode(value)
        .is_ok_and(|bytes| bytes.len() == 32 && URL_SAFE_NO_PAD.encode(bytes) == value)
}

pub(super) fn valid_device_handle(value: &str) -> bool {
    (4..=48).contains(&value.len())
        && value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-".contains(&byte))
}

fn endpoint(origin: &Url, path: &str) -> Result<Url, String> {
    origin
        .join(path)
        .map_err(|error| format!("invalid remote registration endpoint: {error}"))
}

fn uncertain(action: &str, error: reqwest::Error) -> String {
    format!(
        "failed to {action}: {error}; the result is unknown and the configured device ID was preserved"
    )
}

pub(super) fn uncertain_result() -> String {
    "the cloud returned an invalid device registration result; the registration state is unknown and the configured device ID was preserved".to_string()
}

fn login_required() -> String {
    "the login credential is invalid; run `pontia login` again".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_device_handles_used_in_remote_dashboard_urls() {
        assert!(valid_device_handle("office-mac"));
        assert!(valid_device_handle("home_2"));
        assert!(validate_handle("agent-profiles").is_ok());
        assert!(validate_handle("settings").is_err());
        assert!(!valid_device_handle("abc"));
        assert!(!valid_device_handle("Office-Mac"));
        assert!(!valid_device_handle("office/mac"));
    }
}
