use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

use axum::body::{Body, to_bytes};
use hyper::{Request, StatusCode, client::conn::http1, header::HOST};
use hyper_util::rt::TokioIo;
use rustls::pki_types::ServerName;
use tokio::{net::TcpStream, time::timeout};
use tokio_rustls::{TlsConnector, client::TlsStream};
use tokio_tungstenite::{
    Connector, MaybeTlsStream, client_async_with_config,
    tungstenite::{handshake::client::Request as WsRequest, protocol::WebSocketConfig},
};
use url::{Position, Url};

use crate::transport::{DeviceSocket, log_websocket_error};

const PROBE_TIMEOUT: Duration = Duration::from_millis(200);

async fn connect(url: &Url, connector: &Connector) -> Option<TlsStream<TcpStream>> {
    let Connector::Rustls(config) = connector else {
        return None;
    };
    let host = url
        .host_str()?
        .trim_start_matches('[')
        .trim_end_matches(']');
    let name = ServerName::try_from(host.to_owned()).ok()?;
    let port = url.port_or_known_default()?;
    let addresses = [
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
    ];
    let tcp = TcpStream::connect(addresses.as_slice()).await.ok()?;
    TlsConnector::from(config.clone())
        .connect(name, tcp)
        .await
        .ok()
}

pub(super) async fn websocket(
    url: &Url,
    connector: &Connector,
    request: &WsRequest,
    config: WebSocketConfig,
) -> Option<(DeviceSocket, crate::protocol::TunnelProtocol)> {
    let tls = timeout(PROBE_TIMEOUT, connect(url, connector))
        .await
        .ok()??;
    // Edge redeems the ticket with Cloud before completing the upgrade.
    let (socket, response) = timeout(
        super::CONNECT_TIMEOUT,
        client_async_with_config(request.clone(), MaybeTlsStream::Rustls(tls), Some(config)),
    )
    .await
    .ok()?
    .inspect_err(|error| log_websocket_error("loopback_upgrade", error))
    .ok()?;
    Some((socket, super::selected_protocol(response.headers())?))
}

pub(super) async fn health(url: &Url, connector: &Connector) -> bool {
    timeout(PROBE_TIMEOUT, async {
        let tls = connect(url, connector).await?;
        let (mut sender, connection) = http1::handshake(TokioIo::new(tls)).await.ok()?;
        let request = Request::get(url.path())
            .header(HOST, &url[Position::BeforeHost..Position::AfterPort])
            .body(Body::empty())
            .ok()?;
        let response = async {
            let response = sender.send_request(request).await.ok()?;
            if response.status() != StatusCode::OK {
                return None;
            }
            let bytes = to_bytes(Body::new(response.into_body()), 2).await.ok()?;
            (bytes.as_ref() == b"ok").then_some(())
        };
        tokio::pin!(response);
        tokio::select! { result = &mut response => result, _ = connection => response.await }
    })
    .await
    .is_ok_and(|result| result.is_some())
}
