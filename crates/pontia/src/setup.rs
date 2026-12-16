use std::{
    collections::HashMap,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
};

use pontia_agent_control::client_contract::{
    ClientConfiguration, ClientIntegration, DetectionContext, DetectionStatus,
};
use pontia_config::AppConfig;
use pontia_runtime::local_service::{CommandRunner, DefinitionStore};

use crate::{
    init::{interactive_agent_selection, line_agent_selection, validated_user_home},
    local_config, terminal,
};

static ACP: LazyLock<Arc<dyn ClientConfiguration>> = LazyLock::new(|| {
    pontia_clients::registration()
        .get("acp")
        .and_then(|client| client.configuration.clone())
        .expect("ACP configuration is registered")
});

pub fn acp_keys() -> impl Iterator<Item = &'static str> {
    static KEYS: LazyLock<Vec<String>> = LazyLock::new(|| ACP.keys());
    KEYS.iter().map(String::as_str)
}

enum Target {
    Integration(Arc<dyn ClientIntegration>),
    Acp(&'static str),
}

impl Target {
    fn name(&self) -> &'static str {
        match self {
            Self::Integration(client) => client.client_type(),
            Self::Acp(key) => key,
        }
    }

    fn identity(&self) -> (&str, &str) {
        match self {
            Self::Integration(client) => (client.client_type(), client.client_key()),
            Self::Acp(key) => ("acp", key),
        }
    }

    fn detected(&self, context: &DetectionContext<'_>) -> bool {
        match self {
            Self::Integration(client) => client.detect(context).status == DetectionStatus::Detected,
            Self::Acp(key) => check_acp(key, context).is_ok(),
        }
    }
}

fn check_acp(key: &str, context: &DetectionContext<'_>) -> Result<(), String> {
    let effective = ACP.resolve(key).map_err(|error| error.to_string())?;
    let detection = ACP.detect(&effective, context);
    if detection.status == DetectionStatus::Detected {
        return Ok(());
    }
    let command = effective["command"].as_str().unwrap_or(key);
    let detail = detection
        .detail
        .as_deref()
        .unwrap_or("executable not found");
    Err(format!("Cannot set up {key}: {command}: {detail}"))
}

pub trait SetupPlatform {
    fn integrations(&self) -> Vec<Arc<dyn ClientIntegration>>;
    fn command_runner(&self) -> &dyn CommandRunner;
    fn definition_store(&self) -> &dyn DefinitionStore;
    fn preflight(&self) -> Result<(), String>;
    fn fill_random(&self, bytes: &mut [u8]) -> Result<(), String>;
    fn start_service(
        &self,
        config: &AppConfig,
        config_changed: bool,
        environment_paths: &[(String, PathBuf)],
    ) -> Result<(), String>;
    fn persisted_environment_paths(
        &self,
        user_home: &Path,
    ) -> Result<Vec<(String, PathBuf)>, String>;
    fn service_running(&self, config: &AppConfig) -> Result<bool, String>;
    fn enable_client(&self, config: &AppConfig, client: &str, key: &str) -> Result<(), String>;
}

pub(crate) fn integration_vars<P: SetupPlatform>(
    vars: &HashMap<String, String>,
    user_home: &Path,
    platform: &P,
) -> Result<HashMap<String, String>, String> {
    let mut vars = vars.clone();
    for (name, path) in platform.persisted_environment_paths(user_home)? {
        vars.entry(name)
            .or_insert_with(|| path.to_string_lossy().into_owned());
    }
    Ok(vars)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SetupMode {
    Explicit,
    PostInstall,
    PostUpgrade,
}

pub fn run<R: BufRead, W: Write, P: SetupPlatform>(
    client: Option<&str>,
    input: &mut R,
    output: &mut W,
    vars: &HashMap<String, String>,
    platform: &P,
) -> Result<(), String> {
    run_with_selector(
        client,
        input,
        output,
        vars,
        platform,
        SetupMode::Explicit,
        line_agent_selection,
    )
}

pub fn run_interactive<P: SetupPlatform>(
    client: Option<&str>,
    vars: &HashMap<String, String>,
    platform: &P,
) -> Result<(), String> {
    run_with_selector(
        client,
        &mut io::stdin().lock(),
        &mut io::stdout().lock(),
        vars,
        platform,
        SetupMode::Explicit,
        interactive_agent_selection,
    )
}

pub fn installed<P: SetupPlatform>(
    client: &str,
    upgrade: bool,
    output: &mut impl Write,
    vars: &HashMap<String, String>,
    platform: &P,
) -> Result<(), String> {
    run_with_selector(
        Some(client),
        &mut io::empty(),
        output,
        vars,
        platform,
        if upgrade {
            SetupMode::PostUpgrade
        } else {
            SetupMode::PostInstall
        },
        line_agent_selection,
    )
}

fn run_with_selector<R, W, P, S>(
    client: Option<&str>,
    input: &mut R,
    output: &mut W,
    vars: &HashMap<String, String>,
    platform: &P,
    mode: SetupMode,
    select: S,
) -> Result<(), String>
where
    R: BufRead,
    W: Write,
    P: SetupPlatform,
    S: FnOnce(&mut R, &mut W, &[&str], &[bool]) -> Result<Vec<usize>, String>,
{
    let mut targets = platform
        .integrations()
        .into_iter()
        .map(Target::Integration)
        .collect::<Vec<_>>();
    if mode == SetupMode::Explicit {
        targets.extend(acp_keys().map(Target::Acp));
    }
    let config = local_config::load(vars)?;
    let user_home = validated_user_home(vars)?;
    let vars = integration_vars(vars, &user_home, platform)?;
    let context = DetectionContext {
        vars: &vars,
        pontia_home: &config.pontia_home,
    };
    let selected = match client {
        Some(name) => vec![
            targets
                .iter()
                .position(|client| client.name() == name)
                .ok_or_else(|| format!("unsupported Agent Client: {name}"))?,
        ],
        None => select(
            input,
            output,
            &targets.iter().map(Target::name).collect::<Vec<_>>(),
            &targets
                .iter()
                .map(|client| client.detected(&context))
                .collect::<Vec<_>>(),
        )?,
    };
    if selected.is_empty() {
        return Ok(());
    }
    let selected = selected
        .into_iter()
        .map(|index| &targets[index])
        .collect::<Vec<_>>();
    for target in &selected {
        if let Target::Acp(key) = target {
            check_acp(key, &context)?;
        }
    }
    if mode != SetupMode::PostUpgrade {
        if config.bind_addr.port() == 0 {
            return Err("bind_addr port 0 is not supported by pontia setup; \
                        configure a concrete service port"
                .into());
        }
        if mode == SetupMode::PostInstall {
            platform.preflight()?;
        }
    }
    let prepared = selected
        .iter()
        .filter_map(|target| match target {
            Target::Integration(client) => {
                Some(client.prepare(&vars, &user_home, platform.command_runner()))
            }
            Target::Acp(_) => None,
        })
        .collect::<Result<Vec<_>, _>>()?;
    for setup in &prepared {
        for line in terminal::summary_lines(&setup.summary(), false) {
            writeln!(output, "{line}").map_err(|error| error.to_string())?;
        }
        setup.preflight(platform.command_runner())?;
    }
    for setup in &prepared {
        setup.install(platform.command_runner(), platform.definition_store())?;
        writeln!(output, "{}", terminal::success(setup.completion()))
            .map_err(|error| error.to_string())?;
        if let Some(next_steps) = setup.next_steps() {
            writeln!(output, "{next_steps}").map_err(|error| error.to_string())?;
        }
    }
    if mode == SetupMode::PostUpgrade {
        return Ok(());
    }
    let token = match config.external_api_token.as_ref() {
        Some(token) => token.clone(),
        None => local_config::generate_token(|bytes| platform.fill_random(bytes))?,
    };
    let changed = local_config::persist_token(&config, &token)?;
    let config = local_config::load(&vars)?;
    if mode == SetupMode::PostInstall {
        let paths = prepared
            .iter()
            .flat_map(|setup| setup.service_environment_paths())
            .collect::<Vec<_>>();
        platform.start_service(&config, changed, &paths)?;
        writeln!(
            output,
            "{}",
            terminal::success("Pontia service configuration verified")
        )
        .map_err(|error| error.to_string())?;
        return Ok(());
    }
    let running = platform.service_running(&config)?;
    if !running {
        enable_offline(&config, &selected)?;
    }
    for target in selected {
        if running {
            let (client, key) = target.identity();
            platform
                .enable_client(&config, client, key)
                .map_err(|error| {
                    format!(
                        "Failed to enable {}: {error}. Run `pontia up` and retry setup.",
                        target.name()
                    )
                })?;
        }
        writeln!(
            output,
            "{}",
            terminal::success(format!("Enabled {}", target.name()))
        )
        .map_err(|error| error.to_string())?;
    }
    if !running {
        writeln!(output, "Run `pontia up` to start the Pontia service.")
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn enable_offline(config: &AppConfig, selected: &[&Target]) -> Result<(), String> {
    let enable = || async {
        let db = pontia_storage_sqlite::connect_sqlite(&config.database_url).await?;
        if config.run_migrations {
            pontia_storage_sqlite::run_migrations(&db).await?;
        }
        let clients = pontia_agent_control::agent_clients::AgentClientService::new(
            db,
            pontia_clients::registration(),
        );
        for target in selected {
            let (client, key) = target.identity();
            clients.save(client, key, true).await?;
        }
        Ok(())
    };
    // Setup also runs inside the CLI's Tokio runtime.
    std::thread::scope(|scope| {
        scope
            .spawn(|| -> pontia_core::Result<()> {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?
                    .block_on(enable())
            })
            .join()
            .map_err(|_| "Offline client enablement panicked".to_string())?
            .map_err(|error| format!("Failed to enable clients locally: {error}"))
    })
}
