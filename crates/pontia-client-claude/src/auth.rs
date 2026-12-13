use std::{path::PathBuf, process::Stdio, time::Duration};

use pontia_agent_control::client_contract::{
    ClientAuth, ClientOperation,
    auth::{
        AuthAccountInfo, AuthContext, AuthEventSink, AuthFlowHandle, AuthMethodDescriptor,
        AuthMethodKind, AuthState, ClientAuthStatus, StartLoginParams,
    },
    client_command,
};
use pontia_core::Error;
use serde_json::Value;
use tokio::process::Command;

mod login;

const SUBSCRIPTION: &str = "claude_subscription";
const CONSOLE: &str = "anthropic_console";

const STATUS_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) struct ClaudeAuth {
    host: Option<PathBuf>,
    status_timeout: Duration,
}

impl ClaudeAuth {
    pub(crate) fn new(host: Option<PathBuf>) -> Self {
        Self {
            host,
            status_timeout: STATUS_TIMEOUT,
        }
    }

    async fn command(&self, context: &AuthContext) -> pontia_core::Result<Command> {
        let detection = context.detection_context();
        let path = match detection.executable("claude").map_err(Error::Unavailable)? {
            Some(path) => path,
            None => {
                let host = self
                    .host
                    .clone()
                    .unwrap_or_else(|| crate::setup::host_path(&context.pontia_home));
                if !host.is_file() {
                    return Err(Error::Unavailable(
                        "Claude Code executable not found".into(),
                    ));
                }
                crate::sdk_binary(&detection, &host).await.ok_or_else(|| {
                    Error::Unavailable("Claude Code SDK executable not found".into())
                })?
            }
        };
        let mut command = client_command(path, context.vars.iter());
        command
            .arg("auth")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        Ok(command)
    }
}

fn status(state: AuthState) -> ClientAuthStatus {
    let methods = [
        (SUBSCRIPTION, "Claude subscription"),
        (CONSOLE, "Anthropic Console (API billing)"),
    ]
    .into_iter()
    .map(|(id, label)| AuthMethodDescriptor {
        id: id.into(),
        label: label.into(),
        description: None,
        kind: AuthMethodKind::OAuthCodePaste,
        recommended: id == SUBSCRIPTION,
        remote_compatible: true,
        start_fields: vec![],
    })
    .collect();
    ClientAuthStatus::new(state, methods, true)
}

fn unknown(detail: impl Into<String>) -> ClientAuthStatus {
    status(AuthState::Unknown).with_detail(detail)
}

fn text(value: &Value, fields: &[&str]) -> Option<String> {
    fields.iter().find_map(|field| {
        value
            .get(field)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    })
}

fn parse_status(stdout: &[u8]) -> ClientAuthStatus {
    let Ok(value) = serde_json::from_slice::<Value>(stdout) else {
        return unknown("claude auth status returned invalid JSON");
    };
    let logged_in = value
        .get("loggedIn")
        .or_else(|| value.get("logged_in"))
        .and_then(Value::as_bool);
    match logged_in {
        Some(false) => status(AuthState::Unauthenticated),
        Some(true) => {
            let mut status = status(AuthState::Authenticated);
            let plan = text(&value, &["subscriptionType", "subscription"]);
            status.subscription_account = plan.as_ref().map(|_| true);
            status.account = Some(AuthAccountInfo {
                label: text(&value, &["email", "orgName", "org", "authMethod"]),
                plan,
                provider: text(&value, &["apiProvider", "provider", "authMethod"]),
                workspace: text(&value, &["orgName", "org"]),
                expires_at: None,
            });
            status
        }
        None => unknown("claude auth status did not report loggedIn"),
    }
}

impl ClientAuth for ClaudeAuth {
    fn supports_auth(&self, key: &str) -> bool {
        key == "default"
    }

    fn status<'a>(
        &'a self,
        _key: &'a str,
        context: &'a AuthContext,
    ) -> ClientOperation<'a, ClientAuthStatus> {
        Box::pin(async move {
            let mut command = match self.command(context).await {
                Ok(command) => command,
                Err(error) => return Ok(unknown(error.to_string())),
            };
            let command = command.args(["status", "--json"]).output();
            let output = match tokio::time::timeout(self.status_timeout, command).await {
                Err(_) => return Ok(unknown("claude auth status timed out")),
                Ok(Err(error)) => {
                    return Ok(unknown(format!(
                        "claude auth status could not be started: {error}"
                    )));
                }
                Ok(Ok(output)) => output,
            };
            let parsed = parse_status(&output.stdout);
            if output.status.code() == Some(1) && parsed.state == AuthState::Unauthenticated {
                return Ok(parsed);
            }
            if !output.status.success() {
                return Ok(unknown(format!(
                    "claude auth status exited with {}",
                    output.status
                )));
            }
            Ok(parsed)
        })
    }

    fn start_login<'a>(
        &'a self,
        _key: &'a str,
        method_id: &'a str,
        params: StartLoginParams,
        context: &'a AuthContext,
        sink: AuthEventSink,
    ) -> ClientOperation<'a, AuthFlowHandle> {
        Box::pin(async move {
            let flag = match method_id {
                SUBSCRIPTION => "--claudeai",
                CONSOLE => "--console",
                _ => return Err(Error::Domain("Unknown Claude Code login method".into())),
            };
            if !params.fields.is_empty() {
                return Err(Error::Domain("Claude Code login takes no fields".into()));
            }
            login::start(self.command(context).await?, flag, sink)
        })
    }

    fn logout<'a>(
        &'a self,
        _key: &'a str,
        _scope: Option<&'a str>,
        context: &'a AuthContext,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let mut command = self.command(context).await?;
            let status = tokio::time::timeout(
                Duration::from_secs(10),
                command.arg("logout").stdout(Stdio::null()).status(),
            )
            .await
            .map_err(|_| Error::Unavailable("Claude Code logout timed out".into()))??;
            if !status.success() {
                return Err(Error::Unavailable(format!(
                    "Claude Code logout exited with {status}"
                )));
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests;
