use anyhow::Result;
use pontia_edge::{TicketRedeemer, enrollment::HttpCloudClient};

#[cfg(feature = "docker-e2e")]
use anyhow::Context;
#[cfg(feature = "docker-e2e")]
use std::{io::BufReader, time::Duration};

#[cfg(feature = "docker-e2e")]
pub(super) fn docker_e2e_ca_certificates() -> Result<Vec<rustls::pki_types::CertificateDer<'static>>>
{
    let Some(path) = std::env::var_os("PONTIA_DOCKER_E2E_CA_CERT") else {
        return Ok(Vec::new());
    };
    let file = std::fs::File::open(path).context("failed to open Docker E2E CA certificate")?;
    let certificates = rustls_pemfile::certs(&mut BufReader::new(file))
        .collect::<std::result::Result<Vec<_>, _>>()
        .context("invalid Docker E2E CA certificate")?;
    anyhow::ensure!(
        !certificates.is_empty(),
        "Docker E2E CA certificate is empty"
    );
    Ok(certificates)
}

#[cfg(feature = "docker-e2e")]
fn docker_e2e_http_client(mut builder: reqwest::ClientBuilder) -> Result<reqwest::Client> {
    for certificate in docker_e2e_ca_certificates()? {
        builder = builder.add_root_certificate(
            reqwest::Certificate::from_der(certificate.as_ref())
                .context("invalid Docker E2E CA certificate")?,
        );
    }
    builder.build().context("failed to create Cloud client")
}

#[cfg(feature = "docker-e2e")]
pub(super) fn cloud_client(origin: &str) -> Result<HttpCloudClient> {
    let client = docker_e2e_http_client(
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30)),
    )?;
    HttpCloudClient::with_client(origin, client)
}

#[cfg(not(feature = "docker-e2e"))]
pub(super) fn cloud_client(origin: &str) -> Result<HttpCloudClient> {
    HttpCloudClient::new(origin)
}

#[cfg(feature = "docker-e2e")]
pub(super) fn ticket_redeemer(origin: &str, credential: String) -> Result<TicketRedeemer> {
    let client =
        docker_e2e_http_client(reqwest::Client::builder().timeout(Duration::from_secs(10)))?;
    TicketRedeemer::with_client(origin, credential, client)
}

#[cfg(not(feature = "docker-e2e"))]
pub(super) fn ticket_redeemer(origin: &str, credential: String) -> Result<TicketRedeemer> {
    TicketRedeemer::new(origin, credential)
}
