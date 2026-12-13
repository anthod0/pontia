use std::{future::Future, path::Path, process::Stdio, time::Duration};

use agent_client_protocol::ByteStreams;
use pontia_core::{Error, Result};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio_util::compat::{Compat, TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

use crate::{AcpLaunch, peer::protocol_error};

pub(crate) async fn run<T, F>(
    launch: &AcpLaunch,
    cwd: &Path,
    timeout_message: &'static str,
    connect: impl FnOnce(ByteStreams<Compat<ChildStdin>, Compat<ChildStdout>>) -> F,
) -> Result<T>
where
    F: Future<Output = agent_client_protocol::Result<Result<T>>>,
{
    let mut command = Command::new(&launch.command);
    command
        .args(&launch.args)
        .envs(&launch.env)
        .current_dir(cwd);
    run_command(
        command,
        Duration::from_secs(30),
        || Err(Error::Unavailable(timeout_message.into())),
        connect,
    )
    .await
}

pub(crate) async fn run_command<T, F>(
    mut command: Command,
    timeout: Duration,
    on_timeout: impl FnOnce() -> Result<T>,
    connect: impl FnOnce(ByteStreams<Compat<ChildStdin>, Compat<ChildStdout>>) -> F,
) -> Result<T>
where
    F: Future<Output = agent_client_protocol::Result<Result<T>>>,
{
    pontia_runtime::clear_session_environment(command.as_std_mut());
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()?;
    let writer = child.stdin.take().expect("piped stdin");
    let reader = child.stdout.take().expect("piped stdout");
    let operation = connect(ByteStreams::new(writer.compat_write(), reader.compat()));
    let result = tokio::time::timeout(timeout, operation).await;
    // Closing stdin lets agents shut down any runtime processes they own.
    match tokio::time::timeout(Duration::from_secs(2), child.wait()).await {
        Ok(status) => {
            status?;
        }
        Err(_) => child.kill().await?,
    }
    match result {
        Ok(result) => result.map_err(protocol_error)?,
        Err(_) => on_timeout(),
    }
}
