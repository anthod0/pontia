use std::{
    collections::HashMap,
    env,
    path::{Path, PathBuf},
};

#[cfg(target_os = "macos")]
use crate::service::{current_uid, launchd_manager};
use crate::{AutoUpdate, service::user_home};
#[cfg(target_os = "macos")]
use pontia::manager::LaunchdManager;
#[cfg(target_os = "linux")]
use pontia::manager::SystemdManager;
use pontia::{
    lifecycle::{Lifecycle, RunState, ServiceManager},
    manager::ProcessCommandRunner,
    runtime_io::{FileDefinitionStore, HttpHealthProbe},
};
use pontia_config::AppConfig;
use pontia_runtime::local_service::DefinitionStore;

pub struct PreparedUpdate(pontia_update::PreparedUpdate);

pub async fn prepare() -> Result<Option<PreparedUpdate>, String> {
    pontia_update::prepare(
        "pontia",
        &["pontia", "pontiad"],
        Some(pontia_version::version()),
    )
    .await
    .map(|update| update.map(PreparedUpdate))
}

impl PreparedUpdate {
    pub fn product_version(&self) -> &str {
        self.0.product_version()
    }

    pub fn daemon_path(&self) -> PathBuf {
        self.0.directory().join("pontiad")
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn ensure_no_unmanaged_daemon(&self) -> Result<(), String> {
        pontia_update::ensure_not_running(&self.daemon_path())
    }

    pub fn install(self, restart: impl FnMut() -> Result<(), String>) -> Result<String, String> {
        let version = self.0.product_version().to_owned();
        self.0.install(restart)?;
        Ok(version)
    }
}

pub(super) fn run_auto_update(command: AutoUpdate) -> Result<bool, String> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let runner = ProcessCommandRunner;
        #[cfg(target_os = "linux")]
        let (manager, directory) = (
            SystemdManager::new(&runner),
            match env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
                Some(path) if path.is_absolute() => path,
                _ => user_home()?.join(".config"),
            }
            .join("systemd/user"),
        );
        #[cfg(target_os = "macos")]
        let (manager, directory) = (
            LaunchdManager::new(&runner, current_uid(&runner)?),
            user_home()?.join("Library/LaunchAgents"),
        );
        match command {
            AutoUpdate::Enable => {
                let cli = env::current_exe().map_err(|error| error.to_string())?;
                manager.enable_auto_update(&directory, &cli)?;
                println!("Automatic updates enabled.");
            }
            AutoUpdate::Disable => {
                manager.disable_auto_update(&directory)?;
                println!("Automatic updates disabled.");
            }
            AutoUpdate::Status => println!("{}", manager.auto_update_status()?),
        }
        Ok(true)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    Err(format!(
        "Automatic updates require systemd on Linux or launchd on macOS ({command:?})."
    ))
}

pub(super) async fn run_update(
    mut progress: impl FnMut(pontia_runtime::self_update::Phase, &str) -> Result<(), String>,
) -> Result<bool, String> {
    let runner = ProcessCommandRunner;
    #[cfg(target_os = "linux")]
    let (manager, config) = {
        let manager = SystemdManager::with_environment_paths(
            &runner,
            pontia_clients::service_path_variables(),
            &[],
        );
        // Resolve the installed service's configuration, not the invoking shell's PONTIA_HOME.
        let config = if Path::new("/run/systemd/system").is_dir() {
            update_service_config(&manager, &user_home()?, false)?
        } else {
            None
        };
        (manager, config)
    };
    #[cfg(target_os = "macos")]
    let (manager, config) = {
        let manager = launchd_manager(&runner, &[])?;
        // A loaded KeepAlive job can restart while its process is temporarily absent,
        // so keep treating stopped or failed loaded jobs as managed during replacement.
        let config = update_service_config(&manager, &user_home()?, true)?;
        (manager, config)
    };
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use pontia_runtime::self_update::Phase;
        let Some(update) = prepare().await? else {
            progress(Phase::MaintainingClients, pontia_version::version())?;
            maintain_updated_clients(config.as_ref(), &manager, pontia_version::version()).await?;
            return Ok(true);
        };
        progress(Phase::Installing, update.product_version())?;
        if config.is_some() && manager.running_executable()? != update.daemon_path() {
            return Err("the running service belongs to another Pontia installation; run its sibling pontia update instead".into());
        }
        if config.is_none() {
            update.ensure_no_unmanaged_daemon()?;
        }
        let version = update.install(|| {
            if let Some(config) = &config {
                eprintln!("Restarting Pontia and waiting for it to become healthy...");
                Lifecycle::new(&manager, &FileDefinitionStore, &HttpHealthProbe).restart(config)?;
            }
            Ok(())
        })?;
        progress(Phase::MaintainingClients, &version)?;
        maintain_updated_clients(config.as_ref(), &manager, &version).await?;
        Ok(true)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        Err("pontia update supports only Linux and macOS".into())
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn maintain_updated_clients(
    config: Option<&AppConfig>,
    manager: &impl ServiceManager,
    version: &str,
) -> Result<(), String> {
    let Some(config) = config else {
        eprintln!("Client integration maintenance skipped: no managed service was restored.");
        return Ok(());
    };
    let entries = pontia::client::ClientApi::new(config)?.list().await?;
    let home = user_home()?;
    let definition = FileDefinitionStore
        .read(&manager.definition_path(&home))?
        .ok_or("The restored service definition is missing")?;
    let mut vars: HashMap<String, String> = env::vars().collect();
    for name in pontia_clients::service_path_variables() {
        vars.remove(name);
    }
    for (name, path) in manager.persisted_client_paths(&definition)? {
        vars.insert(name, path.to_string_lossy().into_owned());
    }
    vars.insert(
        "PONTIA_HOME".into(),
        config.pontia_home.display().to_string(),
    );
    pontia::client_maintenance::maintain_enabled(
        &entries,
        &pontia_clients::integrations_for_version(version),
        &vars,
        &home,
        &ProcessCommandRunner,
        &FileDefinitionStore,
    )
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn update_service_config<M: ServiceManager>(
    manager: &M,
    home: &Path,
    restart_loaded: bool,
) -> Result<Option<AppConfig>, String> {
    use pontia::lifecycle::DefinitionStore;
    let Some(definition) = FileDefinitionStore.read(&manager.definition_path(home))? else {
        return Ok(None);
    };
    let status = manager.status()?;
    match status.run_state {
        RunState::Starting => {
            return Err("Pontia is starting; retry the update once it has settled".into());
        }
        RunState::Running => {}
        RunState::Stopped | RunState::Failed if restart_loaded && status.loaded => {}
        RunState::Stopped | RunState::Failed => return Ok(None),
    }
    let pontia_home = manager.persisted_home(&definition)?;
    pontia_config::AppConfig::from_vars(&HashMap::from([(
        "PONTIA_HOME".to_string(),
        pontia_home.display().to_string(),
    )]))
    .map(Some)
    .map_err(|error| error.to_string())
}
