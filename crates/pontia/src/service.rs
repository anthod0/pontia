use std::{
    collections::HashMap,
    env,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Component, Path, PathBuf},
    time::Duration,
};

use crate::{diagnostics, shutdown};
use dialoguer::Confirm;
#[cfg(target_os = "macos")]
use pontia::manager::LaunchdManager;
#[cfg(target_os = "linux")]
use pontia::{
    lifecycle::{HealthProbe, local_health_addr},
    manager::SystemdManager,
};
use pontia::{
    lifecycle::{Lifecycle, RemoteServiceState, RunState, ServiceManager, UpOptions},
    manager::ProcessCommandRunner,
    runtime_io::{FileDefinitionStore, HttpHealthProbe},
    terminal,
};
use pontia_config::AppConfig;
#[cfg(target_os = "macos")]
use pontia_runtime::local_service::CommandRunner;
use pontia_runtime::local_service::{DefinitionStore, service_executable_search_path};

#[derive(Debug)]
pub(super) enum LifecycleCommand {
    Up,
    Down { force: bool },
}

pub(super) async fn run_uninstall(yes: bool, force: bool) -> Result<bool, String> {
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
        let prepared = pontia::uninstall::PreparedUninstall::prepare(
            &user_home()?,
            &env::vars().collect(),
            &manager,
            &runner,
            &pontia_clients::integrations(),
        )?;
        let remaining_data_hint = prepared.remaining_data_hint();
        let config = prepared.service_config()?;
        let mut empty = false;
        let list = |agents: Vec<String>| {
            let mut summary = prepared.summary();
            summary.extend(agents);
            empty = summary.is_empty();
            if empty {
                println!("No installed Pontia integrations or services to remove.");
                println!("{remaining_data_hint}");
            } else {
                for line in summary {
                    println!("  • {line}");
                }
                println!(
                    "pontia, pontiad, configuration, credentials, history, and cloud registration will be kept."
                );
            }
        };
        use shutdown::{Operation, run};
        let mut guard = run(&config, Operation::Uninstall, force, yes, &manager, list).await?;
        if empty {
            return Ok(true);
        }
        if !yes {
            if !Confirm::with_theme(&terminal::theme())
                .with_prompt("Remove these Pontia integrations and services?")
                .default(false)
                .interact()
                .map_err(|error| error.to_string())?
            {
                return Ok(true);
            }
            guard = run(&config, Operation::Uninstall, force, true, &manager, |_| {}).await?;
        }
        prepared.uninstall(&manager, &runner)?;
        drop(guard);
        println!(
            "{}",
            terminal::success(
                "Removed Pontia integrations and autostart services. Open a new terminal to refresh PATH."
            )
        );
        println!("{remaining_data_hint}");
        Ok(true)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    Err("pontia uninstall supports only Linux and macOS".into())
}

pub(super) async fn run_lifecycle(command: LifecycleCommand) -> Result<bool, String> {
    service_manager_preflight()?;
    let runner = ProcessCommandRunner;
    let search_path = match command {
        LifecycleCommand::Up => service_executable_search_path(env::var_os("PATH").as_deref())?,
        LifecycleCommand::Down { .. } => Vec::new(),
    };

    #[cfg(target_os = "linux")]
    {
        run_with_manager(
            command,
            &SystemdManager::with_environment_paths(
                &runner,
                pontia_clients::service_path_variables(),
                &[],
            )
            .with_executable_search_path(search_path),
        )
        .await
    }

    #[cfg(target_os = "macos")]
    {
        let manager = launchd_manager(&runner, &[])?.with_executable_search_path(search_path);
        run_with_manager(command, &manager).await
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (command, runner);
        Err(
            "automatic lifecycle management is supported only on Linux with systemd and macOS"
                .to_string(),
        )
    }
}

pub(super) fn apply_remote_edge() -> Result<RemoteServiceState, String> {
    let config = pontia_config::AppConfig::from_env().map_err(|error| error.to_string())?;
    let definitions = FileDefinitionStore;
    let health = HttpHealthProbe;
    let runner = ProcessCommandRunner;
    #[cfg(target_os = "linux")]
    {
        if !Path::new("/run/systemd/system").is_dir() {
            return Ok(if health.is_healthy(local_health_addr(config.bind_addr))? {
                RemoteServiceState::Unmanaged
            } else {
                RemoteServiceState::Stopped
            });
        }
        let manager = SystemdManager::new(&runner);
        Lifecycle::new(&manager, &definitions, &health).apply_remote_target(&config, &user_home()?)
    }
    #[cfg(target_os = "macos")]
    {
        let manager = launchd_manager(&runner, &[])?;
        Lifecycle::new(&manager, &definitions, &health).apply_remote_target(&config, &user_home()?)
    }
}

pub(super) fn restart_service_for_remote_config() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        if !Path::new("/run/systemd/system").is_dir() {
            return Ok(());
        }
        let runner = ProcessCommandRunner;
        restart_with_manager_if_running(&SystemdManager::with_environment_paths(
            &runner,
            pontia_clients::service_path_variables(),
            &[],
        ))
    }

    #[cfg(target_os = "macos")]
    {
        let runner = ProcessCommandRunner;
        restart_with_manager_if_running(&launchd_manager(&runner, &[])?)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    Ok(())
}

fn restart_with_manager_if_running<M: ServiceManager>(manager: &M) -> Result<(), String> {
    if manager.status()?.run_state != RunState::Running {
        return Ok(());
    }
    let config = pontia_config::AppConfig::from_env().map_err(|error| error.to_string())?;
    let definitions = FileDefinitionStore;
    let health = HttpHealthProbe;
    Lifecycle::new(manager, &definitions, &health).up(
        &config,
        &sibling_pontiad()?,
        &user_home()?,
        UpOptions {
            restart_running: true,
        },
    )
}

pub(super) fn service_manager_preflight() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if !Path::new("/run/systemd/system").is_dir() {
        return Err(
            "automatic lifecycle management requires a running systemd user service manager; supervise pontiad with OpenRC, runit, or s6 on this Linux system"
                .to_string(),
        );
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    return Err(
        "automatic lifecycle management is supported only on Linux with systemd and macOS"
            .to_string(),
    );

    Ok(())
}

async fn run_with_manager<M: ServiceManager>(
    command: LifecycleCommand,
    manager: &M,
) -> Result<bool, String> {
    let definitions = FileDefinitionStore;
    let health = HttpHealthProbe;
    let lifecycle = Lifecycle::new(manager, &definitions, &health);

    match command {
        LifecycleCommand::Up => {
            let vars = std::env::vars().collect();
            let config = pontia::local_config::prepare(&vars, |bytes| {
                getrandom::fill(bytes)
                    .map_err(|error| format!("failed to generate a secure token: {error}"))
            })?;
            eprintln!("Starting Pontia service and waiting for it to become healthy...");
            start_with_lifecycle(
                &lifecycle,
                &config,
                UpOptions {
                    restart_running: true,
                },
            )?;
            let dashboard_addr = pontia::lifecycle::local_health_addr(config.bind_addr);
            if !dashboard_available(dashboard_addr)? {
                return Err(format!(
                    "Dashboard is not available at http://{dashboard_addr}/dashboard"
                ));
            }
            let dashboard_url = pontia::local_config::dashboard_url(&config)?;
            println!("Pontia is up and healthy.");
            println!("Local Dashboard: {dashboard_url}");
            Ok(true)
        }
        LifecycleCommand::Down { force } => {
            let definition = definitions.read(&manager.definition_path(&user_home()?))?;
            let config = match definition {
                Some(definition) => pontia_config::AppConfig::from_vars(&HashMap::from([(
                    "PONTIA_HOME".into(),
                    manager.persisted_home(&definition)?.display().to_string(),
                )])),
                None => pontia_config::AppConfig::from_env(),
            }
            .map_err(|e| e.to_string())?;
            let _guard = shutdown::run(
                &config,
                shutdown::Operation::Down,
                force,
                true,
                manager,
                |_| {},
            )
            .await?;
            lifecycle.down()?;
            println!("Pontia is down.");
            Ok(true)
        }
    }
}

fn start_with_lifecycle<M: ServiceManager>(
    lifecycle: &Lifecycle<'_, M, FileDefinitionStore, HttpHealthProbe>,
    config: &AppConfig,
    options: UpOptions,
) -> Result<(), String> {
    lifecycle.up(config, &sibling_pontiad()?, &user_home()?, options)
}

fn start_init_with_manager<M: ServiceManager>(
    manager: &M,
    config: &AppConfig,
    config_changed: bool,
) -> Result<(), String> {
    let definitions = FileDefinitionStore;
    let health = HttpHealthProbe;
    let lifecycle = Lifecycle::new(manager, &definitions, &health);
    start_with_lifecycle(
        &lifecycle,
        config,
        UpOptions {
            restart_running: config_changed,
        },
    )
}

#[cfg(target_os = "linux")]
pub(super) fn start_init_service(
    config: &AppConfig,
    config_changed: bool,
    environment_paths: &[(String, PathBuf)],
) -> Result<(), String> {
    let runner = ProcessCommandRunner;
    start_init_with_manager(
        &SystemdManager::with_environment_paths(
            &runner,
            pontia_clients::service_path_variables(),
            environment_paths,
        )
        .with_executable_search_path(service_executable_search_path(
            env::var_os("PATH").as_deref(),
        )?),
        config,
        config_changed,
    )
}

#[cfg(target_os = "macos")]
pub(super) fn start_init_service(
    config: &AppConfig,
    config_changed: bool,
    environment_paths: &[(String, PathBuf)],
) -> Result<(), String> {
    let runner = ProcessCommandRunner;
    start_init_with_manager(
        &launchd_manager(&runner, environment_paths)?.with_executable_search_path(
            service_executable_search_path(env::var_os("PATH").as_deref())?,
        ),
        config,
        config_changed,
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn start_init_service(
    _config: &AppConfig,
    _config_changed: bool,
    _environment_paths: &[(String, PathBuf)],
) -> Result<(), String> {
    Err("automatic lifecycle management is unavailable".to_string())
}

pub(super) fn dashboard_available(addr: SocketAddr) -> Result<bool, String> {
    let timeout = Duration::from_secs(2);
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|error| format!("failed to connect to Dashboard at {addr}: {error}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|error| format!("failed to configure Dashboard connection: {error}"))?;
    write!(
        stream,
        "GET /dashboard HTTP/1.0\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )
    .map_err(|error| format!("failed to request Dashboard: {error}"))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| format!("failed to read Dashboard response: {error}"))?;
    Ok(response
        .lines()
        .next()
        .is_some_and(|line| line.starts_with("HTTP/1.0 200 ") || line.starts_with("HTTP/1.1 200 ")))
}

pub(super) async fn run_diagnostics(verbose: bool) -> Result<bool, String> {
    let vars = env::vars().collect();
    let home = user_home()?;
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
    return diagnostics::run(&manager, &home, &vars, verbose).await;
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    Err("service diagnostics are supported only on Linux and macOS".to_string())
}

pub(super) fn user_home() -> Result<PathBuf, String> {
    let value = env::var("HOME")
        .map_err(|_| "HOME must be set to locate the per-user service definition".to_string())?;
    let path = PathBuf::from(&value);
    if value.trim().is_empty()
        || !path.is_absolute()
        || path.parent().is_none()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("HOME must be a non-root absolute path without parent traversal".to_string());
    }
    Ok(path)
}

pub(super) fn sibling_pontiad() -> Result<PathBuf, String> {
    let current = env::current_exe()
        .map_err(|error| format!("failed to resolve the pontia executable: {error}"))?
        .canonicalize()
        .map_err(|error| format!("failed to canonicalize the pontia executable: {error}"))?;
    let sibling = current
        .parent()
        .ok_or_else(|| "pontia executable has no parent directory".to_string())?
        .join("pontiad");
    let sibling = sibling.canonicalize().map_err(|error| {
        format!(
            "could not find the sibling pontiad executable at {}: {error}",
            sibling.display()
        )
    })?;
    if !sibling.is_file() || !is_executable(&sibling)? {
        return Err(format!(
            "sibling pontiad is not an executable file: {}",
            sibling.display()
        ));
    }
    Ok(sibling)
}

#[cfg(unix)]
fn is_executable(path: &Path) -> Result<bool, String> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = path
        .metadata()
        .map_err(|error| format!("failed to inspect {}: {error}", path.display()))?;
    Ok(metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> Result<bool, String> {
    Ok(path.is_file())
}

#[cfg(target_os = "macos")]
pub(super) fn launchd_manager<'a, R: CommandRunner>(
    runner: &'a R,
    environment_paths: &[(String, PathBuf)],
) -> Result<LaunchdManager<'a, R>, String> {
    Ok(LaunchdManager::with_environment_paths(
        runner,
        current_uid(runner)?,
        pontia_clients::service_path_variables(),
        environment_paths,
        Vec::new(),
    ))
}

#[cfg(target_os = "macos")]
pub(super) fn current_uid<R: CommandRunner>(runner: &R) -> Result<u32, String> {
    let output = runner.run("id", &["-u".to_string()])?;
    if output.code != 0 {
        return Err(format!("id -u failed: {}", output.stderr.trim()));
    }
    output
        .stdout
        .trim()
        .parse()
        .map_err(|error| format!("id -u returned an invalid user ID: {error}"))
}
