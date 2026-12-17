use std::{io::Write, path::Path, time::Duration};

use anyhow::{Context, Result};
use pontia_edge::{
    acme::{ACCOUNT_PATH, InstantAcmeIssuer, TLS_PATH, issue_http_and_save},
    config::{
        CLOUD_ORIGIN, CONFIG_PATH, PortPreviewConfig, PortPreviewSetting, ServiceConfig,
        hostname_from_tunnel_url,
    },
    credential::{CREDENTIAL_PATH, ensure_managed_directory, ensure_root, read_edge_credential},
    enrollment::{
        EdgeConfirmationClient, HttpCloudClient, InitializationResult, initialize_and_enroll,
    },
    network::{bind_listener, is_global_unicast, public_addresses},
    pending_init::{self, PENDING_INIT_PATH, PendingInit},
    port::tunnel_url,
    systemd::{Systemd, UNIT_DIRECTORY, UNIT_PATH},
    tls::LocalCertificate,
};

use crate::{
    InitArgs,
    cloud::cloud_client,
    saved_certificate::{reusable_certificate, saved_certificate_is_usable},
};

const CONFIRMATION_ATTEMPTS: usize = 30;
const RETRY_DELAY: Duration = Duration::from_secs(5);

pub(super) async fn init(args: InitArgs) -> Result<()> {
    let pending = PendingInit::from(args);
    let preview = pending.preview_setting()?;
    // Do not hold the global stdout lock across network waits or cancellation.
    let mut output = std::io::stdout();
    prepare_initialization(&mut output)?;
    check_https_port(pending.https_port())?;
    pending.save(Path::new(PENDING_INIT_PATH))?;
    run_pending_initialization(pending, preview, &mut output).await
}

fn check_https_port(port: u16) -> Result<()> {
    check_https_port_with(port, bind_listener)
}

fn check_https_port_with<T>(port: u16, bind: impl FnOnce(u16) -> Result<T>) -> Result<()> {
    bind(port).map(drop).with_context(|| format!(
        "HTTPS port {port} is unavailable. Run pontia-edge init with --port <PORT> to choose another port."
    ))
}

pub(super) async fn retry() -> Result<()> {
    let mut output = std::io::stdout();
    prepare_initialization(&mut output)?;
    let pending = PendingInit::read(Path::new(PENDING_INIT_PATH))?;
    let preview = pending
        .preview_setting()
        .context("pending initialization contains invalid preview ports")?;
    status(&mut output, "Retrying the pending edge initialization...")?;
    run_pending_initialization(pending, preview, &mut output).await
}

fn prepare_initialization(output: &mut (impl Write + ?Sized)) -> Result<()> {
    status(output, "Checking local requirements...")?;
    ensure_root(rustix::process::geteuid().as_raw())?;
    ensure_managed_directory()
}

async fn run_pending_initialization<W: Write + ?Sized>(
    args: PendingInit,
    preview: Option<PortPreviewSetting>,
    output: &mut W,
) -> Result<()> {
    complete_pending_initialization(
        Path::new(PENDING_INIT_PATH),
        init_with_output(args, preview, output),
    )
    .await
}

async fn complete_pending_initialization(
    path: &Path,
    operation: impl std::future::Future<Output = Result<()>>,
) -> Result<()> {
    operation.await?;
    pending_init::remove(path)
}

async fn init_with_output<W: Write + ?Sized>(
    args: PendingInit,
    preview: Option<PortPreviewSetting>,
    output: &mut W,
) -> Result<()> {
    status(output, "Preparing edge deployment with Pontia Cloud...")?;
    let client = cloud_client(CLOUD_ORIGIN)?;
    let enrollment = initialize_and_enroll(
        &client,
        CREDENTIAL_PATH.as_ref(),
        args.edge_id,
        &args.ticket,
    )
    .await?;
    let (identity, already_registered) = match enrollment {
        InitializationResult::AlreadyRegistered(identity) => (identity, true),
        InitializationResult::Enrolled(identity) => (identity, false),
    };
    anyhow::ensure!(
        identity.edge_id == args.edge_id,
        "Cloud returned a different edge identity"
    );
    let hostname = hostname_from_tunnel_url(&identity.tunnel_url)?;
    let expected_config = deployment_config(&args, &hostname, preview, Path::new(CONFIG_PATH))?;
    if let (Some(cert), Some(key)) = (
        &expected_config.tls_cert_path,
        &expected_config.tls_key_path,
    ) {
        LocalCertificate::new(cert.clone(), key.clone())
            .load_control(&hostname)
            .await?;
        status(output, "Using the configured control TLS certificate.")?;
    }
    if let (Some(base), Some(cert), Some(key)) = (
        &expected_config.preview_base_hostname,
        &expected_config.preview_tls_cert_path,
        &expected_config.preview_tls_key_path,
    ) {
        LocalCertificate::new(cert.clone(), key.clone())
            .load_preview(base)
            .await?;
        for label in ["probe".to_owned(), uuid::Uuid::new_v4().to_string()] {
            let name = format!("{label}.{base}");
            let guidance = || {
                format!(
                    "point wildcard A or AAAA records for *.{base} to this server's public IP address, then run `sudo pontia-edge retry`"
                )
            };
            let addresses = public_addresses(&name).await.with_context(guidance)?;
            anyhow::ensure!(
                addresses.into_iter().all(is_global_unicast),
                "{name} has a non-public DNS address; {}",
                guidance()
            );
        }
    }
    let credential = read_edge_credential(CREDENTIAL_PATH.as_ref())?;
    let systemd = Systemd::default();
    let endpoint = tunnel_url(&hostname, expected_config.port);

    if already_registered {
        anyhow::ensure!(
            identity.tunnel_url == endpoint,
            "registered edge endpoint does not match the pending initialization"
        );
        status(
            output,
            &format!("Edge {hostname} is already registered; completing local setup."),
        )?;
        anyhow::ensure!(
            expected_config.tls_cert_path.is_some()
                || saved_certificate_is_usable(Path::new(TLS_PATH), &hostname).await,
            "registered edge TLS certificate is missing or invalid"
        );
    } else {
        status(output, &format!("Deployment authorized for {hostname}."))?;
        if expected_config.tls_cert_path.is_none() && expected_config.port != 80 {
            status(
                output,
                "Let's Encrypt HTTP-01 validation requires public TCP port 80 to reach this server.",
            )?;
        }
        let addresses = if hostname.parse::<std::net::IpAddr>().is_ok() {
            status(output, &format!("Checking public IP address {hostname}..."))?;
            public_addresses(&hostname).await?
        } else {
            status(output, &format!("Checking public DNS for {hostname}..."))?;
            let addresses = public_addresses(&hostname).await.with_context(|| {
                format!(
                    "point an A or AAAA record for {hostname} to this server's public IP address, then run `sudo pontia-edge retry`"
                )
            })?;
            status(
                output,
                &format!(
                    "{hostname} resolves to {}.",
                    addresses
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )?;
            addresses
        };
        debug_assert!(!addresses.is_empty());
        if expected_config.tls_cert_path.is_none() {
            if reusable_certificate(Path::new(TLS_PATH), &hostname).await {
                status(output, "Reusing the saved TLS certificate.")?;
            } else {
                status(
                    output,
                    &format!("Requesting a TLS certificate for {hostname} from Let's Encrypt..."),
                )?;
                let issuer = if args.acme_staging {
                    InstantAcmeIssuer::staging(ACCOUNT_PATH)
                } else {
                    InstantAcmeIssuer::production(ACCOUNT_PATH)
                };
                issue_http_and_save(&issuer, &hostname, Path::new(TLS_PATH), None, output).await?;
                status(output, "TLS certificate issued and saved.")?;
            }
        }
    }

    status(output, "Saving edge configuration...")?;
    expected_config.save(Path::new(CONFIG_PATH))?;
    status(output, "Installing and starting the pontia-edge service...")?;
    systemd.install_and_start(Path::new(UNIT_PATH)).await?;
    status(output, "pontia-edge service started.")?;
    wait_for_confirmation(
        &client,
        &args.ticket,
        &credential.value,
        &hostname,
        expected_config.port,
        output,
        CONFIRMATION_ATTEMPTS,
        RETRY_DELAY,
    )
    .await?;
    if expected_config.preview_tls_cert_path.is_some()
        && let Some(base) = expected_config.preview_base_hostname.as_deref()
    {
        wait_for_preview_confirmation(&client, &credential.value, base, output).await?;
    }
    status(output, "Enabling automatic stable-release updates...")?;
    systemd
        .enable_auto_update(Path::new(UNIT_DIRECTORY))
        .await?;
    status(
        output,
        &format!("Edge {hostname} is available at {endpoint}."),
    )?;
    status(
        output,
        "Manage this Edge at https://pontia.dev/settings/edges",
    )?;
    Ok(())
}

pub(super) fn deployment_config(
    args: &PendingInit,
    hostname: &str,
    preview: Option<PortPreviewSetting>,
    config_path: &Path,
) -> Result<ServiceConfig> {
    let custom_preview = args.preview_base_hostname.is_some()
        || args.preview_tls_cert_path.is_some()
        || args.preview_tls_key_path.is_some();
    anyhow::ensure!(
        !custom_preview
            || (args.preview_base_hostname.is_some()
                && args.preview_tls_cert_path.is_some()
                && args.preview_tls_key_path.is_some()
                && args.preview_ports.is_none()),
        "wildcard preview requires all three flags and conflicts with --preview-ports"
    );
    let preserve_preview =
        !custom_preview && !matches!(preview, Some(PortPreviewSetting::Enabled(_)));
    let saved = if (args.tls_cert_path.is_none() || preserve_preview) && config_path.try_exists()? {
        Some(ServiceConfig::read(config_path)?)
    } else {
        None
    };
    let (tls_cert_path, tls_key_path) = match (&args.tls_cert_path, &args.tls_key_path) {
        (Some(cert), Some(key)) => {
            anyhow::ensure!(
                hostname.parse::<std::net::IpAddr>().is_err(),
                "TLS path flags require a domain hostname"
            );
            (Some(cert.clone()), Some(key.clone()))
        }
        (None, None) => (
            saved.as_ref().and_then(|c| c.tls_cert_path.clone()),
            saved.as_ref().and_then(|c| c.tls_key_path.clone()),
        ),
        _ => anyhow::bail!("both TLS paths are required"),
    };
    let mut config = ServiceConfig {
        hostname: hostname.to_owned(),
        port: args.https_port(),
        tls_cert_path,
        tls_key_path,
        browser_dashboard_origin: "https://app.pontia.dev".to_owned(),
        preview_base_hostname: args.preview_base_hostname.clone(),
        preview_tls_cert_path: args.preview_tls_cert_path.clone(),
        preview_tls_key_path: args.preview_tls_key_path.clone(),
        port_preview: preview.unwrap_or_else(|| {
            if hostname.parse::<std::net::IpAddr>().is_ok() {
                PortPreviewSetting::Enabled(PortPreviewConfig::default_pool())
            } else {
                PortPreviewSetting::Disabled
            }
        }),
    };
    if preserve_preview && let Some(saved) = saved {
        config.preview_base_hostname = saved.preview_base_hostname;
        config.preview_tls_cert_path = saved.preview_tls_cert_path;
        config.preview_tls_key_path = saved.preview_tls_key_path;
    }
    config.validate_preview()?;
    Ok(config)
}

fn status(output: &mut (impl Write + ?Sized), message: &str) -> Result<()> {
    writeln!(output, "{message}").context("failed to write deployment progress")?;
    output
        .flush()
        .context("failed to flush deployment progress")
}

#[allow(clippy::too_many_arguments)]
async fn wait_for_confirmation<C: EdgeConfirmationClient>(
    client: &C,
    ticket: &str,
    credential: &str,
    hostname: &str,
    port: u16,
    output: &mut (impl Write + ?Sized),
    attempts: usize,
    retry_delay: Duration,
) -> Result<()> {
    status(
        output,
        &format!(
            "Waiting for Pontia Cloud to verify endpoint ownership over HTTPS (up to {})...",
            format_duration(retry_delay * attempts as u32)
        ),
    )?;
    let mut last_observation = "no confirmation response received".to_owned();
    for attempt in 1..=attempts {
        match client.confirm(ticket, credential, port).await {
            Ok(value) if value == hostname => {
                status(output, "Pontia Cloud verified and registered this edge.")?;
                return Ok(());
            }
            Ok(value) => {
                last_observation = format!("Cloud returned hostname {value} instead of {hostname}");
            }
            Err(error) => last_observation = format!("{error:#}"),
        }
        tokio::time::sleep(retry_delay).await;
        if attempt % 6 == 0 && attempt < attempts {
            status(
                output,
                &format!(
                    "Still waiting for ownership verification after {}; last check: {last_observation}.",
                    format_duration(retry_delay * attempt as u32)
                ),
            )?;
        }
    }
    anyhow::bail!("Cloud could not verify this edge over HTTPS; last check: {last_observation}")
}

async fn wait_for_preview_confirmation(
    client: &HttpCloudClient,
    credential: &str,
    base: &str,
    output: &mut (impl Write + ?Sized),
) -> Result<()> {
    status(
        output,
        &format!("Waiting for Pontia Cloud to verify *.{base}..."),
    )?;
    for attempt in 1..CONFIRMATION_ATTEMPTS {
        match client.confirm_preview(credential, Some(base)).await {
            Ok(()) => return Ok(()),
            Err(error) if attempt % 6 == 0 => {
                status(output, &format!("Still waiting for *.{base}: {error:#}"))?
            }
            Err(_) => {}
        }
        tokio::time::sleep(RETRY_DELAY).await;
    }
    client
        .confirm_preview(credential, Some(base))
        .await
        .with_context(|| format!("Cloud could not verify *.{base}; run `sudo pontia-edge retry`"))
}

fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    let minutes = seconds / 60;
    let remaining_seconds = seconds % 60;
    match (minutes, remaining_seconds) {
        (0, seconds) => format!("{seconds} seconds"),
        (minutes, 0) => format!("{minutes} minutes"),
        (minutes, seconds) => format!("{minutes} minutes {seconds} seconds"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FailingConfirmationClient;

    impl EdgeConfirmationClient for FailingConfirmationClient {
        async fn confirm(&self, _ticket: &str, _credential: &str, _port: u16) -> Result<String> {
            anyhow::bail!(
                "Cloud could not confirm the edge (HTTP 422 Unprocessable Entity, error: ownership_verification_failed)"
            )
        }
    }

    #[tokio::test]
    async fn confirmation_timeout_reports_progress_and_the_last_cloud_error() {
        let mut output = Vec::new();
        let error = wait_for_confirmation(
            &FailingConfirmationClient,
            "secret-ticket",
            "secret-credential",
            "edge.example.com",
            443,
            &mut output,
            1,
            Duration::ZERO,
        )
        .await
        .unwrap_err()
        .to_string();
        let output = String::from_utf8(output).unwrap();

        assert!(error.contains("HTTP 422 Unprocessable Entity"));
        assert!(error.contains("ownership_verification_failed"));
        assert!(!output.contains("secret-ticket"));
        assert!(!output.contains("secret-credential"));
        assert!(!error.contains("secret-ticket"));
        assert!(!error.contains("secret-credential"));
    }

    #[tokio::test]
    async fn failed_initialization_keeps_pending_parameters_for_retry() {
        let test_root = tempfile::tempdir().unwrap();
        let path = test_root.path().join("pending-init.json");
        std::fs::write(&path, "pending").unwrap();

        let result = complete_pending_initialization(&path, async {
            anyhow::bail!("initialization failed")
        })
        .await;

        assert!(result.is_err());
        assert!(path.exists());
    }

    #[tokio::test]
    async fn successful_initialization_removes_pending_parameters() {
        let test_root = tempfile::tempdir().unwrap();
        let path = test_root.path().join("pending-init.json");
        std::fs::write(&path, "pending").unwrap();

        complete_pending_initialization(&path, async { Ok(()) })
            .await
            .unwrap();

        assert!(!path.exists());
    }

    #[test]
    fn deployment_wait_durations_are_readable() {
        assert_eq!(
            format_duration(Duration::from_secs(150)),
            "2 minutes 30 seconds"
        );
        assert_eq!(format_duration(Duration::from_secs(300)), "5 minutes");
    }

    #[test]
    fn https_port_preflight_rejects_an_occupied_port() {
        let listener = bind_listener(0).unwrap();
        let port = listener.local_addr().unwrap().port();
        let error = check_https_port(port).unwrap_err();
        assert_eq!(
            error.downcast_ref::<std::io::Error>().unwrap().kind(),
            std::io::ErrorKind::AddrInUse
        );
    }

    #[test]
    fn https_port_preflight_releases_the_listener_before_returning() {
        check_https_port(0).unwrap();

        let listener = std::sync::Arc::new(bind_listener(0).unwrap());
        let weak = std::sync::Arc::downgrade(&listener);
        check_https_port_with(0, |_| Ok(listener)).unwrap();
        assert!(weak.upgrade().is_none());
    }
}
