mod app_target_dispatcher;
mod background;
mod e2e_identity;
mod initialization;
mod shell_env;
mod shutdown;
mod uploads;
mod webhook;
use background::BackgroundTasks;
use pontia_agent_control::client_contract::ClientServicePhase;
use pontia_core::error::Result;
use pontia_http as http;
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[derive(Debug, PartialEq)]
enum Command {
    Serve,
    Shutdown,
    StdioRelay,
    EmbedWorker,
    ExecAccountShell,
    PrintEnv(String),
    Version,
    Help,
}

fn parse_command(
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> std::result::Result<Command, String> {
    let Some(arg) = args.next() else {
        return Ok(Command::Serve);
    };
    let command = match arg.to_str() {
        Some("--exec-account-shell") => return Ok(Command::ExecAccountShell),
        Some("--print-env") => Command::PrintEnv(
            args.next()
                .and_then(|arg| arg.into_string().ok())
                .ok_or("expected a UTF-8 probe marker after --print-env")?,
        ),
        Some("--stdio-relay") => Command::StdioRelay,
        Some("--embed-worker") => Command::EmbedWorker,
        Some("shutdown") => Command::Shutdown,
        Some("--version" | "-V") => Command::Version,
        Some("--help" | "-h") => Command::Help,
        _ => return Err(format!("unknown argument {arg:?}")),
    };
    if let Some(extra) = args.next() {
        return Err(format!("unexpected argument {extra:?} after {arg:?}"));
    }
    Ok(command)
}

fn main() -> Result<()> {
    let command = parse_command(std::env::args_os().skip(1)).unwrap_or_else(|message| {
        eprintln!("pontiad: {message}. See 'pontiad --help'.");
        std::process::exit(2);
    });
    match command {
        Command::Version => println!("pontiad {}", pontia_version::version()),
        Command::Help => println!(
            "Usage: pontiad [shutdown | -h | --help | -V | --version]\n\nRun without arguments to start the daemon."
        ),
        Command::ExecAccountShell => shell_env::exec_account_shell()?,
        Command::PrintEnv(marker) => shell_env::print(&marker)?,
        Command::Serve => {
            let delta = shell_env::probe();
            for (key, value) in &delta {
                // SAFETY: startup is single-threaded until run creates the Tokio runtime.
                unsafe { std::env::set_var(key, value) };
            }
            let _ = pontia_runtime::SHELL_ENVIRONMENT.set(delta);
            let config = pontia_config::AppConfig::from_env()?;
            // Client probes also copy the daemon environment into explicit environment maps.
            for name in pontia_runtime::SESSION_ENVIRONMENT_VARIABLES {
                // SAFETY: startup is still single-threaded before run creates the Tokio runtime.
                unsafe { std::env::remove_var(name) };
            }
            return run(serve_daemon(config));
        }
        Command::EmbedWorker => {
            let home = pontia_config::pontia_home(&std::env::vars().collect())?;
            if let Err(error) = pontia_memory::run_worker(home) {
                eprintln!("embedding worker: {error:#}");
                std::process::exit(1);
            }
        }
        Command::StdioRelay => return run(pontia_clients::run_stdio_relay()),
        Command::Shutdown => {
            return run(async {
                if let Err(error) = shutdown::run().await {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
                Ok(())
            });
        }
    }
    Ok(())
}

#[tokio::main]
async fn run(command: impl Future<Output = Result<()>>) -> Result<()> {
    command.await
}

async fn serve_daemon(config: pontia_config::AppConfig) -> Result<()> {
    init_tracing();
    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;
    let app_state = initialization::initialize(&config).await?;
    app_state
        .settings()
        .initialize_semantic(config.memory.semantic.enabled)
        .await
        .map_err(pontia_core::error::Error::Unavailable)?;
    let shutdown = app_state.control().shutdown();
    let inbox = app_state.control().inbox_commands();
    let mut background = BackgroundTasks::default();
    let server = serve(config, app_state, listener, &mut background).await;
    shutdown.notify();
    let tasks = background.join().await;
    inbox.stop_scheduling().await;
    server.and(tasks)
}

async fn serve(
    config: pontia_config::AppConfig,
    app_state: pontia_application::AppState,
    listener: tokio::net::TcpListener,
    background: &mut BackgroundTasks,
) -> Result<()> {
    let bound_addr = listener.local_addr()?;
    let transports = app_state
        .control()
        .clients()
        .start_services(app_state.control().clone(), ClientServicePhase::Transport)
        .await?;
    background.spawn_service(transports.join());
    let cache_control = app_state.control().clone();
    background.spawn(async move { cache_control.run_timeline_cache_cleanup().await });
    let inbox = app_state.control().inbox_commands();
    let runtime_observer = app_state.control().runtime_observer();
    background.spawn(runtime_observer.run(app_state.control().shutdown().subscribe()));
    let observers = app_state
        .control()
        .clients()
        .start_services(app_state.control().clone(), ClientServicePhase::Observation)
        .await?;
    background.spawn_service(observers.join());
    let workflows = pontia_workflow::WorkflowState::new(app_state.db(), app_state.control())
        .await?
        .with_application_target(pontia_bot::conversation::workflow_delivery_target);
    let runtime = pontia_workflow::WorkflowRuntime::new(workflows.clone(), app_state.control());
    background.spawn_service(runtime.run(app_state.control().shutdown().subscribe()));
    let dashboard =
        http::dashboard::resolve_dashboard(&config.dashboard, &config.pontia_home).await;
    let agent_clients = app_state.agent_clients();
    agent_clients
        .warm_inspections(&pontia_agent_control::client_contract::DetectionContext {
            vars: &std::env::vars().collect(),
            pontia_home: &config.pontia_home,
        })
        .await?;
    let workflow_queries = pontia_workflow::WorkflowQueryService::new(workflows.clone());
    let schedules = pontia_schedule::ScheduleService::new(app_state.control().clone())
        .with_workflows(workflows.clone());
    let triggers = pontia_trigger::TriggerService::new(app_state.control().clone());
    let bots = pontia_bot::conversation::ConversationService::new(
        app_state.control().clone(),
        app_state.workspace_browser().roots,
    )
    .with_target_change_notify(triggers.x_stream_wakeup())
    .with_target_invalidation(|db, bot, topic| {
        Box::pin(async move {
            pontia_schedule::ScheduleService::disable_for_bot(db, bot, topic).await?;
            pontia_trigger::TriggerService::disable_for_bot(db, bot, topic).await
        })
    })
    .with_workflows(workflow_queries.clone())
    .with_tool_address(local_addr(bound_addr))
    .with_generation_limits(pontia_bot::conversation::GenerationLimits::new(
        config.bot.context_token_limit.get(),
        config.bot.context_window_percent,
    )?);
    let shutdown = app_state.control().shutdown();
    bots.records().migrate_shared_instructions().await?;
    bots.recover_peer_deliveries().await?;
    let dispatcher = app_target_dispatcher::AppTargetDispatcher {
        control: app_state.control().clone(),
        bots: bots.clone(),
    };
    let device = config
        .remote
        .as_ref()
        .and_then(|r| r.device_id.as_deref())
        .map(|id| {
            uuid::Uuid::parse_str(id)
                .ok()
                .filter(|id| id.get_version_num() == 7)
                .ok_or_else(|| pontia_core::Error::InvalidConfig {
                    key: "remote.device_id",
                    message: "must be a UUIDv7".into(),
                })
        })
        .transpose()?;
    let (edge_tx, edge_rx) = tokio::sync::watch::channel(false);
    let routes = std::sync::Arc::new(webhook::CloudRoutes {
        home: config.pontia_home.clone(),
        origin: config.auth_origin.clone(),
        device,
    });
    let triggers = triggers
        .with_secrets(std::sync::Arc::new(pontia_trigger::FileSecrets::new(
            &config.pontia_home,
        )))
        .with_webhooks(routes, edge_rx);
    background.spawn(
        triggers
            .clone()
            .run_engine(dispatcher.clone(), shutdown.subscribe()),
    );
    schedules.recover().await?;
    let schedule_events = schedules.register_events(dispatcher.clone()).await?;
    let schedule_shutdown = shutdown.subscribe();
    background.spawn_service(async move { schedule_events.run(schedule_shutdown).await });
    background.spawn_service(schedules.clone().run_scheduler(shutdown.subscribe()));
    background.spawn(
        workflows
            .clone()
            .run_delivery(dispatcher.clone(), shutdown.subscribe()),
    );
    let bot = http::BotState::new(app_state.clone(), bots.clone());

    info!(addr = %bound_addr, "starting pontia control plane");
    info!(url = %dashboard_url(bound_addr), "dashboard available");

    background.spawn(bot.bots().clone().run_generations(shutdown.subscribe()));
    background.spawn(bot.system_notices().run(shutdown.subscribe()));
    let failures = bot.bots().register_failures().await?;
    let failure_shutdown = shutdown.subscribe();
    background.spawn_service(async move { failures.run(failure_shutdown).await });
    let helper_events = bot.helpers().register_events().await?;
    let helper_shutdown = shutdown.subscribe();
    background.spawn_service(async move { helper_events.run(helper_shutdown).await });
    background.spawn(
        bot.helpers()
            .notification_delivery()
            .run(shutdown.subscribe()),
    );
    background.spawn(bot.dreaming().clone().run(shutdown.subscribe()));
    let cleanup_shutdown = shutdown.clone();
    let local_api = http::bot_local_router(bot.clone())
        .merge(http::trigger_local_router(
            app_state.clone(),
            triggers.clone(),
            bots.clone(),
            dispatcher.clone(),
        ))
        .merge(http::workflow_local_router(bot.clone(), workflows.clone()));
    let external_api = http::core_router(app_state.clone())
        .merge(http::dashboard_events_router(
            app_state.clone(),
            workflows.clone(),
        ))
        .merge(http::bot_router(bot).layer(axum::Extension(triggers.clone())))
        .merge(http::trigger_dashboard_router(
            bound_addr.port(),
            app_state.clone(),
            triggers.clone(),
            bots.clone(),
            dispatcher,
        ))
        .merge(http::schedule_dashboard_router(
            app_state.clone(),
            schedules.clone(),
            workflow_queries,
            bots.clone(),
        ))
        .merge(http::workflow_dashboard_router(
            app_state.clone(),
            workflows,
            bots.clone(),
        ));
    let admin_state = app_state.clone();
    let http_entrypoints = http::HttpEntrypoints::new(
        http::HttpState::new(app_state, dashboard),
        external_api,
        local_api,
        schedules,
        bots,
    );
    let mut tunnel = None;
    if let Some(device_id) = device {
        let (sessions, cloud_key) =
            e2e_identity::load(&config.pontia_home, device_id).map_err(|message| {
                pontia_core::error::Error::InvalidConfig {
                    key: "remote.device_id",
                    message,
                }
            })?;
        let ingress = http_entrypoints.e2e_tunnel(sessions);
        let maintenance = ingress.clone();
        let mut maintenance_shutdown = cleanup_shutdown.subscribe();
        background.spawn(async move {
            loop {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(60)) => maintenance.reap(),
                    _ = maintenance_shutdown.wait_for(|stop| *stop) => break,
                }
            }
        });
        let preview = pontiad::LocalPreviewProxy::new(
            bound_addr.port(),
            config.preview,
            device_id,
            cloud_key,
            cleanup_shutdown.subscribe(),
        );
        let handler = pontia_tunnel::DeviceRequestHandler::new(move |request| {
            let ingress = ingress.clone();
            let preview = preview.clone();
            let triggers = triggers.clone();
            async move {
                preview
                    .dispatch(
                        request,
                        async |req| ingress.handle(req).await,
                        async |id, req| triggers.handle_webhook(id, req).await,
                    )
                    .await
            }
        });
        let remote = pontia_tunnel::RemoteClient::new(
            &config.auth_origin,
            device_id,
            &config.pontia_home,
            handler,
        )
        .map_err(|error| pontia_core::error::Error::InvalidConfig {
            key: "PONTIA_AUTH_ORIGIN",
            message: error.to_string(),
        })?;
        tunnel = Some(remote.connection_state());
        background.spawn(webhook::track(remote.connection_state(), edge_tx));

        background.spawn(remote.run(cleanup_shutdown.subscribe()));
    }
    let home = config.pontia_home.clone();
    let status = axum::Router::new().route(
        "/remote/status",
        axum::routing::get(move || async move {
            let protocol = tunnel.as_ref().and_then(|rx| *rx.borrow());
            axum::Json(serde_json::json!({
                "home": home,
                "connected": protocol.is_some(),
                "protocol": protocol_name(protocol),
            }))
        }),
    );
    inbox.resume_pending().await?;
    background.spawn(uploads::run(
        config.pontia_home.clone(),
        config.uploads,
        cleanup_shutdown.subscribe(),
    ));
    let mut probe_shutdown = cleanup_shutdown.subscribe();
    background.spawn(async move {
        tokio::select! {
            _ = probe_shutdown.wait_for(|stop| *stop) => {}
            _ = agent_clients.probe_detected(config.pontia_home, true) => {}
        }
    });
    http::serve_with_shutdown_timeout(
        listener,
        http_entrypoints
            .local_http()
            .merge(http::local_admin_router(admin_state, status)),
        async move {
            shutdown_signal().await;
            shutdown.notify();
        },
        Duration::from_secs(5),
    )
    .await
}

fn protocol_name(protocol: Option<pontia_tunnel::protocol::TunnelProtocol>) -> &'static str {
    use pontia_tunnel::protocol::TunnelProtocol;
    match protocol {
        Some(TunnelProtocol::Mux) => "mux-v1",
        Some(TunnelProtocol::H2) => "h2-v1",
        None => "unknown",
    }
}

fn local_addr(addr: SocketAddr) -> SocketAddr {
    let host = if addr.ip().is_unspecified() {
        match addr.ip() {
            IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::LOCALHOST),
        }
    } else {
        addr.ip()
    };

    SocketAddr::new(host, addr.port())
}

fn dashboard_url(addr: SocketAddr) -> String {
    format!("http://{}/dashboard", local_addr(addr))
}

fn init_tracing() {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "pontia=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, dashboard_url, parse_command};
    use std::net::SocketAddr;

    #[test]
    fn tunnel_protocol_labels_distinguish_disconnect_and_legacy_edges() {
        use pontia_tunnel::protocol::TunnelProtocol;
        assert_eq!(super::protocol_name(None), "unknown");
        assert_eq!(super::protocol_name(Some(TunnelProtocol::Mux)), "mux-v1");
        assert_eq!(super::protocol_name(Some(TunnelProtocol::H2)), "h2-v1");
    }

    #[test]
    fn only_empty_arguments_select_daemon_startup() {
        let parse = |args: &[&str]| parse_command(args.iter().copied().map(Into::into));
        assert_eq!(parse(&[]), Ok(Command::Serve));
        assert_eq!(parse(&["--embed-worker"]), Ok(Command::EmbedWorker));
        for unknown in ["start", "--unknown"] {
            assert!(parse(&[unknown]).unwrap_err().contains(unknown));
        }
        for flag in ["--version", "-V"] {
            assert_eq!(parse(&[flag]), Ok(Command::Version));
        }
        for flag in ["--help", "-h"] {
            assert_eq!(parse(&[flag]), Ok(Command::Help));
        }
    }

    #[test]
    fn validates_trailing_arguments_except_for_shell_passthrough() {
        let parse = |args: &[&str]| parse_command(args.iter().copied().map(Into::into));
        for flag in [
            "shutdown",
            "--embed-worker",
            "--stdio-relay",
            "--help",
            "--version",
        ] {
            assert!(parse(&[flag, "extra"]).unwrap_err().contains("extra"));
        }
        assert!(parse(&["--print-env"]).is_err());
        assert_eq!(
            parse(&["--print-env", "marker"]),
            Ok(Command::PrintEnv("marker".into()))
        );
        assert!(parse(&["--print-env", "marker", "extra"]).is_err());
        assert_eq!(
            parse(&["--exec-account-shell", "-l", "-c", "true"]),
            Ok(Command::ExecAccountShell)
        );
    }

    #[test]
    fn dashboard_url_uses_loopback_for_unspecified_bind_address() {
        let addr: SocketAddr = "0.0.0.0:8080".parse().expect("valid socket addr");

        assert_eq!(dashboard_url(addr), "http://127.0.0.1:8080/dashboard");
    }

    #[test]
    fn dashboard_url_uses_configured_bind_address() {
        let addr: SocketAddr = "127.0.0.1:9090".parse().expect("valid socket addr");

        assert_eq!(dashboard_url(addr), "http://127.0.0.1:9090/dashboard");
    }
}
