#[cfg(unix)]
use anyhow::Context;
use anyhow::Result;

struct ShutdownSignals {
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
}

impl ShutdownSignals {
    fn install() -> Result<Self> {
        Ok(Self {
            #[cfg(unix)]
            interrupt: tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())
                .context("failed to install SIGINT handler")?,
            #[cfg(unix)]
            terminate: tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .context("failed to install SIGTERM handler")?,
        })
    }

    async fn recv(&mut self) {
        #[cfg(unix)]
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
        #[cfg(not(unix))]
        tokio::signal::ctrl_c().await.expect("wait for Ctrl-C");
    }
}

pub(super) async fn run_until_shutdown(
    operation: impl std::future::Future<Output = Result<()>>,
) -> Result<()> {
    // Register both handlers before polling initialization, and prioritize cancellation.
    let mut signals = ShutdownSignals::install()?;
    tokio::select! {
        biased;
        _ = signals.recv() => anyhow::bail!("edge initialization interrupted"),
        result = operation => result,
    }
}

pub(super) async fn shutdown_signal() {
    ShutdownSignals::install()
        .expect("install shutdown handlers")
        .recv()
        .await;
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::Duration;

    // Run the real signal listener in an isolated process, never signal the test runner.
    #[tokio::test]
    async fn signal_test_child() {
        let Some(ready_path) = std::env::var_os("PONTIA_EDGE_SIGNAL_TEST_READY") else {
            return;
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let result = run_until_shutdown(async {
            std::fs::write(ready_path, address.to_string()).unwrap();
            // Simulate an initialization request whose peer never responds.
            reqwest::Client::new()
                .get(format!("http://{address}"))
                .send()
                .await?;
            anyhow::bail!("request unexpectedly completed")
        })
        .await;
        assert_eq!(
            result.unwrap_err().to_string(),
            "edge initialization interrupted"
        );
    }

    async fn assert_signal_cancels_initialization(
        signal: rustix::process::Signal,
        ignore_sigint: bool,
    ) {
        let root = tempfile::tempdir().unwrap();
        let ready = root.path().join("ready");
        let executable = std::env::current_exe().unwrap();
        let mut command = if ignore_sigint {
            // Reproduce SIGINT being inherited as ignored from a launching shell.
            let mut command = tokio::process::Command::new("sh");
            command.args(["-c", "trap '' INT; exec \"$@\"", "sh"]);
            command.arg(&executable);
            command
        } else {
            tokio::process::Command::new(&executable)
        };
        let mut child = command
            .args([
                "--exact",
                "shutdown::tests::signal_test_child",
                "--nocapture",
            ])
            .env("PONTIA_EDGE_SIGNAL_TEST_READY", &ready)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            while !ready.exists() {
                if let Some(status) = child.try_wait().unwrap() {
                    panic!("signal test exited before installing handlers: {status}");
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("signal test did not become ready");
        rustix::process::kill_process(
            rustix::process::Pid::from_raw(child.id().unwrap() as i32).unwrap(),
            signal,
        )
        .unwrap();
        let status = tokio::time::timeout(Duration::from_secs(3), child.wait())
            .await
            .expect("initialization did not respond to signal")
            .unwrap();
        assert!(status.success(), "signal test failed: {status}");
    }

    #[tokio::test]
    async fn sigint_cancels_stalled_initialization_even_when_inherited_as_ignored() {
        assert_signal_cancels_initialization(rustix::process::Signal::INT, false).await;
        assert_signal_cancels_initialization(rustix::process::Signal::INT, true).await;
    }

    #[tokio::test]
    async fn sigterm_cancels_stalled_initialization() {
        assert_signal_cancels_initialization(rustix::process::Signal::TERM, false).await;
    }
}
