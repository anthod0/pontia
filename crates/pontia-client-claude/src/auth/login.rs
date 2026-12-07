use std::{process::Stdio, time::Duration};

use pontia_agent_control::client_contract::auth::{
    AuthErrorCode, AuthEventSink, AuthFlowHandle, AuthFlowUpdate, AuthInput, AuthSessionState,
    AuthStep, CallbackRelayMode,
};
use pontia_core::Result;
use pontia_runtime::auth_process::ProcessGroup;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    sync::{mpsc, oneshot},
};

pub(super) fn start(
    mut command: Command,
    flag: &str,
    sink: AuthEventSink,
) -> Result<AuthFlowHandle> {
    let mut child = command
        .args(["login", flag])
        .env("BROWSER", "/bin/false")
        .env("NO_COLOR", "1")
        .env("TERM", "dumb")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .process_group(0)
        .spawn()?;
    let group = child.id().and_then(ProcessGroup::adopt);
    let (input, receiver) = mpsc::channel(1);
    let (cancel, cancelled) = oneshot::channel();
    let watcher = tokio::spawn(async move {
        let update = tokio::select! {
            update = login(&mut child, receiver, &sink) => update,
            _ = cancelled => None,
        };
        if child.id().is_some() {
            if let Some(group) = group {
                let stop =
                    tokio::task::spawn_blocking(move || group.terminate(Duration::from_secs(2)));
                let _ = tokio::join!(stop, child.wait());
            } else {
                let _ = child.kill().await;
            }
        }
        if let Some(update) = update {
            sink.emit(update).await;
        }
    });
    Ok(AuthFlowHandle {
        input: Some(input),
        cancel: Box::new(move || {
            Box::pin(async move {
                let _ = cancel.send(());
                let _ = watcher.await;
                Ok(())
            })
        }),
    })
}

async fn login(
    child: &mut Child,
    mut input: mpsc::Receiver<AuthInput>,
    sink: &AuthEventSink,
) -> Option<AuthFlowUpdate> {
    let stdout = child.stdout.take().expect("piped stdout");
    let mut output = BufReader::new(stdout);
    let url = tokio::time::timeout(Duration::from_secs(15), async {
        let mut lines = (&mut output).take(65536).lines();
        while let Some(line) = lines.next_line().await? {
            if let Some(url) = line.split_whitespace().find(|word| {
                word.starts_with("https://claude.com/")
                    || word.starts_with("https://claude.ai/")
                    || word.starts_with("https://platform.claude.com/")
                    || word.starts_with("https://console.anthropic.com/")
            }) {
                return Ok::<_, std::io::Error>(Some(url.to_owned()));
            }
        }
        Ok(None)
    })
    .await;
    let Ok(Ok(Some(auth_url))) = url else {
        return Some(failed(
            AuthErrorCode::ParseFailed,
            "Claude Code did not provide a sign-in URL",
        ));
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
        return None;
    }

    let mut stdin = child.stdin.take().expect("piped stdin");
    let finish = async {
        let response = tokio::select! {
            response = input.recv() => response?,
            exit = child.wait() => return Some(exit_update(exit)),
        };
        let code = match &response {
            AuthInput::AuthCode { code } => code.trim(),
            _ => "",
        };
        // Claude keeps waiting on stdin when the pasted code is missing its state.
        if !code
            .split_once('#')
            .is_some_and(|(code, state)| !code.is_empty() && !state.is_empty())
            || code.contains(['\r', '\n'])
        {
            return Some(failed(
                AuthErrorCode::InvalidInput,
                "Paste the full authorization code, including the state after #",
            ));
        }
        if !sink
            .emit(AuthFlowUpdate::Step {
                state: AuthSessionState::Completing,
                step: AuthStep::Completing { message: None },
                expires_in_secs: None,
            })
            .await
        {
            return None;
        }
        if stdin
            .write_all(format!("{code}\n").as_bytes())
            .await
            .is_err()
        {
            return Some(failed(
                AuthErrorCode::ClientUnavailable,
                "Claude Code could not receive the authorization code",
            ));
        }
        drop(stdin);
        Some(exit_update(child.wait().await))
    };
    // Discard CLI diagnostics, which can contain the submitted code.
    let mut discard = tokio::io::sink();
    tokio::pin!(finish);
    tokio::select! {
        update = &mut finish => update,
        _ = tokio::io::copy(&mut output, &mut discard) => finish.await,
    }
}

fn exit_update(exit: std::io::Result<std::process::ExitStatus>) -> AuthFlowUpdate {
    if exit.is_ok_and(|status| status.success()) {
        AuthFlowUpdate::Completed
    } else {
        failed(
            AuthErrorCode::ProviderRejected,
            "Claude Code sign-in failed",
        )
    }
}

fn failed(code: AuthErrorCode, message: &str) -> AuthFlowUpdate {
    AuthFlowUpdate::Failed {
        code,
        message: message.into(),
        retryable: true,
    }
}
