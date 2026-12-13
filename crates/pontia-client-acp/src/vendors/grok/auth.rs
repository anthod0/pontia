use crate::auth::{Auth, device, unknown};
use pontia_agent_control::client_contract::auth::{
    AuthAccountInfo, AuthMethodDescriptor, AuthMethodKind, AuthState, ClientAuthStatus,
    StartLoginParams,
};
use pontia_core::{Error, Result};
use serde_json::Value;
use std::{collections::HashMap, path::PathBuf};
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

fn grok_home(vars: &HashMap<String, String>) -> Option<PathBuf> {
    let configured = |name: &str| vars.get(name).filter(|value| !value.is_empty());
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
    let Some(home) = grok_home(vars) else {
        return unknown("Cannot locate the Grok home directory");
    };
    match std::fs::read(home.join("auth.json")) {
        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Object(entries)) => {
                if let Some(entry) = entries.values().find(|entry| has_credential(entry)) {
                    let text = |field: &str| {
                        entry[field]
                            .as_str()
                            .filter(|value| !value.is_empty())
                            .map(str::to_owned)
                    };
                    let expires_at = text("expires_at");
                    let expired = expires_at
                        .as_deref()
                        .and_then(|value| OffsetDateTime::parse(value, &Rfc3339).ok())
                        .is_some_and(|expiry| expiry <= OffsetDateTime::now_utc());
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
            }
            Ok(_) | Err(_) => return unknown("Cannot read the Grok credential file"),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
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

fn has_credential(entry: &Value) -> bool {
    ["key", "refresh_token"]
        .iter()
        .any(|field| entry[field].as_str().is_some_and(|value| !value.is_empty()))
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
