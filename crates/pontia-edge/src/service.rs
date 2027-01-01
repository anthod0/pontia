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
        ACCOUNT_PATH, CloudDnsChallenges, InstantAcmeIssuer, TLS_PATH, issue_http_and_save,
        issue_preview_and_save,
    },
    certificate,
    challenge::ChallengeResponses,
    config::{CLOUD_ORIGIN, CONFIG_PATH, ServiceConfig},
    credential::{CREDENTIAL_PATH, read_edge_credential},
    network::bind_listener,
    tls::{AcmeAcceptor, EdgeCertResolver, LocalCertificate},
};

use crate::{
    cloud::{cloud_client, ticket_redeemer},
    saved_certificate::{saved_certificate_is_usable, startup_tls},
    shutdown::shutdown_signal,
};

const LOCAL_RELOAD_INTERVAL: Duration = Duration::from_secs(60);
const FIRST_RENEWAL_CHECK: Duration = Duration::from_secs(60);
const RENEWAL_CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);

fn browser_server<A>(
    mut server: axum_server::Server<SocketAddr, A>,
) -> axum_server::Server<SocketAddr, A> {
    server
        .http_builder()
        .http2()
        .timer(hyper_util::rt::TokioTimer::new())
        .keep_alive_interval(Duration::from_secs(15))
        .keep_alive_timeout(Duration::from_secs(10));
    server
}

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
    let (tls, shared_acme, maintenance) =
        start_control_tls(&config, issue_service_certificate(&config, None)).await?;
    let (server_tls, preview) = match config.preview_base_hostname.clone() {
        Some(base) if base == "pontia.run" => {
            let credential = service_credential.clone();
            let confirm = tokio::spawn(async move {
                loop {
                    let result = async {
                        cloud_client(CLOUD_ORIGIN)?
                            .confirm_preview(&credential, None)
                            .await
                    }
                    .await;
                    match result {
                        Ok(()) => break,
                        Err(error) => {
                            tracing::warn!(target: crate::LOG_TARGET, %error, "official preview confirmation failed")
                        }
                    }
                    tokio::time::sleep(Duration::from_secs(300)).await;
                }
            });
            (tls.clone(), Some(confirm))
        }
        Some(base) => {
            let resolver = EdgeCertResolver::new(&base, tls.clone());
            let server_tls = resolver.server();
            let preview = if let Some((cert, key)) = config
                .preview_tls_cert_path
                .clone()
                .zip(config.preview_tls_key_path.clone())
            {
                let mut local = LocalCertificate::new(cert, key);
                local.reload_preview(&resolver).await?;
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
                        tokio::time::sleep(LOCAL_RELOAD_INTERVAL).await;
                        if let Err(error) = local.reload_preview(&resolver).await {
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
        None if config.hostname.parse::<std::net::IpAddr>().is_err() => {
            let credential = service_credential.clone();
            let clear = tokio::spawn(async move {
                let result = async {
                    cloud_client(CLOUD_ORIGIN)?
                        .clear_custom_preview(&credential)
                        .await
                }
                .await;
                if let Err(error) = result {
                    tracing::warn!(target: crate::LOG_TARGET, %error, "could not clear custom preview hostname");
                }
            });
            (tls.clone(), Some(clear))
        }
        None => (tls.clone(), None),
    };
    let origins = BrowserOrigins {
        dashboard: config.browser_dashboard_origin.clone(),
    };
    let edge = Edge::new(
        ticket_redeemer(CLOUD_ORIGIN, service_credential)?,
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
    tracing::info!(target: crate::LOG_TARGET, %address, "starting edge");
    let result = if let Some(responses) = shared_acme {
        browser_server(axum_server::from_tcp(listener)?)
            .acceptor(AcmeAcceptor::new(server_tls, responses))
            .handle(handle)
            .serve(router.into_make_service())
            .await
    } else {
        browser_server(axum_server::from_tcp_rustls(listener, server_tls)?)
            .handle(handle)
            .serve(router.into_make_service())
            .await
    };
    edge.shutdown();
    signal.abort();
    maintenance.abort();
    if let Some(preview) = preview {
        preview.abort();
    }
    result?;
    Ok(())
}

async fn start_control_tls(
    config: &ServiceConfig,
    issue: impl std::future::Future<Output = Result<()>>,
) -> Result<(
    RustlsConfig,
    Option<ChallengeResponses>,
    tokio::task::JoinHandle<()>,
)> {
    if let Some((cert, key)) = config
        .tls_cert_path
        .clone()
        .zip(config.tls_key_path.clone())
    {
        let mut local = LocalCertificate::new(cert, key);
        let hostname = config.hostname.clone();
        let tls = local
            .load_control(&hostname)
            .await?
            .expect("initial certificate load");
        let live = tls.clone();
        let task = tokio::spawn(async move {
            loop {
                tokio::time::sleep(LOCAL_RELOAD_INTERVAL).await;
                match local.load_control(&hostname).await {
                    Ok(Some(updated)) => live.reload_from_config(updated.get_inner()),
                    Ok(None) => (),
                    Err(error) => {
                        tracing::warn!(target: crate::LOG_TARGET, %error, "could not reload local control certificate")
                    }
                }
            }
        });
        Ok((tls, None, task))
    } else {
        let tls = startup_tls(Path::new(TLS_PATH), &config.hostname, issue).await?;
        let shared = (config.port == 80).then(ChallengeResponses::default);
        let task = tokio::spawn(renew_certificates(
            config.clone(),
            tls.clone(),
            shared.clone(),
        ));
        Ok((tls, shared, task))
    }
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
                };
                issue_preview_and_save(
                    &InstantAcmeIssuer::production(ACCOUNT_PATH),
                    &base,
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
    tls: RustlsConfig,
    shared_acme: Option<pontia_edge::challenge::ChallengeResponses>,
) {
    tokio::time::sleep(FIRST_RENEWAL_CHECK).await;
    loop {
        if certificate::needs_renewal(Path::new(TLS_PATH), SystemTime::now()) {
            let result = renew_certificate(&config, &tls, shared_acme.clone()).await;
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
    tls: &RustlsConfig,
    shared_acme: Option<pontia_edge::challenge::ChallengeResponses>,
) -> Result<()> {
    issue_service_certificate(config, shared_acme).await?;
    tls.reload_from_pem_file(TLS_PATH, TLS_PATH).await?;
    Ok(())
}

async fn issue_service_certificate(
    config: &ServiceConfig,
    shared_acme: Option<pontia_edge::challenge::ChallengeResponses>,
) -> Result<()> {
    issue_http_and_save(
        &InstantAcmeIssuer::production(ACCOUNT_PATH),
        &config.hostname,
        Path::new(TLS_PATH),
        shared_acme,
        &mut std::io::stdout(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn idle_browser_gets_ping_and_disconnects_without_ack() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = browser_server(axum_server::from_tcp(listener).unwrap());
        let task = tokio::spawn(server.serve(axum::Router::new().into_make_service()));
        let start = tokio::time::Instant::now();
        let mut client = tokio::net::TcpStream::connect(addr).await.unwrap();
        client
            .write_all(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\x04\0\0\0\0\0")
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let mut header = [0; 9];
                client.read_exact(&mut header).await.unwrap();
                let size = u32::from_be_bytes([0, header[0], header[1], header[2]]);
                client
                    .read_exact(&mut vec![0; size as usize])
                    .await
                    .unwrap();
                if header[3] == 6 {
                    assert_eq!(size, 8);
                    break;
                }
            }
            assert!(start.elapsed() >= Duration::from_secs(15));
            let ping = tokio::time::Instant::now();
            client.read_to_end(&mut Vec::new()).await.unwrap();
            assert!(ping.elapsed() >= Duration::from_secs(9));
        })
        .await
        .unwrap();
        task.abort();
    }

    #[tokio::test]
    async fn custom_control_tls_serves_and_rotates_without_http01() {
        let root = tempfile::tempdir().unwrap();
        let cert = root.path().join("cert.pem");
        let key = root.path().join("key.pem");
        let hostname = "edge.example.com";
        let config: ServiceConfig = serde_json::from_value(serde_json::json!({
            "hostname": hostname, "port": 80, "tls_cert_path": cert, "tls_key_path": key
        }))
        .unwrap();
        let issue = || async { panic!("unexpected ACME order") };
        assert!(start_control_tls(&config, issue()).await.is_err());

        let pair = || rcgen::generate_simple_self_signed(vec![hostname.to_owned()]).unwrap();
        let first = pair();
        std::fs::write(&cert, first.cert.pem()).unwrap();
        std::fs::write(&key, first.signing_key.serialize_pem()).unwrap();
        let (tls, challenges, task) = start_control_tls(&config, issue()).await.unwrap();
        assert!(challenges.is_none());

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(
            axum_server::from_tcp_rustls(listener, tls).unwrap().serve(
                axum::Router::new()
                    .route("/", axum::routing::get(|| async { "ok" }))
                    .into_make_service(),
            ),
        );
        let request = |cert: &rcgen::Certificate| {
            reqwest::Client::builder()
                .no_proxy()
                .add_root_certificate(reqwest::Certificate::from_der(cert.der()).unwrap())
                .resolve(hostname, addr)
                .build()
                .unwrap()
                .get(format!("https://{hostname}:{}/", addr.port()))
                .send()
        };
        assert!(request(&first.cert).await.unwrap().status().is_success());
        let second = pair();
        std::fs::write(&cert, second.cert.pem()).unwrap();
        std::fs::write(&key, second.signing_key.serialize_pem()).unwrap();
        tokio::time::pause();
        tokio::time::advance(LOCAL_RELOAD_INTERVAL).await;
        tokio::time::resume();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if request(&second.cert).await.is_ok() {
                    break;
                }
            }
        })
        .await
        .unwrap();
        task.abort();
        server.abort();
    }
}
