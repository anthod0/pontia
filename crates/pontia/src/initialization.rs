use std::{
    collections::HashMap,
    env,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
};

#[cfg(target_os = "macos")]
use crate::service::launchd_manager;
use crate::{
    login, remote,
    service::{
        dashboard_available, restart_service_for_remote_config, service_manager_preflight,
        sibling_pontiad, start_init_service,
    },
};
use dialoguer::Confirm;
#[cfg(target_os = "linux")]
use pontia::manager::SystemdManager;
use pontia::{
    init::{self, InitPlatform},
    lifecycle::ServiceManager,
    manager::ProcessCommandRunner,
    runtime_io::FileDefinitionStore,
    setup::SetupPlatform,
    terminal,
};
use pontia_agent_control::client_contract::ClientIntegration;
use pontia_config::AppConfig;
use pontia_runtime::local_service::{CommandRunner, DefinitionStore};

pub(super) struct RealInitPlatform;

impl SetupPlatform for RealInitPlatform {
    fn integrations(&self) -> Vec<Arc<dyn ClientIntegration>> {
        pontia_clients::integrations()
    }
    fn command_runner(&self) -> &dyn CommandRunner {
        &ProcessCommandRunner
    }
    fn definition_store(&self) -> &dyn DefinitionStore {
        &FileDefinitionStore
    }
    fn preflight(&self) -> Result<(), String> {
        service_manager_preflight()?;
        sibling_pontiad()?;
        Ok(())
    }

    fn fill_random(&self, bytes: &mut [u8]) -> Result<(), String> {
        getrandom::fill(bytes)
            .map_err(|error| format!("failed to generate a secure token: {error}"))
    }

    fn start_service(
        &self,
        config: &AppConfig,
        config_changed: bool,
        environment_paths: &[(String, PathBuf)],
    ) -> Result<(), String> {
        service_manager_preflight()?;
        start_init_service(config, config_changed, environment_paths)
    }

    fn persisted_environment_paths(&self, home: &Path) -> Result<Vec<(String, PathBuf)>, String> {
        let runner = ProcessCommandRunner;
        #[cfg(target_os = "linux")]
        let manager = SystemdManager::with_environment_paths(
            &runner,
            pontia_clients::service_path_variables(),
            &[],
        );
        #[cfg(target_os = "macos")]
        let manager = launchd_manager(&runner, &[])?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            FileDefinitionStore
                .read(&manager.definition_path(home))?
                .map(|definition| manager.persisted_client_paths(&definition))
                .transpose()
                .map(Option::unwrap_or_default)
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        Err("automatic lifecycle management is unavailable".into())
    }

    fn service_running(&self, config: &AppConfig) -> Result<bool, String> {
        let addr = pontia::lifecycle::local_health_addr(config.bind_addr);
        match std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(2)) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::ConnectionRefused => Ok(false),
            Err(error) => Err(format!("Failed to check Pontia service at {addr}: {error}")),
        }
    }

    fn enable_client(&self, config: &AppConfig, client: &str, key: &str) -> Result<(), String> {
        let config = config.clone();
        let client = client.to_string();
        let key = key.to_string();
        std::thread::spawn(move || {
            tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())?
                .block_on(async {
                    pontia::client::ClientApi::new(&config)?
                        .patch(&client, &key, serde_json::json!({"enabled": true}))
                        .await
                        .map(|_| ())
                })
        })
        .join()
        .map_err(|_| "Client enable request panicked".to_string())?
    }
}

impl InitPlatform for RealInitPlatform {
    fn enabled_clients(
        &self,
        config: &AppConfig,
    ) -> Result<std::collections::HashSet<(String, String)>, String> {
        let config = config.clone();
        std::thread::spawn(move || {
            tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())?
                .block_on(async {
                    Ok(pontia::client::ClientApi::new(&config)?
                        .list()
                        .await?
                        .into_iter()
                        .filter(|client| client.enabled)
                        .map(|client| (client.client_type, client.client_key))
                        .collect())
                })
        })
        .join()
        .map_err(|_| "Client settings request panicked".to_string())?
    }

    fn dashboard_available(&self, addr: SocketAddr) -> Result<bool, String> {
        dashboard_available(addr)
    }
}

#[cfg(target_os = "linux")]
fn open_browser(url: &str) -> Result<(), String> {
    run_browser_opener("xdg-open", url)
}

#[cfg(target_os = "macos")]
fn open_browser(url: &str) -> Result<(), String> {
    run_browser_opener("open", url)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn open_browser(_url: &str) -> Result<(), String> {
    Err("browser opening is supported only on Linux and macOS".to_string())
}

fn run_browser_opener(program: &str, url: &str) -> Result<(), String> {
    let status = pontia_runtime::child_command(program)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| format!("failed to launch the browser opener: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("browser opener failed with {status}"))
    }
}

pub(super) trait InitRunner {
    fn run(&self, vars: &HashMap<String, String>) -> Result<Option<init::InitOutcome>, String>;
}

pub(super) struct RealInitRunner;

impl InitRunner for RealInitRunner {
    fn run(&self, vars: &HashMap<String, String>) -> Result<Option<init::InitOutcome>, String> {
        init::run_interactive(vars, &RealInitPlatform)
    }
}

pub(super) trait RemoteSetup {
    fn planned_device_id(&self, vars: &HashMap<String, String>) -> Result<String, String>;
    fn has_valid_credential(&self, vars: &HashMap<String, String>) -> Result<bool, String>;
    fn confirm_enable(&self) -> Result<bool, String>;
    async fn login(
        &self,
        vars: &HashMap<String, String>,
        planned_id: &str,
        open_verification_browser: bool,
    ) -> Result<(), String>;
    async fn finish_remote_enable(
        &self,
        vars: &HashMap<String, String>,
        planned_id: Option<String>,
        open_remote_dashboard: bool,
    ) -> Result<(), String>;
}

pub(super) struct RealRemoteSetup;

impl RemoteSetup for RealRemoteSetup {
    fn planned_device_id(&self, vars: &HashMap<String, String>) -> Result<String, String> {
        remote::planned_device_id(&login::pontia_home(vars)?.join("config.toml"))
    }

    fn has_valid_credential(&self, vars: &HashMap<String, String>) -> Result<bool, String> {
        login::has_valid_credential(vars)
    }

    fn confirm_enable(&self) -> Result<bool, String> {
        Confirm::with_theme(&terminal::theme())
            .with_prompt("Sign in to Pontia Cloud to use this device from anywhere?")
            .default(true)
            .interact()
            .map_err(|error| format!("failed to read the remote access selection: {error}"))
    }

    async fn login(
        &self,
        vars: &HashMap<String, String>,
        planned_id: &str,
        open_verification_browser: bool,
    ) -> Result<(), String> {
        login::run_with_verification(vars, Some(planned_id), |url| {
            if open_verification_browser && let Err(error) = open_browser(url) {
                eprintln!("{error}. Open the printed URL to continue.");
            }
        })
        .await
    }

    async fn finish_remote_enable(
        &self,
        vars: &HashMap<String, String>,
        planned_id: Option<String>,
        open_remote_dashboard: bool,
    ) -> Result<(), String> {
        finish_remote_enable(vars, planned_id, open_remote_dashboard).await
    }
}

pub(super) async fn run_init<I: InitRunner, R: RemoteSetup>(
    init_runner: &I,
    remote_setup: &R,
) -> Result<bool, String> {
    let vars: HashMap<String, String> = env::vars().collect();
    let Some(outcome) = init_runner.run(&vars)? else {
        return Ok(true);
    };

    println!();
    let signed_in = remote_setup.has_valid_credential(&vars)?;
    let enable_remote = if signed_in {
        true
    } else {
        remote_setup.confirm_enable()?
    };

    let result = if !enable_remote {
        println!(
            "\n{}",
            terminal::dim(format!(
                "Remote access skipped. To enable it later, run {} and then {}.",
                terminal::command("pontia login"),
                terminal::command("pontia remote enable")
            ))
        );
        open_dashboard("Local Dashboard", &outcome.local_dashboard_url);
        Ok(true)
    } else {
        println!();
        match enable_remote_access(&vars, signed_in, remote_setup).await {
            Ok(()) => Ok(true),
            Err(error) => {
                println!(
                    "\n{}",
                    terminal::warning(
                        "Remote access setup did not finish. The local setup is complete."
                    )
                );
                println!("  Run {} again to retry.", terminal::command("pontia init"));
                open_dashboard("Local Dashboard", &outcome.local_dashboard_url);
                Err(error)
            }
        }
    };
    for next_steps in outcome.next_steps {
        println!("\n{}", terminal::heading("Next step"));
        println!("{}", terminal::indent(&next_steps));
    }
    println!(
        "\n{}",
        terminal::dim(format!(
            "Pontia keeps running in the background. Run {} to stop it.",
            terminal::command("pontia down")
        ))
    );
    result
}

async fn enable_remote_access<R: RemoteSetup>(
    vars: &HashMap<String, String>,
    signed_in: bool,
    remote_setup: &R,
) -> Result<(), String> {
    let planned_id = if !signed_in {
        let id = remote_setup.planned_device_id(vars)?;
        remote_setup.login(vars, &id, true).await?;
        Some(id)
    } else {
        println!("{}", terminal::success("Already signed in to Pontia Cloud"));
        None
    };
    let needs_approval = planned_id.is_some();
    remote_setup
        .finish_remote_enable(vars, planned_id, !needs_approval)
        .await
}

async fn finish_remote_enable(
    vars: &HashMap<String, String>,
    planned_id: Option<String>,
    open_remote_dashboard: bool,
) -> Result<(), String> {
    let access = remote::enable_with_defaults(vars, planned_id).await?;
    if matches!(access.restart, remote::ServiceRestart::Required) {
        restart_service_for_remote_config()?;
    }
    let url = remote_dashboard_url(&access.device_handle)?;
    if open_remote_dashboard {
        open_dashboard("Remote Dashboard", &url);
    } else {
        print_dashboard_url("Remote Dashboard", &url);
    }
    Ok(())
}

fn remote_dashboard_url(device_handle: &str) -> Result<String, String> {
    let mut url = url::Url::parse("https://app.pontia.dev/")
        .map_err(|error| format!("failed to build the remote Dashboard URL: {error}"))?;
    url.path_segments_mut()
        .map_err(|_| "failed to build the remote Dashboard URL".to_string())?
        .push(device_handle);
    Ok(url.to_string())
}

fn print_dashboard_url(label: &str, url: &str) {
    println!(
        "\n{}",
        terminal::heading(format!("Pontia is ready. Open the {label}:"))
    );
    println!("\n  {}\n", terminal::link(url));
}

fn open_dashboard(label: &str, url: &str) {
    print_dashboard_url(label, url);
    if open_browser(url).is_ok() {
        println!("{}", terminal::success("Opened in your browser"));
    } else {
        println!(
            "{}",
            terminal::dim("Could not open a browser. Copy the URL above into your browser.")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::remote_dashboard_url;

    #[test]
    fn remote_dashboard_url_targets_the_registered_device() {
        assert_eq!(
            remote_dashboard_url("office-mac").unwrap(),
            "https://app.pontia.dev/office-mac"
        );
    }
}
