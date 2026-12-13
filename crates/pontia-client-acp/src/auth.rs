//! Subscription login for built-in ACP agents.

pub(crate) mod device;
use std::{collections::HashMap, path::PathBuf, process::Output, sync::Arc, time::Duration};

use pontia_agent_control::{
    client_auth::sanitize_output,
    client_contract::{
        ClientAuth, ClientOperation, DetectionContext,
        auth::{
            AuthContext, AuthEventSink, AuthFlowHandle, AuthMethodDescriptor, AuthState,
            ClientAuthStatus, StartLoginParams,
        },
    },
};
use pontia_core::{Error, Result};

use crate::configuration::AcpConfiguration;

pub(crate) const STATUS_TIMEOUT: Duration = Duration::from_secs(5);
const LOGOUT_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const LOGIN_PROMPT_TIMEOUT: Duration = Duration::from_secs(15);

pub(crate) struct AcpAuth {
    config: Arc<AcpConfiguration>,
}

impl AcpAuth {
    pub(crate) fn new(config: Arc<AcpConfiguration>) -> Self {
        Self { config }
    }

    fn auth(&self, key: &str) -> Option<&'static Auth> {
        self.config.agents.registered(key)?.vendor.auth
    }

    fn cli(&self, key: &str, context: &AuthContext) -> Result<Cli> {
        let launch = &self.config.definition(key)?.launch;
        let mut vars = (*context.vars).clone();
        vars.extend(launch.env.clone());
        let program = DetectionContext {
            vars: &vars,
            pontia_home: &context.pontia_home,
        }
        .executable_with_path(&launch.command, launch.env.get("PATH").map(String::as_str))
        .map_err(Error::Unavailable)?
        .ok_or_else(|| Error::Unavailable(format!("{} executable not found", launch.command)))?;
        Ok(Cli {
            program,
            vars,
            args: launch.args.clone(),
        })
    }
}

pub(crate) struct Auth {
    pub status: for<'a> fn(Result<Cli>, &'a AuthContext) -> ClientOperation<'a, ClientAuthStatus>,
    pub login: fn(Result<Cli>, &str, StartLoginParams, AuthEventSink) -> Result<AuthFlowHandle>,
    pub signed_out: &'static str,
}

pub(crate) struct Cli {
    pub args: Vec<String>,
    pub program: PathBuf,
    pub vars: HashMap<String, String>,
}

impl Cli {
    pub(crate) async fn run(&self, args: &[&str], limit: Duration) -> Result<Output> {
        let command = tokio::process::Command::new(&self.program)
            .args(args)
            .env_clear()
            .envs(&self.vars)
            .env("NO_COLOR", "1")
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output();
        tokio::time::timeout(limit, command)
            .await
            .map_err(|_| Error::Unavailable(format!("{} timed out", args.join(" "))))?
            .map_err(Error::from)
    }

    pub(crate) fn device_login(
        self,
        args: Vec<String>,
        expires_in_secs: Option<u64>,
        url_keywords: &'static [&'static str],
    ) -> device::DeviceLogin {
        device::DeviceLogin {
            program: self.program,
            args,
            vars: self.vars,
            expires_in_secs,
            parse_timeout: LOGIN_PROMPT_TIMEOUT,
            url_keywords,
        }
    }

    /// Already signed out counts as success.
    async fn logout(&self, signed_out: &[&str]) -> Result<()> {
        let output = self.run(&["logout"], LOGOUT_TIMEOUT).await?;
        let text = combined_output(&output);
        if output.status.success()
            || signed_out
                .iter()
                .any(|marker| text.to_ascii_lowercase().contains(marker))
        {
            return Ok(());
        }
        Err(Error::Domain(format!(
            "Logout failed: {}",
            sanitize_output(&text)
        )))
    }
}

pub(crate) fn combined_output(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

pub(crate) fn unknown(methods: Vec<AuthMethodDescriptor>, error: &Error) -> ClientAuthStatus {
    let detail = match error {
        Error::Unsupported(message) | Error::Unavailable(message) | Error::Domain(message) => {
            message.clone()
        }
        other => other.to_string(),
    };
    ClientAuthStatus::new(AuthState::Unknown, methods, true).with_detail(sanitize_output(&detail))
}

fn unsupported(key: &str) -> Error {
    Error::Unsupported(format!(
        "Pontia does not manage authentication for ACP Agent {key}"
    ))
}

impl ClientAuth for AcpAuth {
    fn supports_auth(&self, key: &str) -> bool {
        self.auth(key).is_some()
    }

    fn status<'a>(
        &'a self,
        key: &'a str,
        context: &'a AuthContext,
    ) -> ClientOperation<'a, ClientAuthStatus> {
        let Some(auth) = self.auth(key) else {
            return Box::pin(async {
                Ok(ClientAuthStatus::new(
                    AuthState::Unsupported,
                    Vec::new(),
                    false,
                ))
            });
        };
        (auth.status)(self.cli(key, context), context)
    }

    fn start_login<'a>(
        &'a self,
        key: &'a str,
        method_id: &'a str,
        params: StartLoginParams,
        context: &'a AuthContext,
        sink: AuthEventSink,
    ) -> ClientOperation<'a, AuthFlowHandle> {
        Box::pin(async move {
            let auth = self.auth(key).ok_or_else(|| unsupported(key))?;
            (auth.login)(self.cli(key, context), method_id, params, sink)
        })
    }

    fn logout<'a>(
        &'a self,
        key: &'a str,
        _scope: Option<&'a str>,
        context: &'a AuthContext,
    ) -> ClientOperation<'a, ()> {
        Box::pin(async move {
            let auth = self.auth(key).ok_or_else(|| unsupported(key))?;
            self.cli(key, context)?.logout(&[auth.signed_out]).await
        })
    }
}

#[cfg(test)]
mod tests;
