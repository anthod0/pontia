use std::path::{PathBuf, absolute};

use anyhow::Result;
use clap::builder::TypedValueParser;
use clap::{Args, Parser, Subcommand};
use pontia_edge::{pending_init::PendingInit, port::parse_edge_port};
use uuid::Uuid;

mod auto_update;
mod cloud;
mod initialization;
mod saved_certificate;
mod service;
mod shutdown;
mod update;

const LOG_TARGET: &str = module_path!();

#[derive(Parser)]
#[command(
    about = "Pontia device connection service",
    version = pontia_version::version(),
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Initialize this edge endpoint, obtain a certificate, and install its service.
    Init(InitArgs),
    /// Retry the last incomplete initialization.
    Retry,
    /// Update pontia-edge to the latest stable release.
    Update {
        /// Skip updates while the Edge service is stopped.
        #[arg(long, hide = true)]
        automatic: bool,
    },
    /// Manage automatic stable-release updates.
    AutoUpdate {
        #[command(subcommand)]
        command: auto_update::Command,
    },
}

#[derive(Args)]
struct InitArgs {
    #[arg(long, value_parser = parse_edge_id)]
    edge_id: Uuid,
    #[arg(long)]
    ticket: String,
    #[arg(long, hide = true)]
    acme_staging: bool,
    /// Public HTTPS/WSS port (default 443). Automatic certificates also require public port 80.
    #[arg(long, value_parser = parse_edge_port)]
    port: Option<u16>,
    /// PEM certificate chain for a domain endpoint.
    #[arg(long, requires = "tls_key_path", value_parser = certificate_path_parser())]
    tls_cert_path: Option<PathBuf>,
    /// PEM private key for the domain certificate.
    #[arg(long, requires = "tls_cert_path", value_parser = certificate_path_parser())]
    tls_key_path: Option<PathBuf>,
    /// Base domain for wildcard previews.
    #[arg(long, value_name = "HOSTNAME", requires_all = ["preview_tls_cert_path", "preview_tls_key_path"], conflicts_with = "preview_ports")]
    preview_base_hostname: Option<String>,
    /// PEM certificate chain covering the preview wildcard.
    #[arg(long, value_name = "PATH", requires_all = ["preview_base_hostname", "preview_tls_key_path"], conflicts_with = "preview_ports", value_parser = certificate_path_parser())]
    preview_tls_cert_path: Option<PathBuf>,
    /// PEM private key for the preview certificate.
    #[arg(long, value_name = "PATH", requires_all = ["preview_base_hostname", "preview_tls_cert_path"], conflicts_with = "preview_ports", value_parser = certificate_path_parser())]
    preview_tls_key_path: Option<PathBuf>,
    /// Preview listener ranges, for example 20000-20099 or 3000-9999,20000-20099; use off to disable.
    #[arg(long)]
    preview_ports: Option<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Init(args)) => shutdown::run_until_shutdown(initialization::init(args)).await,
        Some(Command::Retry) => shutdown::run_until_shutdown(initialization::retry()).await,
        Some(Command::Update { automatic }) => update::run(automatic).await,
        Some(Command::AutoUpdate { command }) => auto_update::run(command).await,
        None => service::serve().await,
    }
}

fn certificate_path_parser() -> impl TypedValueParser<Value = PathBuf> {
    clap::builder::PathBufValueParser::new().try_map(absolute)
}

fn parse_edge_id(value: &str) -> std::result::Result<Uuid, String> {
    let id = Uuid::parse_str(value).map_err(|_| "edge ID must be a UUID v7".to_owned())?;
    if id.get_version_num() != 7 || id.to_string() != value {
        return Err("edge ID must be a canonical UUID v7".to_owned());
    }
    Ok(id)
}

impl From<InitArgs> for PendingInit {
    fn from(args: InitArgs) -> Self {
        Self {
            edge_id: args.edge_id,
            ticket: args.ticket,
            acme_staging: args.acme_staging,
            port: args.port,
            preview_base_hostname: args
                .preview_base_hostname
                .map(|base| base.trim().to_ascii_lowercase()),
            preview_tls_cert_path: args.preview_tls_cert_path,
            preview_tls_key_path: args.preview_tls_key_path,
            preview_ports: args.preview_ports,
            tls_cert_path: args.tls_cert_path,
            tls_key_path: args.tls_key_path,
        }
    }
}

#[cfg(test)]
mod tests;
