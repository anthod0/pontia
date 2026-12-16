use pontia_cloud_client::valid_credential;
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

use futures_util::{StreamExt, stream};
use reqwest::{Client, StatusCode};
use rustls::{ClientConfig, RootCertStore};
use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::{
    sync::watch,
    time::{Instant, timeout},
};
use tokio_tungstenite::{
    Connector, connect_async_tls_with_config,
    tungstenite::{client::IntoClientRequest, http::HeaderValue, protocol::WebSocketConfig},
};
use tracing::{debug, info, warn};
use url::Url;
use uuid::Uuid;

use crate::{
    DeviceRequestHandler, Error, Result, endpoint, protocol,
    transport::{DeviceSocket, log_websocket_error, serve_device},
};

mod loopback;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(not(test))]
const CREDENTIAL_WATCH_INTERVAL: Duration = Duration::from_secs(5);
#[cfg(test)]
const CREDENTIAL_WATCH_INTERVAL: Duration = Duration::from_millis(10);
const STABLE_CONNECTION: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct ActiveEdge {
    pub id: Option<Uuid>,
    pub origin: String,
}

pub struct RemoteClient {
    cloud_origin: Url,
    device_id: Uuid,
    credential_path: PathBuf,
    http: Client,
    connector: Connector,
    handler: DeviceRequestHandler,
    public_endpoints_only: bool,
    connected: watch::Sender<bool>,
    active_edge: watch::Sender<Option<ActiveEdge>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredCredential {
    token: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TicketResponse {
    ticket: String,
    tunnel_url: String,
    expires_at: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TicketReply {
    Ticket(TicketResponse),
    Candidates { candidates: Vec<Candidate> },
}

#[derive(Deserialize)]
struct Candidate {
    id: Uuid,
    tunnel_url: String,
}

#[derive(Debug, Clone, Copy)]
enum AttemptError {
    AuthenticationPaused(CredentialFingerprint),
    Temporary(&'static str),
    ConnectionEnded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CredentialFingerprint(Option<u64>);

impl RemoteClient {
    pub fn new(
        cloud_origin: &str,
        device_id: Uuid,
        pontia_home: &Path,
        handler: DeviceRequestHandler,
    ) -> Result<Self> {
        let extra_roots = docker_e2e_roots()?;
        let mut http = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(REQUEST_TIMEOUT);
        for root in &extra_roots {
            http = http.add_root_certificate(
                reqwest::Certificate::from_der(root.as_ref())
                    .map_err(|_| Error::Protocol("invalid Docker E2E CA certificate"))?,
            );
        }
        let http = http
            .build()
            .map_err(|_| Error::Protocol("failed to create cloud client"))?;
        let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        for root in extra_roots {
            roots
                .add(root)
                .map_err(|_| Error::Protocol("invalid Docker E2E CA certificate"))?;
        }
        let tls =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|_| Error::Protocol("invalid TLS versions"))?
                .with_root_certificates(roots)
                .with_no_client_auth();
        let mut client = Self::with_clients(
            cloud_origin,
            device_id,
            pontia_home,
            http,
            Connector::Rustls(Arc::new(tls)),
            handler,
        )?;
        client.public_endpoints_only = true;
        Ok(client)
    }

    /// Uses caller-provided HTTP and TLS clients. The caller owns the trust roots and
    /// network reachability, so tunnel URLs are checked for shape but may name any host.
    pub fn with_clients(
        cloud_origin: &str,
        device_id: Uuid,
        pontia_home: &Path,
        http: Client,
        connector: Connector,
        handler: DeviceRequestHandler,
    ) -> Result<Self> {
        let mut cloud_origin =
            Url::parse(cloud_origin).map_err(|_| Error::Protocol("invalid cloud origin"))?;
        if cloud_origin.scheme() != "https"
            || cloud_origin.host_str().is_none()
            || !cloud_origin.username().is_empty()
            || cloud_origin.password().is_some()
            || cloud_origin.query().is_some()
            || cloud_origin.fragment().is_some()
        {
            return Err(Error::Protocol(
                "cloud origin must be an HTTPS origin without credentials, query, or fragment",
            ));
        }
        cloud_origin.set_path("/");
        Ok(Self {
            cloud_origin,
            device_id,
            credential_path: pontia_home.join("auth.json"),
            http,
            connector,
            handler,
            public_endpoints_only: false,
            connected: watch::Sender::new(false),
            active_edge: watch::Sender::new(None),
        })
    }

    pub fn active_edge(&self) -> watch::Receiver<Option<ActiveEdge>> {
        self.active_edge.subscribe()
    }

    pub fn connection_state(&self) -> watch::Receiver<bool> {
        self.connected.subscribe()
    }

    pub async fn run(self, mut shutdown: watch::Receiver<bool>) {
        let mut backoff = Duration::from_secs(1);
        loop {
            let started = Instant::now();
            let outcome = self.attempt(shutdown.clone()).await;
            if *shutdown.borrow() {
                return;
            }
            let connected_for = started.elapsed();
            match outcome {
                AttemptError::AuthenticationPaused(fingerprint) => {
                    warn!(device_id = %self.device_id, "remote connection paused; login or device registration needs attention");
                    tokio::select! {
                        biased;
                        _ = shutdown.wait_for(|stop| *stop) => return,
                        _ = wait_for_credential_change(&self.credential_path, fingerprint) => {}
                    }
                    continue;
                }
                AttemptError::Temporary(reason) => {
                    warn!(device_id = %self.device_id, reason, "remote connection attempt failed");
                }
                AttemptError::ConnectionEnded => {
                    if connected_for >= STABLE_CONNECTION {
                        backoff = Duration::from_secs(1);
                    }
                }
            }
            let delay = jittered(backoff);
            backoff = (backoff * 2).min(Duration::from_secs(30));
            info!(device_id = %self.device_id, retry_delay_ms = delay.as_millis() as u64, "remote reconnect scheduled");
            tokio::select! {
                biased;
                _ = shutdown.wait_for(|stop| *stop) => return,
                _ = tokio::time::sleep(delay) => {}
            }
        }
    }

    async fn attempt(&self, mut shutdown: watch::Receiver<bool>) -> AttemptError {
        let socket = tokio::select! {
            biased;
            _ = shutdown.wait_for(|stop| *stop) => return AttemptError::ConnectionEnded,
            result = self.connect_selected() => match result {
                Ok(socket) => socket,
                Err(error) => return error,
            },
        };
        info!(device_id = %self.device_id, "remote device connected");
        self.connected.send_replace(true);
        let started = Instant::now();
        let result = serve_device(socket, self.handler.clone(), shutdown.clone()).await;
        self.active_edge.send_replace(None);
        self.connected.send_replace(false);
        info!(
            device_id = %self.device_id,
            connected_ms = started.elapsed().as_millis() as u64,
            shutdown = *shutdown.borrow(),
            error = result.err().map(tracing::field::display),
            "remote connection ended"
        );
        AttemptError::ConnectionEnded
    }

    async fn connect_selected(&self) -> std::result::Result<DeviceSocket, AttemptError> {
        let (credential, fingerprint) = read_credential(&self.credential_path)?;
        let candidates = match self
            .ticket_request(&credential, fingerprint, "auto")
            .await?
        {
            TicketReply::Ticket(ticket) => return self.connect_ticket(ticket, None).await,
            TicketReply::Candidates { candidates } => candidates,
        };
        let mut reachable: Vec<_> = stream::iter(candidates)
            .map(|candidate| probe_latency(self, candidate))
            .buffer_unordered(8)
            .filter_map(std::future::ready)
            .collect()
            .await;
        reachable.sort_unstable();
        let mut failure = AttemptError::Temporary("no reachable edge");
        for (_, id) in reachable {
            let TicketReply::Ticket(ticket) = self
                .ticket_request(&credential, fingerprint, &id.to_string())
                .await?
            else {
                return Err(AttemptError::Temporary("invalid ticket response"));
            };
            match self.connect_ticket(ticket, Some(id)).await {
                Err(error @ AttemptError::Temporary(_)) => failure = error,
                outcome => return outcome,
            }
        }
        Err(failure)
    }

    async fn ticket_request(
        &self,
        credential: &str,
        fingerprint: CredentialFingerprint,
        selection: &str,
    ) -> std::result::Result<TicketReply, AttemptError> {
        let endpoint = self
            .cloud_origin
            .join(&format!(
                "api/remote/devices/{}/tunnel-tickets",
                self.device_id
            ))
            .map_err(|_| AttemptError::Temporary("invalid ticket endpoint"))?;
        let response = self
            .http
            .post(endpoint)
            .query(&[("edge_id", selection)])
            .bearer_auth(credential)
            .send()
            .await
            .map_err(|error| {
                let reason = if error.is_timeout() {
                    "ticket request timed out"
                } else if error.is_connect() {
                    "ticket service connection failed"
                } else {
                    "ticket service unavailable"
                };
                AttemptError::Temporary(reason)
            })?;
        let status = response.status();
        if status != StatusCode::OK {
            let error_type = ticket_error_type(response).await;
            warn!(device_id = %self.device_id, edge_id = selection, http_status = status.as_u16(), error_type, "ticket request rejected");
            return Err(match status {
                StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND => {
                    AttemptError::AuthenticationPaused(fingerprint)
                }
                _ => AttemptError::Temporary("ticket request rejected"),
            });
        }
        response
            .json()
            .await
            .map_err(|_| AttemptError::Temporary("invalid ticket response"))
    }

    async fn connect_ticket(
        &self,
        response: TicketResponse,
        id: Option<Uuid>,
    ) -> std::result::Result<DeviceSocket, AttemptError> {
        let expires_at = OffsetDateTime::parse(&response.expires_at, &Rfc3339)
            .map_err(|_| AttemptError::Temporary("invalid ticket response"))?;
        if !valid_ticket(&response.ticket) || expires_at <= OffsetDateTime::now_utc() {
            return Err(AttemptError::Temporary("invalid ticket response"));
        }
        let tunnel_url = validate_tunnel_url(&response.tunnel_url, self.public_endpoints_only)
            .map_err(|_| AttemptError::Temporary("invalid ticket response"))?;
        let socket = self.connection(&tunnel_url, &response.ticket).await?;
        // Fixed-route tickets carry only a URL. Automatic selection also knows the Edge ID.
        let origin = format!(
            "https://{}",
            &tunnel_url[url::Position::BeforeHost..url::Position::AfterPort]
        );
        self.active_edge
            .send_replace(Some(ActiveEdge { id, origin }));
        Ok(socket)
    }

    async fn connection(
        &self,
        tunnel_url: &Url,
        ticket: &str,
    ) -> std::result::Result<DeviceSocket, AttemptError> {
        let mut request = tunnel_url
            .as_str()
            .into_client_request()
            .map_err(|_| AttemptError::Temporary("invalid tunnel request"))?;
        let value = HeaderValue::from_str(&format!("Bearer {ticket}"))
            .map_err(|_| AttemptError::Temporary("invalid tunnel ticket"))?;
        request.headers_mut().insert("authorization", value);
        request.headers_mut().insert(
            "sec-websocket-protocol",
            HeaderValue::from_static(protocol::SUBPROTOCOL),
        );
        let config = WebSocketConfig::default()
            .max_message_size(Some(protocol::MAX_WEBSOCKET_MESSAGE_BYTES))
            .max_frame_size(Some(protocol::MAX_WEBSOCKET_MESSAGE_BYTES))
            .write_buffer_size(protocol::ADAPTER_BUFFER_BYTES)
            .max_write_buffer_size(protocol::MAX_WRITER_BUFFER_BYTES);
        if let Some(socket) =
            loopback::websocket(tunnel_url, &self.connector, &request, config).await
        {
            info!(host = ?tunnel_url.host_str(), "edge tunnel connected over loopback");
            return Ok(socket);
        }
        debug!(host = ?tunnel_url.host_str(), "dialing original edge address");
        let (socket, response) = timeout(
            CONNECT_TIMEOUT,
            connect_async_tls_with_config(
                request,
                Some(config),
                false,
                Some(self.connector.clone()),
            ),
        )
        .await
        .map_err(|_| AttemptError::Temporary("edge connection timed out"))?
        .inspect_err(|error| log_websocket_error("connect", error))
        .map_err(|_| AttemptError::Temporary("edge connection failed"))?;
        if response
            .headers()
            .get("sec-websocket-protocol")
            .and_then(|value| value.to_str().ok())
            != Some(protocol::SUBPROTOCOL)
        {
            return Err(AttemptError::Temporary(
                "edge selected an invalid tunnel protocol",
            ));
        }
        info!(host = ?tunnel_url.host_str(), "edge tunnel connected via original address");
        Ok(socket)
    }
}

#[cfg(feature = "docker-e2e")]
fn docker_e2e_roots() -> Result<Vec<rustls::pki_types::CertificateDer<'static>>> {
    let Some(path) = std::env::var_os("PONTIA_DOCKER_E2E_CA_CERT") else {
        return Ok(Vec::new());
    };
    let file = fs::File::open(path)
        .map_err(|_| Error::Protocol("failed to open Docker E2E CA certificate"))?;
    let roots = rustls_pemfile::certs(&mut std::io::BufReader::new(file))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| Error::Protocol("invalid Docker E2E CA certificate"))?;
    if roots.is_empty() {
        return Err(Error::Protocol("Docker E2E CA certificate is empty"));
    }
    Ok(roots)
}

#[cfg(not(feature = "docker-e2e"))]
fn docker_e2e_roots() -> Result<Vec<rustls::pki_types::CertificateDer<'static>>> {
    Ok(Vec::new())
}

async fn probe_latency(client: &RemoteClient, candidate: Candidate) -> Option<(Duration, Uuid)> {
    let mut url = validate_tunnel_url(&candidate.tunnel_url, client.public_endpoints_only).ok()?;
    url.set_scheme("https").ok()?;
    url.set_path("/healthz");
    let started = Instant::now();
    if loopback::health(&url, &client.connector).await {
        return Some((started.elapsed(), candidate.id));
    }
    let started = Instant::now();
    let mut response = client
        .http
        .get(url)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if response.status() != StatusCode::OK {
        return None;
    }
    let mut received = 0;
    while let Some(chunk) = response.chunk().await.ok()? {
        if !b"ok"[received..].starts_with(&chunk) {
            return None;
        }
        received += chunk.len();
    }
    (received == 2).then(|| (started.elapsed(), candidate.id))
}

async fn ticket_error_type(mut response: reqwest::Response) -> &'static str {
    // Only the Cloud endpoint's fixed error codes may reach logs.
    let mut body = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) if chunk.len() <= 4096 - body.len() => body.extend_from_slice(&chunk),
            Ok(Some(_)) => return "oversized_response",
            Err(_) => return "unreadable_response",
            Ok(None) => break,
        }
    }
    #[derive(Deserialize)]
    struct Rejection<'a> {
        error: &'a str,
    }
    match serde_json::from_slice::<Rejection>(&body).map(|reply| reply.error) {
        Ok("invalid_credentials") => "invalid_credentials",
        Ok("invalid_request") => "invalid_request",
        Ok("selection_conflict") => "selection_conflict",
        Ok("device_not_found") => "device_not_found",
        Ok("service_unavailable") => "service_unavailable",
        _ => "unknown_response",
    }
}

fn read_credential(
    path: &Path,
) -> std::result::Result<(String, CredentialFingerprint), AttemptError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(_) => {
            return Err(AttemptError::AuthenticationPaused(CredentialFingerprint(
                None,
            )));
        }
    };
    let fingerprint = credential_fingerprint(&bytes);
    let stored: StoredCredential = serde_json::from_slice(&bytes)
        .map_err(|_| AttemptError::AuthenticationPaused(fingerprint))?;
    if !valid_credential(&stored.token) {
        return Err(AttemptError::AuthenticationPaused(fingerprint));
    }
    Ok((stored.token, fingerprint))
}

fn credential_fingerprint(bytes: &[u8]) -> CredentialFingerprint {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    CredentialFingerprint(Some(hasher.finish()))
}

async fn wait_for_credential_change(path: &Path, previous: CredentialFingerprint) {
    loop {
        tokio::time::sleep(CREDENTIAL_WATCH_INTERVAL).await;
        let current = fs::read(path)
            .ok()
            .map(|bytes| credential_fingerprint(&bytes))
            .unwrap_or(CredentialFingerprint(None));
        if current != previous {
            return;
        }
    }
}

fn valid_ticket(value: &str) -> bool {
    let Some(secret) = value.strip_prefix("pet_v1_") else {
        return false;
    };
    if secret.len() != 43
        || !secret
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return false;
    }
    URL_SAFE_NO_PAD
        .decode(secret)
        .is_ok_and(|decoded| decoded.len() == 32 && URL_SAFE_NO_PAD.encode(decoded) == secret)
}

fn validate_tunnel_url(value: &str, public_endpoints_only: bool) -> Result<Url> {
    let url = Url::parse(value).map_err(|_| Error::Protocol("invalid tunnel URL"))?;
    let public_host = match url.host() {
        Some(url::Host::Domain(hostname)) => endpoint::is_public_hostname(hostname),
        Some(url::Host::Ipv4(address)) => endpoint::is_public_ip(&address.to_string()),
        Some(url::Host::Ipv6(address)) => endpoint::is_public_ip(&address.to_string()),
        None => return Err(Error::Protocol("tunnel URL has no host")),
    };
    if url.scheme() != "wss"
        || (public_endpoints_only && !public_host)
        || !endpoint::is_safe_port(url.port().unwrap_or(443))
        || url.path() != "/tunnel"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Protocol(
            "tunnel URL must be wss://public-host[:safe-port]/tunnel",
        ));
    }
    Ok(url)
}

fn jittered(base: Duration) -> Duration {
    let mut bytes = [0; 2];
    let jitter = getrandom::fill(&mut bytes)
        .map(|()| u16::from_be_bytes(bytes) as u64 % 1000)
        .unwrap_or(0);
    base + Duration::from_millis(jitter)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{
        credential_fingerprint, valid_credential, valid_ticket, validate_tunnel_url,
        wait_for_credential_change,
    };

    #[tokio::test]
    async fn ticket_rejections_only_expose_known_cloud_errors() {
        for (body, expected) in [
            (
                r#"{"error":"selection_conflict","ticket":"private"}"#.to_owned(),
                "selection_conflict",
            ),
            (
                r#"{"error":"service_unavailable"}"#.to_owned(),
                "service_unavailable",
            ),
            (
                r#"{"error":"Bearer private"}"#.to_owned(),
                "unknown_response",
            ),
            ("<html>private</html>".to_owned(), "unknown_response"),
            ("x".repeat(4097), "oversized_response"),
        ] {
            let response = axum::http::Response::new(body).into();
            assert_eq!(super::ticket_error_type(response).await, expected);
        }
    }

    #[test]
    fn credentials_and_tickets_use_distinct_strict_formats() {
        let secret = "v7-_".repeat(10) + "v78";
        let credential = format!("ptr_v1_0199791c-6600-7000-8000-000000000001_{secret}");
        let ticket = format!("pet_v1_{secret}");
        assert!(valid_credential(&credential));
        assert!(!valid_credential(&ticket));
        assert!(valid_ticket(&ticket));
        assert!(!valid_ticket(&credential));
        for invalid in [
            format!("ptt_v1_0195e7c1-1b22-7c33-9d44-123456789abc_{secret}"),
            format!("pet_v2_{secret}"),
            format!("{ticket}_extra"),
            format!("pet_v1_{}=", &secret[..42]),
            format!("pet_v1_{}", &secret[..42]),
        ] {
            assert!(!valid_ticket(&invalid), "{invalid}");
        }
    }

    #[test]
    fn tunnel_url_accepts_only_the_wss_tunnel_endpoint() {
        for public_only in [true, false] {
            assert!(validate_tunnel_url("wss://edge.example/tunnel", public_only).is_ok());
            let custom =
                validate_tunnel_url("wss://edge.example:8443/tunnel", public_only).unwrap();
            assert_eq!(custom.port(), Some(8443));
            assert_eq!(custom.as_str(), "wss://edge.example:8443/tunnel");
            for value in [
                "ws://edge.example/tunnel",
                "wss://user:secret@edge.example/tunnel",
                "wss://edge.example/other",
                "wss://edge.example/tunnel?ticket=secret",
                "wss://edge.example/tunnel#fragment",
                "wss://edge.example:25/tunnel",
                "wss://edge.example:6000/tunnel",
            ] {
                assert!(validate_tunnel_url(value, public_only).is_err(), "{value}");
            }
        }
    }

    #[test]
    fn public_tunnel_urls_require_a_public_hostname() {
        for value in [
            "wss://edge.example.com/tunnel",
            "wss://Edge.Example.com:8443/tunnel",
            "wss://sg.edge.pontia.dev/tunnel",
            "wss://pontia.dev/tunnel",
            "wss://edge.pontia.run/tunnel",
            "wss://8.8.8.8/tunnel",
            "wss://[2606:4700:4700::1111]:8443/tunnel",
        ] {
            assert!(validate_tunnel_url(value, true).is_ok(), "{value}");
        }
        for value in [
            "wss://127.0.0.1/tunnel",
            "wss://[::1]/tunnel",
            "wss://192.0.2.1/tunnel",
            "wss://[2001:db8::1]/tunnel",
            "wss://localhost/tunnel",
            "wss://edge.localhost/tunnel",
            "wss://printer.local/tunnel",
            "wss://service.internal/tunnel",
            "wss://router.home.arpa/tunnel",
            "wss://intranet/tunnel",
        ] {
            assert!(validate_tunnel_url(value, true).is_err(), "{value}");
        }
        // Caller-provided clients own their network and may use loopback test endpoints.
        assert!(validate_tunnel_url("wss://127.0.0.1:8443/tunnel", false).is_ok());
    }

    #[tokio::test]
    async fn authentication_pause_waits_for_the_credential_to_change() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("auth.json");
        std::fs::write(&path, b"old credential").unwrap();
        let wait = wait_for_credential_change(&path, credential_fingerprint(b"old credential"));
        tokio::pin!(wait);
        assert!(
            tokio::time::timeout(Duration::from_millis(25), &mut wait)
                .await
                .is_err()
        );
        std::fs::write(&path, b"new credential").unwrap();
        tokio::time::timeout(Duration::from_millis(50), wait)
            .await
            .unwrap();
    }
}

#[cfg(test)]
mod dial_tests;
