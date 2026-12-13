use crate::AcpLaunch;
use agent_client_protocol::{
    Agent, ErrorCode,
    schema::ProtocolVersion,
    v1::{
        ConnectionTo,
        schema::{InitializeRequest, ListSessionsRequest},
    },
};
use pontia_agent_control::client_contract::auth::{
    AuthErrorCode, AuthEventSink, AuthFlowHandle, AuthFlowUpdate, AuthInput, AuthMethodDescriptor,
    AuthMethodKind, AuthSessionState, AuthState, AuthStep, CallbackRelayMode, ClientAuthStatus,
    StartLoginParams,
};
use pontia_agent_control::client_contract::client_command;
use pontia_core::{Error, Result};
use std::{path::Path, process::Stdio};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    sync::mpsc,
};

const METHOD: &str = "antigravity_google";

pub(super) async fn status(launch: &AcpLaunch, directory: &Path) -> ClientAuthStatus {
    // The agent resolves its own credentials, including those held in the OS keyring.
    let probe = crate::stdio::run(
        launch,
        directory,
        "Antigravity status timed out",
        |streams| async move {
            agent_client_protocol::Client
                .v1()
                .connect_with(streams, async |connection: ConnectionTo<Agent>| {
                    connection
                        .send_request(InitializeRequest::new(ProtocolVersion::V1))
                        .block_task()
                        .await?;
                    let state = match connection
                        .send_request(ListSessionsRequest::new().cwd(directory))
                        .block_task()
                        .await
                    {
                        Ok(_) => AuthState::Authenticated,
                        Err(error) if error.code == ErrorCode::AUTH_REQUIRED => {
                            AuthState::Unauthenticated
                        }
                        Err(error) => return Err(error),
                    };
                    Ok(Ok(state))
                })
                .await
        },
    )
    .await;
    let methods = vec![AuthMethodDescriptor {
        id: METHOD.into(),
        label: "Google".into(),
        description: None,
        kind: AuthMethodKind::OAuthCodePaste,
        recommended: true,
        remote_compatible: true,
        start_fields: vec![],
    }];
    match probe {
        Ok(state) => {
            let mut status = ClientAuthStatus::new(state, methods, true);
            status.subscription_account = (state == AuthState::Authenticated).then_some(true);
            status
        }
        Err(_) => ClientAuthStatus::new(AuthState::Unknown, methods, true)
            .with_detail("Could not check Antigravity authentication"),
    }
}

pub(super) fn start(
    launch: &AcpLaunch,
    method: &str,
    params: StartLoginParams,
    sink: AuthEventSink,
) -> Result<AuthFlowHandle> {
    if method != METHOD || !params.fields.is_empty() {
        return Err(Error::Domain("Invalid Antigravity login parameters".into()));
    }
    let mut child = client_command(&launch.command, &launch.env)
        .args(&launch.args)
        .arg("--login")
        .env("BROWSER", "/bin/false")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    let (input, mut receiver) = mpsc::channel(1);
    let watcher = tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        let url = tokio::time::timeout(crate::auth::LOGIN_PROMPT_TIMEOUT, async {
            while let Some(line) = lines.next_line().await? {
                let url = line.trim();
                if url.starts_with("https://accounts.google.com/") {
                    return Ok::<_, std::io::Error>(Some(url.to_owned()));
                }
            }
            Ok(None)
        })
        .await;
        let Ok(Ok(Some(auth_url))) = url else {
            sink.emit(failure(
                AuthErrorCode::ParseFailed,
                "Antigravity did not provide a Google sign-in URL",
            ))
            .await;
            return;
        };
        if !sink
            .emit(AuthFlowUpdate::Step {
                state: AuthSessionState::AwaitingUser,
                step: AuthStep::BrowserRedirect {
                    auth_url,
                    relay_mode: CallbackRelayMode::PasteAuthCode,
                    callback_hint: None,
                    message: None,
                },
                expires_in_secs: None,
            })
            .await
        {
            return;
        }
        let input = tokio::select! {
            input = receiver.recv() => input,
            _ = child.wait() => {
                sink.emit(failure(AuthErrorCode::ProviderRejected, "Antigravity login ended before authorization")).await;
                return;
            }
        };
        let code = match &input {
            Some(AuthInput::AuthCode { code }) => code.trim(),
            _ => "",
        };
        if code.is_empty() || code.contains(['\r', '\n']) {
            sink.emit(failure(
                AuthErrorCode::InvalidInput,
                "Enter the authorization code or callback URL",
            ))
            .await;
            return;
        }
        if !sink
            .emit(AuthFlowUpdate::Step {
                state: AuthSessionState::Completing,
                step: AuthStep::Completing { message: None },
                expires_in_secs: None,
            })
            .await
        {
            return;
        }
        let sent = stdin.write_all(format!("{code}\n").as_bytes()).await;
        drop(stdin);
        // Native errors may echo the authorization code or callback.
        let mut stdout = lines.into_inner();
        let mut discard = tokio::io::sink();
        let (exit, _) = tokio::join!(child.wait(), tokio::io::copy(&mut stdout, &mut discard));
        let update = if sent.is_ok() && exit.is_ok_and(|status| status.success()) {
            AuthFlowUpdate::Completed
        } else {
            failure(
                AuthErrorCode::ProviderRejected,
                "Antigravity could not complete Google sign-in",
            )
        };
        sink.emit(update).await;
    });
    Ok(AuthFlowHandle {
        input: Some(input),
        cancel: Box::new(move || {
            Box::pin(async move {
                watcher.abort();
                let _ = watcher.await;
                Ok(())
            })
        }),
    })
}

fn failure(code: AuthErrorCode, message: &str) -> AuthFlowUpdate {
    AuthFlowUpdate::Failed {
        code,
        message: message.into(),
        retryable: true,
    }
}

fn launch(cli: crate::auth::Cli) -> AcpLaunch {
    AcpLaunch {
        command: cli.program.to_string_lossy().into_owned(),
        args: cli.args,
        env: cli.vars.into_iter().collect(),
    }
}

pub(super) const AUTH: crate::auth::Auth = crate::auth::Auth {
    status: |cli, context| {
        Box::pin(async move {
            Ok(match cli {
                Ok(cli) => status(&launch(cli), &context.pontia_home).await,
                Err(_) => ClientAuthStatus::new(AuthState::Unknown, Vec::new(), true)
                    .with_detail("Antigravity executable not found"),
            })
        })
    },
    login: |cli, id, params, sink| start(&launch(cli?), id, params, sink),
    signed_out: "not currently signed in",
};
