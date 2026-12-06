use std::{io::BufReader, path::Path, time::SystemTime};

use anyhow::{Context, Result};
use axum_server::tls_rustls::RustlsConfig;
use pontia_edge::certificate;
use rustls::{
    RootCertStore,
    client::WebPkiServerVerifier,
    client::danger::ServerCertVerifier,
    pki_types::{ServerName, UnixTime},
};

#[cfg(feature = "docker-e2e")]
use crate::cloud::docker_e2e_ca_certificates;

/// A saved certificate is reused only while it is trusted and outside its renewal window.
pub(super) async fn reusable_certificate(path: &Path, hostname: &str) -> bool {
    !certificate::needs_renewal(path, SystemTime::now())
        && saved_certificate_is_usable(path, hostname).await
}

pub(super) async fn saved_certificate_is_usable(path: &Path, hostname: &str) -> bool {
    certificate_matches_hostname(path, hostname)
        && RustlsConfig::from_pem_file(path, path).await.is_ok()
}

fn certificate_matches_hostname(path: &Path, hostname: &str) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(certificates) =
        rustls_pemfile::certs(&mut BufReader::new(file)).collect::<Result<Vec<_>, _>>()
    else {
        return false;
    };
    let Some((end_entity, intermediates)) = certificates.split_first() else {
        return false;
    };
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    #[cfg(feature = "docker-e2e")]
    {
        let Ok(extra_roots) = docker_e2e_ca_certificates() else {
            return false;
        };
        for root in extra_roots {
            if roots.add(root).is_err() {
                return false;
            }
        }
    }
    let Ok(verifier) = WebPkiServerVerifier::builder(roots.into()).build() else {
        return false;
    };
    let Ok(server_name) = ServerName::try_from(hostname.to_owned()) else {
        return false;
    };
    verifier
        .verify_server_cert(
            end_entity,
            intermediates,
            &server_name,
            &[],
            UnixTime::now(),
        )
        .is_ok()
}

pub(super) async fn startup_tls(
    path: &Path,
    hostname: &str,
    issue: impl std::future::Future<Output = Result<()>>,
) -> Result<RustlsConfig> {
    let covered = match std::fs::File::open(path) {
        Ok(file) => {
            let leaf = rustls_pemfile::certs(&mut BufReader::new(file))
                .next()
                .context("TLS PEM contains no certificate")??;
            let cert = rustls::server::ParsedCertificate::try_from(&leaf)?;
            rustls::client::verify_server_name(&cert, &ServerName::try_from(hostname)?).is_ok()
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };
    if !covered {
        tracing::info!(target: crate::LOG_TARGET, %hostname, "requesting service TLS certificate");
        issue.await?;
    }
    Ok(RustlsConfig::from_pem_file(path, path).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_certificate(hostname: &str) -> String {
        let rcgen::CertifiedKey { cert, signing_key } =
            rcgen::generate_simple_self_signed(vec![hostname.to_owned()]).unwrap();
        format!("{}{}", cert.pem(), signing_key.serialize_pem())
    }

    #[tokio::test]
    async fn startup_issues_missing_certificate_and_replaces_mismatched_certificate() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("tls.pem");
        let hostname = "edge.example.com";
        let issued = test_certificate(hostname);
        for previous in [None, Some(test_certificate("old.example.com"))] {
            if let Some(previous) = previous {
                std::fs::write(&path, previous).unwrap();
            }
            startup_tls(&path, hostname, async {
                Ok(std::fs::write(&path, &issued)?)
            })
            .await
            .unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), issued);
        }
    }

    #[tokio::test]
    async fn startup_reuses_a_certificate_covering_the_hostname() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("tls.pem");
        for (san, hostname) in [
            ("*.example.com", "edge.example.com"),
            ("192.0.2.1", "192.0.2.1"),
        ] {
            std::fs::write(&path, test_certificate(san)).unwrap();
            startup_tls(&path, hostname, async {
                panic!("unexpected certificate order")
            })
            .await
            .unwrap();
        }
    }

    #[tokio::test]
    async fn untrusted_or_expiring_certificates_are_not_reused() {
        let test_root = tempfile::tempdir().unwrap();
        let path = test_root.path().join("tls.pem");
        let rcgen::CertifiedKey { cert, signing_key } =
            rcgen::generate_simple_self_signed(vec!["edge.example.com".to_owned()]).unwrap();
        std::fs::write(
            &path,
            format!("{}{}", cert.pem(), signing_key.serialize_pem()),
        )
        .unwrap();

        assert!(!certificate_matches_hostname(&path, "edge.example.com"));
        assert!(!certificate_matches_hostname(&path, "other.example.com"));
        assert!(!reusable_certificate(&path, "edge.example.com").await);
        assert!(
            !reusable_certificate(&test_root.path().join("missing.pem"), "edge.example.com").await
        );
    }
}
