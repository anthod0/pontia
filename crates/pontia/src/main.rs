mod bot;
mod command_output;
mod cowork;
mod diagnostics;
mod initialization;
mod login;
mod mcp;
mod memory;
mod profile;
mod remote;
mod schedule;
mod service;
mod shutdown;
mod trigger;
mod update;
mod workflow;

use std::{collections::HashMap, env, path::PathBuf, process::ExitCode};

use clap::{
    CommandFactory, FromArgMatches, Parser, Subcommand,
    builder::{StyledStr, TypedValueParser},
};
use initialization::{
    InitRunner, RealInitPlatform, RealInitRunner, RealRemoteSetup, RemoteSetup, run_init,
};
use pontia::{lifecycle::RemoteServiceState, setup};
use service::{
    LifecycleCommand, apply_remote_edge, restart_service_for_remote_config, run_diagnostics,
    run_lifecycle, run_uninstall, sibling_pontiad, user_home,
};
use update::{run_auto_update, run_update};

const ROOT_HELP: &str = "\
Configuration and state live in $PONTIA_HOME (default: ~/.pontia).

For documentation, see https://pontia.dev/llms.txt
Source code: https://github.com/anthod0/pontia\n";

const AGENT_TOOLS: [&str; 7] = [
    "trigger", "workflow", "bot", "profile", "schedule", "cowork", "mcp",
];

const INIT_HELP: &str = "\
Prompts on the terminal. Rerunning checks the service and defaults to enabled clients.
Keeps the existing API token and Workspace roots. Unselected clients are left unchanged.
Use 'pontia setup [CLIENT]' to install or repair one integration later.

For setup without prompts, see https://pontia.dev/docs/initialization.md#non-interactive-initialization\n";

const LOGIN_HELP: &str = "\
Prints a URL and a one-time code, then waits until the user approves them in a browser.
Saves the credential to $PONTIA_HOME/auth.json, then registers this machine for remote access
using the default Edge and local hostname.";

const UP_HELP: &str = "\
Creates the API token if missing and restarts a running service.
Refreshes the service PATH from this terminal, keeping absolute directories in order.
Run after editing $PONTIA_HOME/config.toml. The printed Dashboard URL contains the token.

For configuration options, see https://pontia.dev/docs/configuration.md\n";

const UPDATE_HELP: &str = "\
Restarts a running service. Agents continue working during the restart.
To install a specific release, see https://pontia.dev/docs/updating.md\n";

const DOWN_HELP: &str = "Configuration and state are kept; run 'pontia up' to start again.";

const COMPLETIONS_HELP: &str = "\
bash: add 'source <(pontia completions bash)' to ~/.bashrc
zsh:  add 'source <(pontia completions zsh)' to ~/.zshrc
fish: pontia completions fish > ~/.config/fish/completions/pontia.fish";

const STATUS_HELP: &str = "\
Exits 0 only when the service is running and HTTP is healthy.

Run 'pontia doctor' for detailed checks and repair hints.";

#[derive(Debug, Parser)]
#[command(
    name = "pontia",
    version = pontia_version::version(),
    about = "Control Pontia from the command line",
    after_help = ROOT_HELP
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Configure Pontia interactively and start its per-user service
    #[command(after_help = INIT_HELP)]
    Init,
    /// Install or repair local Agent Client integrations
    #[command(
        after_help = "Select clients when omitted. Configures and enables selected clients without starting or restarting pontiad.\nRun 'pontia up' to start the service.\nRun 'pontia init' to initialize or check the whole installation."
    )]
    Setup {
        /// Agent Client to configure
        client: Option<String>,
    },
    #[command(hide = true)]
    InstallSetup {
        client: String,
        #[arg(long)]
        upgrade: bool,
    },
    #[command(hide = true)]
    SetupWorker { client: String },
    /// Manage Agent Client settings through the Pontia service
    Client(pontia::client::ClientCommand),
    /// Sign in to Pontia Cloud
    #[command(after_help = LOGIN_HELP)]
    Login {
        /// Open the device authorization page in the default browser
        #[arg(long)]
        open: bool,
    },
    /// Configure remote device access
    Remote(remote::RemoteCommand),
    /// Install and start the per-user Pontia service
    #[command(after_help = UP_HELP)]
    Up,
    /// Update pontia and pontiad to the latest stable release
    #[command(after_help = UPDATE_HELP)]
    Update,
    #[command(hide = true)]
    UpdateWorker { operation_id: uuid::Uuid },
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[command(hide = true)]
    MaintainUpdatedClients { pontia_home: PathBuf },
    /// Inspect or remove an existing automatic update schedule
    #[command(subcommand)]
    AutoUpdate(AutoUpdate),
    /// Remove local integrations, shell configuration, and autostart services
    #[command(
        after_help = "Keeps pontia and pontiad, configuration, credentials, history, and cloud registration.\nRemoves Pontia-managed Pi and Codex installations. Keeps other Agent Client installations and native conversations. Run pontia init to set up again."
    )]
    Uninstall {
        /// Apply the displayed cleanup without prompting
        #[arg(short = 'y', long)]
        yes: bool,
        /// Stop agents started by Pontia before removing integrations
        #[arg(long)]
        force: bool,
    },
    /// Stop and disable the per-user Pontia service
    #[command(after_help = DOWN_HELP)]
    Down {
        /// Stop agents started by Pontia before stopping the service
        #[arg(long)]
        force: bool,
    },
    /// Show service health, the signed-in user, and remote registration
    #[command(after_help = STATUS_HELP)]
    Status,
    /// Check service, configuration, login, and remote access
    Doctor,
    /// Print a shell completion script
    #[command(after_help = COMPLETIONS_HELP)]
    Completions {
        /// Shell to generate the script for
        shell: clap_complete::Shell,
    },
    /// Reply to Cowork requests
    Cowork(cowork::CoworkCommand),
    /// Inspect built-in MCP apps and manage custom servers
    #[command(subcommand)]
    Mcp(mcp::Command),
    /// Manage local memory search
    #[command(subcommand)]
    Memory(memory::Command),
    /// Manage shared Agent Profiles
    Profile(profile::ProfileArgs),
    /// Manage local cron schedules
    Schedule(schedule::ScheduleCommand),
    /// Manage triggers that notify a Bot, topic or Session
    Trigger(Box<trigger::TriggerCommand>),
    /// Run and interact with Workflows
    Workflow(workflow::WorkflowCommand),
    /// Use tools for the current Bot, retrieval or dreaming Session
    Bot(bot::BotCommand),
}

#[derive(Debug, Subcommand)]
enum AutoUpdate {
    /// Stop and remove the per-user update schedule
    Disable,
    /// Show the schedule and available run times
    Status,
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::from_arg_matches(&cli_command().get_matches()).unwrap_or_else(|e| e.exit());
    match execute(cli.command).await {
        Ok(operational) if operational => ExitCode::SUCCESS,
        Ok(_) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("pontia: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Lists Agent tools in their own section of `pontia --help`, after the commands for people.
fn cli_command() -> clap::Command {
    use std::fmt::Write as _;

    let mut command = Cli::command();
    let styles = command.get_styles();
    let (header, literal) = (styles.get_header(), styles.get_literal());
    let width = AGENT_TOOLS.iter().map(|name| name.len()).max().unwrap_or(0);
    let mut template = StyledStr::new();
    let _ = write!(
        template,
        "{{before-help}}{{about-with-newline}}\n{{usage-heading}} {{usage}}\n\n\
         {header}Commands:{header:#}\n{{subcommands}}\n\n\
         {header}Agent tools:{header:#}"
    );
    for name in AGENT_TOOLS {
        let about = command
            .find_subcommand(name)
            .and_then(clap::Command::get_about)
            .map(StyledStr::to_string)
            .unwrap_or_default();
        let _ = write!(template, "\n  {literal}{name:<width$}{literal:#}  {about}");
    }
    let _ = write!(
        template,
        "\n\n{header}Options:{header:#}\n{{options}}{{after-help}}"
    );
    for name in AGENT_TOOLS {
        command = command.mut_subcommand(name, |tool| tool.hide(true));
    }
    let integrations = pontia_clients::integrations();
    let clients: Vec<&'static str> = integrations
        .iter()
        .map(|client| client.setup_name())
        .chain(setup::acp_keys())
        .collect();
    command = command.mut_subcommand("setup", |setup| {
        setup.mut_arg("client", |arg| {
            arg.value_parser(
                clap::builder::PossibleValuesParser::new(clients).map(move |name| {
                    integrations
                        .iter()
                        .find(|client| client.setup_name() == name)
                        .map_or(name, |client| client.client_type().to_string())
                }),
            )
        })
    });
    command.help_template(template)
}

async fn execute(command: Command) -> Result<bool, String> {
    execute_with(command, &RealInitRunner, &RealRemoteSetup).await
}

async fn execute_with<I: InitRunner, R: RemoteSetup>(
    command: Command,
    init_runner: &I,
    remote_setup: &R,
) -> Result<bool, String> {
    match command {
        Command::Init => run_init(init_runner, remote_setup).await,
        Command::Setup { client } => {
            let vars = env::vars().collect();
            setup::run_interactive(client.as_deref(), &vars, &RealInitPlatform)?;
            Ok(true)
        }
        Command::InstallSetup { client, upgrade } => {
            setup::installed(
                &client,
                upgrade,
                &mut std::io::stdout(),
                &env::vars().collect(),
                &RealInitPlatform,
            )?;
            Ok(true)
        }
        Command::SetupWorker { client } => {
            let integration = pontia_clients::integrations()
                .into_iter()
                .find(|entry| entry.client_type() == client)
                .ok_or_else(|| format!("Unknown setup integration: {client}"))?;
            let home = env::var_os("PONTIA_HOME")
                .map(PathBuf::from)
                .ok_or("PONTIA_HOME is required")?;
            let cli = env::current_exe().map_err(|error| error.to_string())?;
            pontia_runtime::client_operations::run_setup(
                &home,
                &cli,
                &client,
                integration.client_key(),
                integration.setup_name(),
            )
            .map_err(|error| error.to_string())?;
            Ok(true)
        }
        Command::Client(command) => {
            let config = pontia_config::AppConfig::from_env().map_err(|error| error.to_string())?;
            println!("{}", pontia::client::run(command, &config).await?);
            Ok(true)
        }
        Command::Login { open } => {
            let vars: HashMap<String, String> = env::vars().collect();
            let planned_id = remote_setup.planned_device_id(&vars)?;
            remote_setup.login(&vars, &planned_id, open).await?;
            remote_setup
                .finish_remote_enable(&vars, Some(planned_id), false)
                .await?;
            Ok(true)
        }
        Command::Cowork(command) => {
            println!("{}", cowork::run(command, &env::vars().collect()).await?);
            Ok(true)
        }
        Command::Memory(command) => {
            memory::run(command).await?;
            Ok(true)
        }
        Command::Bot(command) => {
            bot::run(command).await?;
            Ok(true)
        }
        Command::Mcp(command) => {
            mcp::run(command).await?;
            Ok(true)
        }
        Command::Profile(args) => {
            profile::run(args.command, args.json).await?;
            Ok(true)
        }
        Command::Trigger(command) => {
            trigger::run(*command).await?;
            Ok(true)
        }
        Command::Schedule(command) => {
            schedule::run(command).await?;
            Ok(true)
        }
        Command::Workflow(command) => {
            workflow::run(command).await?;
            Ok(true)
        }
        Command::Remote(command) => {
            let vars: HashMap<String, String> = env::vars().collect();
            match remote::run(command, &vars).await? {
                remote::ServiceRestart::Required => restart_service_for_remote_config()?,
                remote::ServiceRestart::NotRequired => {}
                remote::ServiceRestart::ApplyEdge { edge_id } => {
                    let outcome = apply_remote_edge().map_err(|error| format!(
                        "Edge target {edge_id} is saved, but the service could not apply it: {error}. Fix the service and run `pontia up` to apply the saved target (or restart an unmanaged pontiad manually)."
                    ))?;
                    match outcome {
                        RemoteServiceState::Restarted => println!(
                            "Service restarted. Remote connectivity has not been verified; reconnect or refresh the Dashboard."
                        ),
                        RemoteServiceState::Stopped => println!(
                            "Service is stopped. The saved Edge target will apply on the next `pontia up`."
                        ),
                        RemoteServiceState::Unmanaged => println!(
                            "The service for this configuration is not managed here. Restart pontiad manually to apply the saved Edge target, then refresh the Dashboard."
                        ),
                    }
                }
            }
            Ok(true)
        }
        Command::AutoUpdate(command) => run_auto_update(command),
        Command::Update => run_update(|_, _| Ok(())).await,
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        Command::MaintainUpdatedClients { pontia_home } => {
            update::run_client_maintenance(&pontia_home).await
        }
        Command::UpdateWorker { operation_id } => {
            let home = env::var_os("PONTIA_HOME")
                .map(PathBuf::from)
                .ok_or("PONTIA_HOME is required")?;
            let mut worker = pontia_runtime::self_update::Worker::claim(&home, operation_id)
                .map_err(|e| e.to_string())?;
            let result = run_update(|phase, version| {
                worker.progress(phase, version).map_err(|e| e.to_string())
            })
            .await;
            worker
                .finish(result.as_ref().err().cloned())
                .map_err(|e| e.to_string())?;
            result
        }
        Command::Uninstall { yes, force } => run_uninstall(yes, force).await,
        Command::Up => run_lifecycle(LifecycleCommand::Up).await,
        Command::Down { force } => run_lifecycle(LifecycleCommand::Down { force }).await,
        Command::Status => run_diagnostics(false).await,
        Command::Doctor => run_diagnostics(true).await,
        Command::Completions { shell } => {
            clap_complete::generate(shell, &mut cli_command(), "pontia", &mut std::io::stdout());
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pontia::init;
    use std::cell::{Cell, RefCell};

    struct FakeInitRunner {
        outcome: Option<init::InitOutcome>,
    }

    impl InitRunner for FakeInitRunner {
        fn run(
            &self,
            _vars: &HashMap<String, String>,
        ) -> Result<Option<init::InitOutcome>, String> {
            Ok(self.outcome.clone())
        }
    }

    struct FakeRemoteSetup {
        signed_in: bool,
        authenticated: Cell<bool>,
        login_browser: Cell<Option<bool>>,
        confirmation_count: Cell<usize>,
        completed: RefCell<Vec<(Option<String>, bool)>>,
    }

    impl FakeRemoteSetup {
        fn new(signed_in: bool) -> Self {
            Self {
                signed_in,
                authenticated: Cell::new(signed_in),
                login_browser: Cell::new(None),
                confirmation_count: Cell::new(0),
                completed: RefCell::new(Vec::new()),
            }
        }
    }

    impl RemoteSetup for FakeRemoteSetup {
        fn planned_device_id(&self, _vars: &HashMap<String, String>) -> Result<String, String> {
            Ok("planned-device".to_string())
        }

        fn has_valid_credential(&self, _vars: &HashMap<String, String>) -> Result<bool, String> {
            Ok(self.signed_in)
        }

        fn confirm_enable(&self) -> Result<bool, String> {
            self.confirmation_count
                .set(self.confirmation_count.get() + 1);
            Ok(true)
        }

        async fn login(
            &self,
            _vars: &HashMap<String, String>,
            _planned_id: &str,
            open_verification_browser: bool,
        ) -> Result<(), String> {
            self.login_browser.set(Some(open_verification_browser));
            self.authenticated.set(true);
            Ok(())
        }

        async fn finish_remote_enable(
            &self,
            _vars: &HashMap<String, String>,
            planned_id: Option<String>,
            open_remote_dashboard: bool,
        ) -> Result<(), String> {
            if !self.authenticated.get() {
                return Err("remote enable ran before login completed".to_string());
            }
            self.completed
                .borrow_mut()
                .push((planned_id, open_remote_dashboard));
            Ok(())
        }
    }

    #[test]
    fn agent_tools_are_subcommands() {
        let command = Cli::command();
        for name in AGENT_TOOLS {
            assert!(command.find_subcommand(name).is_some(), "{name}");
        }
    }

    #[test]
    fn cli_command_is_valid() {
        cli_command().debug_assert();
    }

    #[test]
    fn auto_update_accepts_status_and_disable_but_rejects_enable() {
        for action in ["status", "disable"] {
            Cli::try_parse_from(["pontia", "auto-update", action]).unwrap();
        }
        let error = Cli::try_parse_from(["pontia", "auto-update", "enable"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::InvalidSubcommand);
    }

    #[test]
    fn setup_client_names_select_the_registered_integrations() {
        for (name, expected) in [
            ("claude", "claude-agent"),
            ("codex", "codex"),
            ("pi", "pi"),
            ("opencode", "opencode"),
            ("kiro", "kiro"),
            ("grok", "grok"),
            ("antigravity", "antigravity"),
        ] {
            let matches = cli_command()
                .try_get_matches_from(["pontia", "setup", name])
                .unwrap();
            let cli = Cli::from_arg_matches(&matches).unwrap();
            assert!(
                matches!(cli.command, Command::Setup { client: Some(client) } if client == expected)
            );
        }
    }

    #[test]
    fn completions_cover_hidden_agent_tools_and_setup_clients() {
        let mut script = Vec::new();
        clap_complete::generate(
            clap_complete::Shell::Bash,
            &mut cli_command(),
            "pontia",
            &mut script,
        );
        let script = String::from_utf8(script).unwrap();
        for word in AGENT_TOOLS
            .iter()
            .chain(&["claude", "kiro", "grok", "antigravity"])
        {
            assert!(script.contains(word), "{word}");
        }
    }

    #[tokio::test]
    async fn login_command_authenticates_before_finishing_remote_enable() {
        let init_runner = FakeInitRunner { outcome: None };
        for (args, open) in [
            (vec!["pontia", "login"], false),
            (vec!["pontia", "login", "--open"], true),
        ] {
            let remote_setup = FakeRemoteSetup::new(false);
            let command = Cli::try_parse_from(args).unwrap().command;
            assert!(
                execute_with(command, &init_runner, &remote_setup)
                    .await
                    .unwrap()
            );
            assert_eq!(remote_setup.login_browser.get(), Some(open));
            assert_eq!(
                *remote_setup.completed.borrow(),
                vec![(Some("planned-device".to_string()), false)]
            );
        }
    }

    #[tokio::test]
    async fn signed_in_init_rerun_enables_remote_without_login_or_confirmation() {
        let init_runner = FakeInitRunner {
            outcome: Some(init::InitOutcome {
                local_dashboard_url: "http://127.0.0.1/dashboard".to_string(),
            }),
        };
        let remote_setup = FakeRemoteSetup::new(true);

        assert!(
            execute_with(Command::Init, &init_runner, &remote_setup)
                .await
                .unwrap()
        );

        assert_eq!(remote_setup.confirmation_count.get(), 0);
        assert_eq!(remote_setup.login_browser.get(), None);
        assert_eq!(*remote_setup.completed.borrow(), vec![(None, true)]);
    }
}
