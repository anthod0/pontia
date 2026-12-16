use crate::auth::{Auth, device, unknown};
use pontia_agent_control::client_contract::auth::{
    AuthAccountInfo, AuthMethodDescriptor, AuthMethodKind, AuthState, ClientAuthStatus,
    StartLoginParams,
};
use pontia_core::{Error, Result};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const DEVICE_AUTH: &str = "grok_device_auth";

pub(super) fn methods() -> Vec<AuthMethodDescriptor> {
    vec![AuthMethodDescriptor {
        id: DEVICE_AUTH.into(),
        label: "Grok Account (Device Code)".into(),
        description: None,
        kind: AuthMethodKind::DeviceCode,
        recommended: true,
        remote_compatible: true,
        start_fields: Vec::new(),
    }]
}

pub(super) fn grok_home(get: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let configured = |name: &str| get(name).filter(|value| !value.is_empty());
    configured("GROK_HOME")
        .map(PathBuf::from)
        .or_else(|| configured("HOME").map(|home| PathBuf::from(home).join(".grok")))
}

// TODO: Directly reading `~/.grok/auth.json` is a temporary workaround for Grok Build 1.x.
// Switch to `grok whoami`, added in 2.0.5, once 2.0 reaches the stable CLI channel and its
// non-interactive behavior is verified.
pub(crate) fn status(vars: &HashMap<String, String>) -> ClientAuthStatus {
    let unknown = |detail: &str| {
        ClientAuthStatus::new(AuthState::Unknown, methods(), true).with_detail(detail)
    };
    let mut status = ClientAuthStatus::new(AuthState::Unauthenticated, methods(), true);
    let Some(home) = grok_home(|key| vars.get(key).cloned()) else {
        return unknown("Cannot locate the Grok home directory");
    };
    match credential(&home) {
        Ok(Some(entry)) => {
            let text = |field: &str| {
                entry[field]
                    .as_str()
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
            };
            let expires_at = text("expires_at");
            let expired = is_expired(&entry).unwrap_or(false);
            status.state = if expired && text("refresh_token").is_none() {
                AuthState::Expired
            } else {
                AuthState::Authenticated
            };
            status.method_id = Some(DEVICE_AUTH.into());
            status.subscription_account = Some(true);
            status.account = Some(AuthAccountInfo {
                label: text("email"),
                plan: text("auth_mode"),
                provider: Some("xai".into()),
                workspace: text("team_id"),
                expires_at,
            });
            return status;
        }
        Ok(None) => {}
        Err(_) => return unknown("Cannot read the Grok credential file"),
    }
    if vars.get("XAI_API_KEY").is_some_and(|key| !key.is_empty()) {
        status.state = AuthState::Authenticated;
        status.method_id = Some("env_api_key".into());
        status.subscription_account = Some(false);
        status.account = Some(AuthAccountInfo {
            label: Some("XAI_API_KEY".into()),
            provider: Some("xai".into()),
            ..AuthAccountInfo::default()
        });
        status.detail = Some("Authenticated via XAI_API_KEY environment variable".into());
    }
    status
}

fn credential(home: &Path) -> std::io::Result<Option<Value>> {
    let bytes = match std::fs::read(home.join("auth.json")) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let entries: serde_json::Map<String, Value> = serde_json::from_slice(&bytes)?;
    Ok(entries
        .into_iter()
        .map(|(_, entry)| entry)
        .find(has_credential))
}

fn is_expired(entry: &Value) -> Option<bool> {
    entry["expires_at"]
        .as_str()
        .and_then(|value| OffsetDateTime::parse(value, &Rfc3339).ok())
        .map(|expiry| expiry <= OffsetDateTime::now_utc())
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum AccessToken {
    Valid,
    ExpiredRefreshable,
}

pub(super) fn access_token(home: &Path) -> Option<AccessToken> {
    let entry = credential(home).ok()??;
    if !present(&entry, "key") {
        return None;
    }
    match is_expired(&entry)? {
        false => Some(AccessToken::Valid),
        true if present(&entry, "refresh_token") => Some(AccessToken::ExpiredRefreshable),
        true => None,
    }
}

fn present(entry: &Value, field: &str) -> bool {
    entry[field].as_str().is_some_and(|value| !value.is_empty())
}

fn has_credential(entry: &Value) -> bool {
    ["key", "refresh_token"]
        .iter()
        .any(|field| present(entry, field))
}

pub(crate) fn login_args(method_id: &str, params: &StartLoginParams) -> Result<Vec<String>> {
    if method_id != DEVICE_AUTH {
        return Err(Error::Domain(format!(
            "Unsupported Grok login method: {method_id}"
        )));
    }
    if let Some(field) = params.fields.keys().next() {
        return Err(Error::Domain(format!("Unknown login field: {field}")));
    }
    Ok(vec!["login".into(), "--device-auth".into()])
}

pub(super) const AUTH: Auth = Auth {
    status: |cli, _| {
        Box::pin(async move {
            Ok(match cli {
                Ok(cli) => status(&cli.vars),
                Err(error) => unknown(methods(), &error),
            })
        })
    },
    login: |cli, id, params, sink| {
        let args = login_args(id, &params)?;
        device::start(cli?.device_login(args, None, &["x.ai"]), sink)
    },
    signed_out: "no cached session",
};
