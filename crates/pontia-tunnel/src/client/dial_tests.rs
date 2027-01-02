use super::*;
use rustls::{
    ServerConfig,
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::{
    accept_hdr_async,
    tungstenite::handshake::server::{Request, Response},
};

fn certificate(host: &str) -> (CertificateDer<'static>, TlsAcceptor) {
    let key = rcgen::generate_simple_self_signed(vec![host.to_owned()]).unwrap();
    let cert = key.cert.der().clone();
    let tls = ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.clone()],
            PrivatePkcs8KeyDer::from(key.signing_key.serialize_der()).into(),
        )
        .unwrap();
    (cert, TlsAcceptor::from(Arc::new(tls)))
}

fn client(certs: Vec<CertificateDer<'static>>) -> RemoteClient {
    let mut roots = RootCertStore::empty();
    for cert in certs {
        roots.add(cert).unwrap();
    }
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    RemoteClient::with_clients(
        "https://cloud.example.com",
        Uuid::nil(),
        Path::new("."),
        Client::new(),
        Connector::Rustls(Arc::new(config)),
        DeviceRequestHandler::new(|_| async { unreachable!() }),
    )
    .unwrap()
}

async fn accept_tunnel(
    listener: TcpListener,
    tls: TlsAcceptor,
    authority: String,
    selected: &'static str,
) -> tokio_tungstenite::WebSocketStream<tokio_rustls::server::TlsStream<tokio::net::TcpStream>> {
    let socket = tls
        .accept(listener.accept().await.unwrap().0)
        .await
        .unwrap();
    #[expect(
        clippy::result_large_err,
        reason = "tungstenite defines the callback error type"
    )]
    accept_hdr_async(socket, |req: &Request, mut res: Response| {
        assert_eq!(req.headers()["host"], authority);
        assert_eq!(
            req.headers()["sec-websocket-protocol"],
            "pontia-tunnel-mux-v1, pontia-tunnel-h2-v1"
        );
        assert_eq!(req.uri().path(), "/tunnel");
        assert_eq!(req.headers()["authorization"], "Bearer test-ticket");
        res.headers_mut()
            .insert("sec-websocket-protocol", HeaderValue::from_static(selected));
        Ok(res)
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn loopback_preserves_identity_and_falls_back_to_h2_on_legacy_edge() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let authority = format!("edge.invalid:{}", listener.local_addr().unwrap().port());
    let url = Url::parse(&format!("wss://{authority}/tunnel")).unwrap();
    let (cert, tls) = certificate("edge.invalid");
    let server = tokio::spawn(async move {
        let mut health = tls
            .accept(listener.accept().await.unwrap().0)
            .await
            .unwrap();
        assert_eq!(health.get_ref().1.server_name(), Some("edge.invalid"));
        let mut header = Vec::new();
        while !header.ends_with(b"\r\n\r\n") {
            header.push(health.read_u8().await.unwrap());
        }
        let header = String::from_utf8(header).unwrap().to_ascii_lowercase();
        assert!(header.starts_with("get /healthz http/1.1\r\n"));
        assert!(header.contains(&format!("\r\nhost: {authority}\r\n")));
        health
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .await
            .unwrap();
        accept_tunnel(listener, tls, authority, protocol::H2_SUBPROTOCOL).await;
    });
    let client = client(vec![cert]);
    let id = Uuid::new_v4();
    let candidate = Candidate {
        id,
        tunnel_url: url.to_string(),
    };
    assert_eq!(probe_latency(&client, candidate).await.unwrap().1, id);
    let (_, selected) = client.connection(&url, "test-ticket").await.unwrap();
    assert_eq!(selected, protocol::TunnelProtocol::H2);
    server.await.unwrap();
}

#[tokio::test]
async fn trusted_loopback_certificate_for_wrong_host_falls_back_to_original_ip() {
    let direct = TcpListener::bind("[::1]:0").await.unwrap();
    let addr = direct.local_addr().unwrap();
    let local = TcpListener::bind(("127.0.0.1", addr.port())).await.unwrap();
    let (wrong_cert, wrong_tls) = certificate("wrong.example.com");
    let (cert, tls) = certificate("::1");
    let wrong = tokio::spawn(async move {
        assert!(
            wrong_tls
                .accept(local.accept().await.unwrap().0)
                .await
                .is_err()
        );
    });
    let server = tokio::spawn(accept_tunnel(
        direct,
        tls,
        addr.to_string(),
        protocol::SUBPROTOCOL,
    ));
    let url = Url::parse(&format!("wss://{addr}/tunnel")).unwrap();
    client(vec![cert, wrong_cert])
        .connection(&url, "test-ticket")
        .await
        .unwrap();
    server.await.unwrap();
    timeout(Duration::from_secs(2), wrong)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn stalled_local_tls_handshake_does_not_block_original_address() {
    let direct = TcpListener::bind("[::1]:0").await.unwrap();
    let addr = direct.local_addr().unwrap();
    let _stalled = TcpListener::bind(("127.0.0.1", addr.port())).await.unwrap();
    let (cert, tls) = certificate("::1");
    let server = tokio::spawn(accept_tunnel(
        direct,
        tls,
        addr.to_string(),
        protocol::SUBPROTOCOL,
    ));
    let url = Url::parse(&format!("wss://{addr}/tunnel")).unwrap();
    let client = client(vec![cert]);
    timeout(
        Duration::from_secs(2),
        client.connection(&url, "test-ticket"),
    )
    .await
    .unwrap()
    .unwrap();
    server.await.unwrap();
}

#[test]
fn handshake_requires_one_selected_supported_protocol() {
    let mut headers = axum::http::HeaderMap::new();
    let name = "sec-websocket-protocol";
    assert!(selected_protocol(&headers).is_none());
    headers.insert(name, HeaderValue::from_static("other"));
    assert!(selected_protocol(&headers).is_none());
    headers.insert(name, HeaderValue::from_static(protocol::SUBPROTOCOL));
    assert_eq!(
        selected_protocol(&headers),
        Some(protocol::TunnelProtocol::Mux)
    );
    headers.insert(name, HeaderValue::from_static(protocol::H2_SUBPROTOCOL));
    assert_eq!(
        selected_protocol(&headers),
        Some(protocol::TunnelProtocol::H2)
    );
    headers.append(name, HeaderValue::from_static("other"));
    assert!(selected_protocol(&headers).is_none());
}

#[tokio::test]
async fn connection_state_tracks_negotiated_protocol_until_disconnect() {
    for (header, expected) in [
        (protocol::SUBPROTOCOL, protocol::TunnelProtocol::Mux),
        (protocol::H2_SUBPROTOCOL, protocol::TunnelProtocol::H2),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let authority = format!("edge.invalid:{}", listener.local_addr().unwrap().port());
        let url = Url::parse(&format!("wss://{authority}/tunnel")).unwrap();
        let (cert, tls) = certificate("edge.invalid");
        let server = tokio::spawn(accept_tunnel(listener, tls, authority, header));
        let client = client(vec![cert]);
        let mut state = client.connection_state();
        assert_eq!(*state.borrow(), None);
        let (socket, selected) = client.connection(&url, "test-ticket").await.unwrap();
        let (_shutdown, rx) = watch::channel(false);
        let task = tokio::spawn(async move { client.serve_connection(socket, selected, rx).await });
        timeout(Duration::from_secs(3), state.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(*state.borrow(), Some(expected));
        drop(server.await.unwrap());
        timeout(Duration::from_secs(3), task)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(*state.borrow(), None);
    }
}
