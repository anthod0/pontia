use std::{
    net::SocketAddr,
    path::Path,
    time::{Duration, SystemTime},
};

use anyhow::Result;
use axum_server::tls_rustls::RustlsConfig;
use pontia_edge::{
    AccessTokenVerifier, BrowserOrigins, ConnectionLimits, Edge,
    acme::{
        ACCOUNT_PATH, AcmeChallenge, CloudDnsChallenges, InstantAcmeIssuer, TLS_PATH,
        issue_dns_and_save, issue_http_and_save,
    },
    certificate,
    config::{CLOUD_ORIGIN, CONFIG_PATH, ServiceConfig},
    credential::{CREDENTIAL_PATH, read_edge_credential},
    network::bind_listener,
    tls::{AcmeAcceptor, EdgeCertResolver, LocalPreviewCertificate},
};

use crate::{
    cloud::{cloud_client, ticket_redeemer},
    saved_certificate::{saved_certificate_is_usable, startup_tls},
    shutdown::shutdown_signal,
};

const FIRST_RENEWAL_CHECK: Duration = Duration::from_secs(60);
const RENEWAL_CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);

pub(super) async fn serve() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "pontia=info".into()),
        )
        .init();
    let config = ServiceConfig::read(Path::new(CONFIG_PATH))?;
    let credential = read_edge_credential(CREDENTIAL_PATH.as_ref())?;
    let access_tokens = AccessTokenVerifier::embedded(credential.edge_id)?;
    let service_credential = credential.value;
    let tls_path = Path::new(TLS_PATH);
    let tls = startup_tls(
        tls_path,
        &config.hostname,
        issue_service_certificate(&config, &service_credential, None),
    )
    .await?;
    let (server_tls, preview) = match config.preview_base_hostname.clone() {
        Some(base) => {
            let resolver = EdgeCertResolver::new(&base, tls.clone());
            let server_tls = resolver.server();
            let preview = if let Some((cert, key)) = config
                .preview_tls_cert_path
                .clone()
                .zip(config.preview_tls_key_path.clone())
            {
                let mut local = LocalPreviewCertificate::new(cert, key);
                local.reload(&resolver).await?;
                let client = cloud_client(CLOUD_ORIGIN)?;
                let credential = service_credential.clone();
                tokio::spawn(async move {
                    let mut confirmed = false;
                    loop {
                        if !confirmed {
                            match client.confirm_preview(&credential, Some(&base)).await {
                                Ok(()) => confirmed = true,
                                Err(error) => {
                                    tracing::warn!(target: crate::LOG_TARGET, %error, "custom preview confirmation failed")
                                }
                            }
                        }
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        if let Err(error) = local.reload(&resolver).await {
                            tracing::warn!(target: crate::LOG_TARGET, %error, "could not reload local preview certificate");
                        }
                    }
                })
            } else {
                let path = Path::new("/etc/pontia/edge/preview-tls.pem");
                if path.exists()
                    && let Err(error) = resolver.load_preview(path).await
                {
                    tracing::warn!(target: crate::LOG_TARGET, %error, "could not load preview certificate");
                }
                tokio::spawn(maintain_preview(
                    base,
                    service_credential.clone(),
                    resolver,
                    path,
                ))
            };
            (server_tls, Some(preview))
        }
        None => (tls.clone(), None),
    };
    let origins = BrowserOrigins {
        dashboard: config.browser_dashboard_origin.clone(),
    };
    let edge = Edge::new(
        ticket_redeemer(CLOUD_ORIGIN, service_credential.clone())?,
        access_tokens,
        origins,
        ConnectionLimits::default(),
    );
    let handle = axum_server::Handle::<SocketAddr>::new();
    let signal_edge = edge.clone();
    let signal_handle = handle.clone();
    let signal = tokio::spawn(async move {
        shutdown_signal().await;
        signal_edge.shutdown();
        signal_handle.graceful_shutdown(Some(Duration::from_secs(5)));
    });
    let listener = bind_listener(config.port)?;
    let address = listener.local_addr()?;
    let shared_acme = (config.port == 80 && config.acme_challenge == AcmeChallenge::Http01)
        .then(pontia_edge::challenge::ChallengeResponses::default);
    let router = if let (Some(base), Some(_)) =
        (&config.preview_base_hostname, &config.preview_tls_cert_path)
    {
        edge.router_with_custom_preview(&config.hostname, config.port, base)
    } else {
        edge.router_with_port_preview(
            &config.hostname,
            config.port,
            config.preview_base_hostname.as_deref(),
            config.port_preview.enabled(),
            tls.clone(),
        )
    };
    let renewal = tokio::spawn(renew_certificates(
        config,
        service_credential,
        tls.clone(),
        shared_acme.clone(),
    ));
    tracing::info!(target: crate::LOG_TARGET, %address, "starting edge");
    let result = if let Some(responses) = shared_acme {
        axum_server::from_tcp(listener)?
            .acceptor(AcmeAcceptor::new(server_tls, responses))
            .handle(handle)
            .serve(router.into_make_service())
            .await
    } else {
        axum_server::from_tcp_rustls(listener, server_tls)?
            .handle(handle)
            .serve(router.into_make_service())
            .await
    };
    edge.shutdown();
    signal.abort();
    renewal.abort();
    if let Some(preview) = preview {
        preview.abort();
    }
    result?;
    Ok(())
}

async fn maintain_preview(
    base: String,
    credential: String,
    resolver: std::sync::Arc<EdgeCertResolver>,
    path: &'static Path,
) {
    loop {
        let result: Result<()> = async {
            let client = cloud_client(CLOUD_ORIGIN)?;
            let managed = client.provision_preview(&credential, &base).await?;
            if managed
                && (certificate::needs_renewal(path, SystemTime::now())
                    || !saved_certificate_is_usable(path, &format!("probe.{base}")).await)
            {
                let dns = CloudDnsChallenges {
                    client: &client,
                    credential: &credential,
                    preview: true,
                };
                issue_dns_and_save(
                    &InstantAcmeIssuer::production(ACCOUNT_PATH),
                    &format!("*.{base}"),
                    path,
                    &dns,
                    &mut std::io::stdout(),
                )
                .await?;
            }
            if path.exists() {
                resolver.load_preview(path).await?;
            }
            client.confirm_preview(&credential, None).await
        }
        .await;
        let delay = match result {
            Ok(()) => Duration::from_secs(24 * 60 * 60),
            Err(error) => {
                tracing::warn!(target: crate::LOG_TARGET, %error,"preview certificate provisioning or confirmation failed");
                Duration::from_secs(300)
            }
        };
        tokio::time::sleep(delay).await;
    }
}

async fn renew_certificates(
    config: ServiceConfig,
    credential: String,
    tls: RustlsConfig,
    shared_acme: Option<pontia_edge::challenge::ChallengeResponses>,
) {
    tokio::time::sleep(FIRST_RENEWAL_CHECK).await;
    loop {
        if certificate::needs_renewal(Path::new(TLS_PATH), SystemTime::now()) {
            let result = renew_certificate(&config, &credential, &tls, shared_acme.clone()).await;
            if let Err(error) = result {
                tracing::error!(target: crate::LOG_TARGET, %error, "certificate renewal failed");
            } else {
                tracing::info!(target: crate::LOG_TARGET, hostname = %config.hostname, "certificate renewed");
            }
        }
        tokio::time::sleep(RENEWAL_CHECK_INTERVAL).await;
    }
}

async fn renew_certificate(
    config: &ServiceConfig,
    credential: &str,
    tls: &RustlsConfig,
    shared_acme: Option<pontia_edge::challenge::ChallengeResponses>,
) -> Result<()> {
    issue_service_certificate(config, credential, shared_acme).await?;
    tls.reload_from_pem_file(TLS_PATH, TLS_PATH).await?;
    Ok(())
}

async fn issue_service_certificate(
    config: &ServiceConfig,
    credential: &str,
    shared_acme: Option<pontia_edge::challenge::ChallengeResponses>,
) -> Result<()> {
    let issuer = InstantAcmeIssuer::production(ACCOUNT_PATH);
    match config.acme_challenge {
        AcmeChallenge::Http01 => {
            issue_http_and_save(
                &issuer,
                &config.hostname,
                Path::new(TLS_PATH),
                shared_acme,
                &mut std::io::stdout(),
            )
            .await
        }
        AcmeChallenge::Dns01 => {
            let client = cloud_client(CLOUD_ORIGIN)?;
            let dns = CloudDnsChallenges {
                client: &client,
                credential,
                preview: false,
            };
            issue_dns_and_save(
                &issuer,
                &config.hostname,
                Path::new(TLS_PATH),
                &dns,
                &mut std::io::stdout(),
            )
            .await
        }
    }
}
