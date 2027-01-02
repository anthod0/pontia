#![allow(dead_code)]

use std::{
    collections::HashMap,
    future::Future,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, Request, Response, StatusCode, header},
    routing::{get, post},
};
use axum_server::{Handle, tls_rustls::RustlsConfig};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{Signer, SigningKey};
use futures_util::StreamExt;
use pontia_edge::config::PortPreviewConfig;
use pontia_edge::{BrowserOrigins, ConnectionLimits, Edge, TicketRedeemer};
use pontia_tunnel::{DeviceRequestHandler, protocol, serve_device};
use rustls::{ClientConfig, RootCertStore, ServerConfig, pki_types::PrivatePkcs8KeyDer};
use serde::Deserialize;
use tokio::{net::TcpStream, sync::watch, task::JoinHandle, time::timeout};
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config,
    tungstenite::{Message as WsMessage, client::IntoClientRequest},
};
use uuid::Uuid;

pub type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
pub const CLI_CREDENTIAL: &str =
    "ptr_v1_0199791c-6600-7000-8000-000000000001_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
pub const EDGE_CREDENTIAL: &str =
    "pec_v1_01a0e686-24d4-75e8-866d-5710ffe3b2b5_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

pub const EDGE_ID: &str = "01a0e686-24d4-75e8-866d-5710ffe3b2b5";

fn new_ticket() -> String {
    format!("pet_v1_{}{}", Uuid::new_v4().simple(), "A".repeat(11))
}

#[derive(Default)]
struct Redemptions {
    paused: watch::Sender<bool>,
    count: AtomicUsize,
}

#[derive(Clone)]
struct CloudState {
    tickets: Arc<Mutex<HashMap<String, Uuid>>>,
    issued: Arc<AtomicUsize>,
    redemptions: Arc<Redemptions>,
    tunnel_url: String,
    slow_tunnel: String,
}

#[derive(Deserialize)]
struct RedeemRequest {
    ticket: String,
}

pub struct TestEdge {
    pub root: tempfile::TempDir,
    pub edge: Edge,
    pub tunnel_url: String,
    pub edge_origin: String,
    pub cloud_origin: String,
    pub connector: Connector,
    pub http: reqwest::Client,
    pub edge_tls: RustlsConfig,
    tickets: Arc<Mutex<HashMap<String, Uuid>>>,
    issued: Arc<AtomicUsize>,
    redemptions: Arc<Redemptions>,
    edge_handle: Handle<std::net::SocketAddr>,
    edge_task: JoinHandle<std::io::Result<()>>,
    cloud_handle: Handle<std::net::SocketAddr>,
    cloud_task: JoinHandle<std::io::Result<()>>,
}

impl TestEdge {
    pub async fn start() -> Self {
        Self::start_with_preview(None).await
    }

    pub async fn start_with_preview(port_preview: Option<PortPreviewConfig>) -> Self {
        let root = tempfile::tempdir().unwrap();
        let rcgen::CertifiedKey { cert, signing_key } =
            rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let server_tls = || {
            ServerConfig::builder_with_provider(provider.clone())
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert.der().clone()],
                    PrivatePkcs8KeyDer::from(signing_key.serialize_der()).into(),
                )
                .unwrap()
        };
        let mut roots = RootCertStore::empty();
        roots.add(cert.der().clone()).unwrap();
        let client_tls = ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let connector = Connector::Rustls(Arc::new(client_tls));
        let http = reqwest::Client::builder()
            .add_root_certificate(reqwest::Certificate::from_der(cert.der()).unwrap())
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();

        let edge_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        edge_listener.set_nonblocking(true).unwrap();
        let edge_origin = format!(
            "https://127.0.0.1:{}",
            edge_listener.local_addr().unwrap().port()
        );
        let tunnel_url = format!("{edge_origin}/tunnel").replacen("https://", "wss://", 1);
        let cloud_listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        cloud_listener.set_nonblocking(true).unwrap();
        let cloud_origin = format!(
            "https://127.0.0.1:{}",
            cloud_listener.local_addr().unwrap().port()
        );
        let tickets = Arc::new(Mutex::new(HashMap::new()));
        let issued = Arc::new(AtomicUsize::new(0));
        let redemptions = Arc::new(Redemptions::default());
        let cloud_state = CloudState {
            tickets: tickets.clone(),
            issued: issued.clone(),
            redemptions: redemptions.clone(),
            slow_tunnel: format!("{}/tunnel", cloud_origin.replace("https:", "wss:")),
            tunnel_url: tunnel_url.clone(),
        };
        let cloud = Router::new()
            .route(
                "/api/remote/devices/{device_id}/tunnel-tickets",
                post(issue),
            )
            .route(
                "/healthz",
                get(|headers: HeaderMap| async move {
                    assert!(headers.get(header::AUTHORIZATION).is_none());
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    "ok"
                }),
            )
            .route("/api/edge/tunnel-tickets/redeem", post(redeem))
            .with_state(cloud_state);
        let cloud_handle = Handle::new();
        let cloud_task = tokio::spawn(
            axum_server::from_tcp_rustls(
                cloud_listener,
                RustlsConfig::from_config(Arc::new(server_tls())),
            )
            .unwrap()
            .handle(cloud_handle.clone())
            .serve(cloud.into_make_service()),
        );

        let redeemer =
            TicketRedeemer::with_client(&cloud_origin, EDGE_CREDENTIAL.to_string(), http.clone())
                .unwrap();
        let edge = Edge::new(
            redeemer,
            pontia_edge::AccessTokenVerifier::new(
                EDGE_ID.parse().unwrap(),
                &URL_SAFE_NO_PAD
                    .encode(SigningKey::from_bytes(&[5; 32]).verifying_key().as_bytes()),
            )
            .unwrap(),
            BrowserOrigins::default(),
            ConnectionLimits {
                max_pending: 2,
                ticket_redeem_timeout: Duration::from_secs(10),
            },
        );
        let edge_tls = RustlsConfig::from_config(Arc::new(server_tls()));
        let router = edge.router_with_port_preview(
            "127.0.0.1",
            edge_listener.local_addr().unwrap().port(),
            Some("test.pontia.run"),
            port_preview.as_ref(),
            edge_tls.clone(),
        );
        let edge_handle = Handle::new();
        let edge_task = tokio::spawn(
            axum_server::from_tcp_rustls(edge_listener, edge_tls.clone())
                .unwrap()
                .handle(edge_handle.clone())
                .serve(router.into_make_service()),
        );
        Self {
            root,
            edge,
            tunnel_url,
            edge_origin,
            cloud_origin,
            connector,
            http,
            edge_tls,
            tickets,
            issued,
            redemptions,
            edge_handle,
            edge_task,
            cloud_handle,
            cloud_task,
        }
    }

    pub fn issued_count(&self) -> usize {
        self.issued.load(Ordering::SeqCst)
    }

    pub fn stop_cloud(&self) {
        self.cloud_handle.shutdown();
    }

    pub fn pause_redemptions(&self, paused: bool) {
        self.redemptions.paused.send_replace(paused);
    }

    pub fn redemption_count(&self) -> usize {
        self.redemptions.count.load(Ordering::SeqCst)
    }

    pub fn issue_ticket(&self, device_id: Uuid) -> String {
        let ticket = new_ticket();
        self.tickets
            .lock()
            .unwrap()
            .insert(ticket.clone(), device_id);
        ticket
    }

    pub fn token(&self, device_id: Uuid) -> String {
        self.signed_token(
            device_id,
            EDGE_ID,
            jsonwebtoken::get_current_timestamp(),
            &[5; 32],
        )
    }

    pub fn signed_token(
        &self,
        device_id: Uuid,
        audience: &str,
        issued: u64,
        seed: &[u8; 32],
    ) -> String {
        signed_jwt(
            "JWT",
            &serde_json::json!({
                "device_id": device_id, "user_id": Uuid::now_v7(), "aud": audience, "iat": issued, "exp": issued + 14400,
            }),
            seed,
        )
    }

    pub async fn connect(
        &self,
        ticket: Option<&str>,
    ) -> Result<Socket, tokio_tungstenite::tungstenite::Error> {
        self.connect_with_protocol(ticket, Some(protocol::SUBPROTOCOL))
            .await
    }

    pub async fn connect_with_protocol(
        &self,
        ticket: Option<&str>,
        subprotocol: Option<&str>,
    ) -> Result<Socket, tokio_tungstenite::tungstenite::Error> {
        self.negotiate(ticket, subprotocol)
            .await
            .map(|(socket, _)| socket)
    }

    pub async fn negotiate(
        &self,
        ticket: Option<&str>,
        subprotocol: Option<&str>,
    ) -> Result<(Socket, protocol::TunnelProtocol), tokio_tungstenite::tungstenite::Error> {
        let mut request = self.tunnel_url.as_str().into_client_request().unwrap();
        if let Some(ticket) = ticket {
            request.headers_mut().insert(
                header::AUTHORIZATION,
                format!("Bearer {ticket}").parse().unwrap(),
            );
        }
        if let Some(subprotocol) = subprotocol {
            request
                .headers_mut()
                .insert(header::SEC_WEBSOCKET_PROTOCOL, subprotocol.parse().unwrap());
        }
        timeout(
            Duration::from_secs(10),
            connect_async_tls_with_config(request, None, false, Some(self.connector.clone())),
        )
        .await
        .unwrap()
        .map(|(socket, response)| {
            let mut values = response
                .headers()
                .get_all(header::SEC_WEBSOCKET_PROTOCOL)
                .iter();
            let selected = protocol::TunnelProtocol::from_header(values.next().unwrap()).unwrap();
            assert!(values.next().is_none());
            (socket, selected)
        })
    }

    pub async fn authenticate(&self, device_id: Uuid) -> Socket {
        self.connect(Some(&self.issue_ticket(device_id)))
            .await
            .unwrap()
    }

    pub async fn device<F, Fut>(&self, device_id: Uuid, handler: F) -> TestDevice
    where
        F: Fn(Request<Body>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Response<Body>> + Send + 'static,
    {
        let socket = self.authenticate(device_id).await;
        let (stop, shutdown) = watch::channel(false);
        let task = tokio::spawn(serve_device(
            socket,
            DeviceRequestHandler::new(handler),
            shutdown,
        ));
        wait_for(|| self.edge.online().connection_id(device_id).is_some()).await;
        TestDevice { stop, task }
    }
}

impl Drop for TestEdge {
    fn drop(&mut self) {
        self.edge.shutdown();
        self.edge_handle.shutdown();
        self.cloud_handle.shutdown();
        self.edge_task.abort();
        self.cloud_task.abort();
    }
}

async fn issue(
    State(state): State<CloudState>,
    Path(device_id): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    if headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        != Some(&format!("Bearer {CLI_CREDENTIAL}"))
    {
        return Err(StatusCode::UNAUTHORIZED);
    }
    match query.get("edge_id").map(String::as_str) {
        Some("auto") => {
            return Ok(Json(serde_json::json!({"candidates": [
                {"id": "0195e7d5-1b22-7c33-9d44-123456789abc", "tunnel_url": state.slow_tunnel},
                {"id": EDGE_ID, "tunnel_url": state.tunnel_url},
            ]})));
        }
        Some(EDGE_ID) => {}
        _ => return Err(StatusCode::CONFLICT),
    }
    let ticket = new_ticket();
    state.issued.fetch_add(1, Ordering::SeqCst);
    state
        .tickets
        .lock()
        .unwrap()
        .insert(ticket.clone(), device_id);
    Ok(Json(serde_json::json!({
        "ticket": ticket,
        "tunnel_url": state.tunnel_url,
        "expires_at": "2099-01-01T00:00:00.000Z"
    })))
}

async fn redeem(
    State(state): State<CloudState>,
    headers: HeaderMap,
    Json(request): Json<RedeemRequest>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    authenticate_edge(&headers)?;
    state.redemptions.count.fetch_add(1, Ordering::SeqCst);
    state
        .redemptions
        .paused
        .subscribe()
        .wait_for(|paused| !*paused)
        .await
        .unwrap();
    let device_id = state
        .tickets
        .lock()
        .unwrap()
        .remove(&request.ticket)
        .ok_or(StatusCode::UNAUTHORIZED)?;
    Ok(Json(serde_json::json!({ "device_id": device_id })))
}

fn authenticate_edge(headers: &HeaderMap) -> Result<(), StatusCode> {
    if headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        == Some(&format!("Bearer {EDGE_CREDENTIAL}"))
    {
        Ok(())
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

pub struct TestDevice {
    stop: watch::Sender<bool>,
    task: JoinHandle<Result<(), pontia_tunnel::TunnelError>>,
}

impl Drop for TestDevice {
    fn drop(&mut self) {
        self.stop.send_replace(true);
        self.task.abort();
    }
}

pub async fn protocol_closed(socket: &mut Socket) {
    timeout(Duration::from_secs(3), async {
        loop {
            match socket.next().await {
                Some(Ok(WsMessage::Close(Some(frame)))) => {
                    assert_eq!(
                        frame.code,
                        tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode::Protocol
                    );
                    return;
                }
                Some(Ok(WsMessage::Binary(_))) => {}
                other => panic!("expected binary handshake bytes or protocol close, got {other:?}"),
            }
        }
    })
    .await
    .unwrap();
}

pub async fn wait_for(mut condition: impl FnMut() -> bool) {
    timeout(Duration::from_secs(5), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("condition should become true");
}

pub fn signed_jwt(typ: &str, claims: &serde_json::Value, seed: &[u8; 32]) -> String {
    let header = URL_SAFE_NO_PAD
        .encode(serde_json::to_vec(&serde_json::json!({"alg":"EdDSA","typ":typ})).unwrap());
    let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap());
    let input = format!("{header}.{payload}");
    let signature = SigningKey::from_bytes(seed).sign(input.as_bytes());
    format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
}
