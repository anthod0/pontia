mod driver;
mod flow;
mod frame;
mod h2;
use crate::protocol::{self, HeaderDirection, TunnelRoute};
use axum::{
    body::Body,
    extract::ws::WebSocket,
    http::{Request, Response, StatusCode},
};
use futures_util::future::BoxFuture;
use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch},
    task::JoinHandle,
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream,
    tungstenite::{Error as WebSocketError, error::ProtocolError},
};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const RESPONSE_HEAD_TIMEOUT: Duration = Duration::from_secs(30);
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_BODY_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(15);
const KEEP_ALIVE_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) type DeviceSocket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

#[derive(Debug, thiserror::Error)]
pub enum TunnelError {
    #[error("device tunnel is unavailable")]
    Unavailable,
    #[error("device tunnel has no free streams")]
    Overloaded,
    #[error("device tunnel response timed out")]
    Timeout,
    #[error("device tunnel transport failed")]
    Failure,
    #[error("invalid tunneled HTTP request")]
    InvalidRequest,
}

#[derive(Clone)]
pub struct DeviceRequestHandler(
    Arc<dyn Fn(Request<Body>) -> BoxFuture<'static, Response<Body>> + Send + Sync>,
);

impl DeviceRequestHandler {
    pub fn new<F, Fut>(handler: F) -> Self
    where
        F: Fn(Request<Body>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Response<Body>> + Send + 'static,
    {
        Self(Arc::new(move |request| Box::pin(handler(request))))
    }

    async fn handle(&self, request: Request<Body>) -> Response<Body> {
        (self.0)(request).await
    }
}

#[derive(Clone)]
pub struct TunnelConnection {
    sender: Sender,
    stop: watch::Sender<Option<u16>>,
    e2e_streams: Arc<Semaphore>,
    webhook_streams: Arc<Semaphore>,
    webhook_window: Arc<std::sync::Mutex<WebhookWindow>>,
    preview_http_streams: Arc<Semaphore>,
    preview_ws_streams: Arc<Semaphore>,
    unavailable: Arc<AtomicBool>,
}

#[derive(Clone)]
enum Sender {
    Mux(mpsc::Sender<Call>),
    H2(h2::Client),
}

struct WebhookWindow {
    start: Instant,
    requests: u32,
}

impl WebhookWindow {
    fn admit(&mut self, now: Instant) -> Result<(), TunnelError> {
        if now.duration_since(self.start) >= Duration::from_secs(1) {
            self.start = now;
            self.requests = 0;
        }
        if self.requests >= 32 {
            return Err(TunnelError::Overloaded);
        }
        self.requests += 1;
        Ok(())
    }
}

impl TunnelConnection {
    pub async fn request(&self, request: Request<Body>) -> Result<Response<Body>, TunnelError> {
        self.request_e2e(request).await
    }

    pub async fn request_e2e(&self, request: Request<Body>) -> Result<Response<Body>, TunnelError> {
        self.send(request, TunnelRoute::E2e).await
    }

    pub async fn request_webhook(
        &self,
        request: Request<Body>,
    ) -> Result<Response<Body>, TunnelError> {
        let Some(route @ TunnelRoute::Webhook { .. }) = TunnelRoute::parse(request.uri()) else {
            return Err(TunnelError::InvalidRequest);
        };
        if !route.allows(request.method()) {
            return Err(TunnelError::InvalidRequest);
        }
        self.webhook_window
            .lock()
            .expect("webhook rate window")
            .admit(Instant::now())?;
        self.send(request, route).await
    }

    pub async fn request_preview_http(
        &self,
        request: Request<Body>,
    ) -> Result<Response<Body>, TunnelError> {
        let Some(route @ TunnelRoute::PreviewHttp { .. }) = TunnelRoute::parse(request.uri())
        else {
            return Err(TunnelError::InvalidRequest);
        };
        self.send(request, route).await
    }

    pub async fn open_preview_ws(
        &self,
        request: Request<Body>,
    ) -> Result<Response<Body>, TunnelError> {
        let Some(route @ TunnelRoute::PreviewWs { .. }) = TunnelRoute::parse(request.uri()) else {
            return Err(TunnelError::InvalidRequest);
        };
        self.send(request, route).await
    }

    async fn send(
        &self,
        request: Request<Body>,
        route: TunnelRoute,
    ) -> Result<Response<Body>, TunnelError> {
        if self.unavailable.load(Ordering::Acquire) {
            return Err(TunnelError::Unavailable);
        }
        let (pool, head_timeout) = match route {
            TunnelRoute::E2e => {
                if !protocol::canonical_tunnel_uri(request.uri()) {
                    return Err(TunnelError::InvalidRequest);
                }
                (&self.e2e_streams, RESPONSE_HEAD_TIMEOUT)
            }
            TunnelRoute::Webhook { .. } => (&self.webhook_streams, RESPONSE_HEAD_TIMEOUT),
            TunnelRoute::PreviewHttp { .. } => {
                (&self.preview_http_streams, Duration::from_secs(60))
            }
            TunnelRoute::PreviewWs { .. } => (&self.preview_ws_streams, Duration::from_secs(15)),
        };
        let permit = pool.clone().try_acquire_owned().map_err(|_| {
            if self.unavailable.load(Ordering::Acquire) {
                TunnelError::Unavailable
            } else {
                TunnelError::Overloaded
            }
        })?;
        let permit = Arc::new(permit);
        let (mut parts, body) = request.into_parts();
        if route != TunnelRoute::E2e {
            parts.headers =
                protocol::tunnel_headers(&parts.headers, route, HeaderDirection::Request);
        }
        if !route.allows(&parts.method)
            || parts.uri.scheme_str() != Some("https")
            || parts.uri.authority().map(|a| a.as_str()) != Some("pontia-device")
            || (route == TunnelRoute::E2e
                && !parts.headers.keys().all(protocol::request_header_allowed))
        {
            return Ok(invalid_response());
        }
        let sender = match &self.sender {
            Sender::H2(client) => {
                return client
                    .send(
                        Request::from_parts(parts, body),
                        route,
                        permit,
                        head_timeout,
                        &self.unavailable,
                    )
                    .await;
            }
            Sender::Mux(sender) => sender,
        };
        let head = frame::open(0, route, &parts.method, &parts.uri, &parts.headers)
            .ok_or(TunnelError::InvalidRequest)?;
        let (done, finished) = oneshot::channel();
        let (reply, response) = oneshot::channel();
        sender
            .send(Call {
                head,
                route,
                body,
                permit,
                done,
                reply,
            })
            .await
            .map_err(|_| TunnelError::Unavailable)?;
        let deadline = async {
            if matches!(route, TunnelRoute::E2e | TunnelRoute::Webhook { .. }) {
                let _ = finished.await;
            }
            tokio::time::sleep(head_timeout).await
        };
        tokio::select! {
            result = response => result.unwrap_or(Err(TunnelError::Unavailable)),
            () = deadline => Err(TunnelError::Timeout),
        }
    }

    pub fn mark_unavailable(&self) {
        self.stop(0)
    }

    pub fn replaced(&self) {
        self.stop(1)
    }

    fn stop(&self, reason: u16) {
        self.stop.send_replace(Some(reason));
        self.unavailable.store(true, Ordering::Release);
        self.e2e_streams.close();
        self.webhook_streams.close();
        self.preview_http_streams.close();
        self.preview_ws_streams.close();
    }
}

struct Call {
    head: frame::Frame,
    route: TunnelRoute,
    body: Body,
    permit: Arc<OwnedSemaphorePermit>,
    done: oneshot::Sender<()>,
    reply: oneshot::Sender<Result<Response<Body>, TunnelError>>,
}

pub struct TunnelRuntime {
    driver: JoinHandle<Result<(), TunnelError>>,
}

impl TunnelRuntime {
    pub async fn run(mut self) -> Result<(), TunnelError> {
        (&mut self.driver).await.map_err(|_| TunnelError::Failure)?
    }
}

impl Drop for TunnelRuntime {
    fn drop(&mut self) {
        self.driver.abort();
    }
}

pub async fn connect_edge(
    mut socket: WebSocket,
) -> Result<(TunnelConnection, TunnelRuntime), TunnelError> {
    let (stop, mut shutdown) = watch::channel(None);
    let unavailable = Arc::new(AtomicBool::new(false));
    let (sender, runtime) = if socket
        .protocol()
        .is_some_and(|v| v == protocol::H2_SUBPROTOCOL)
    {
        let (client, runtime) = h2::connect_edge(socket, shutdown).await?;
        (Sender::H2(client), runtime)
    } else {
        let limits = driver::handshake(&mut socket, false).await?;
        let (sender, calls) = mpsc::channel(240);
        let session = driver::Session::edge(limits, calls, unavailable.clone());
        let driver = tokio::spawn(session.run(socket, async move {
            let _ = shutdown.changed().await;
            (*shutdown.borrow()).unwrap_or(0)
        }));
        (Sender::Mux(sender), TunnelRuntime { driver })
    };
    Ok((
        TunnelConnection {
            sender,
            stop,
            e2e_streams: Arc::new(Semaphore::new(64)),
            webhook_streams: Arc::new(Semaphore::new(16)),
            webhook_window: Arc::new(std::sync::Mutex::new(WebhookWindow {
                start: Instant::now(),
                requests: 0,
            })),
            preview_http_streams: Arc::new(Semaphore::new(128)),
            preview_ws_streams: Arc::new(Semaphore::new(32)),
            unavailable,
        },
        runtime,
    ))
}

pub async fn serve_device(
    socket: DeviceSocket,
    handler: DeviceRequestHandler,
    shutdown: watch::Receiver<bool>,
) -> Result<(), TunnelError> {
    serve_device_with_protocol(protocol::TunnelProtocol::Mux, socket, handler, shutdown).await
}

pub async fn serve_device_with_protocol(
    selected: protocol::TunnelProtocol,
    socket: DeviceSocket,
    handler: DeviceRequestHandler,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), TunnelError> {
    if selected == protocol::TunnelProtocol::H2 {
        return h2::serve_device(socket, handler, shutdown).await;
    }
    let mut socket = driver::device_socket(socket);
    let limits = driver::handshake(&mut socket, true).await?;
    driver::Session::device(limits, handler)
        .run(socket, async move {
            wait_for_shutdown(&mut shutdown).await;
            0
        })
        .await
}

fn invalid_response() -> Response<Body> {
    Response::builder()
        .status(StatusCode::BAD_REQUEST)
        .header("content-type", "application/json")
        .body(Body::from(r#"{"error":{"code":"invalid_tunnel_request","message":"invalid tunneled HTTP request"}}"#))
        .expect("static response")
}

async fn wait_for_shutdown(shutdown: &mut watch::Receiver<bool>) {
    while !*shutdown.borrow_and_update() {
        if shutdown.changed().await.is_err() {
            return;
        }
    }
}

fn close_reason(reason: &str) -> &'static str {
    match reason {
        "" => "empty",
        "protocol error" => "protocol error",
        "going away" => "going away",
        "service restart" => "service restart",
        _ => "redacted",
    }
}

pub(super) fn log_websocket_error(operation: &str, error: &WebSocketError) {
    let (error_type, io_kind) = match error {
        WebSocketError::Io(cause) => ("io", Some(cause.kind())),
        WebSocketError::Protocol(ProtocolError::ResetWithoutClosingHandshake) => {
            ("reset_without_close", None)
        }
        WebSocketError::Protocol(_) => ("protocol", None),
        WebSocketError::Http(_) => ("http", None),
        WebSocketError::Tls(_) => ("tls", None),
        WebSocketError::Capacity(_) => ("capacity", None),
        WebSocketError::ConnectionClosed | WebSocketError::AlreadyClosed => ("closed", None),
        _ => ("websocket", None),
    };
    tracing::warn!(
        operation,
        error_type,
        http_status = match error {
            WebSocketError::Http(response) => Some(response.status().as_u16()),
            _ => None,
        },
        io_kind = io_kind.map(tracing::field::debug),
        "device WebSocket transport failed"
    );
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, TunnelError, WebhookWindow, close_reason};

    #[test]
    fn webhook_burst_resets_after_one_second() {
        let start = Instant::now();
        let mut window = WebhookWindow { start, requests: 0 };
        for _ in 0..32 {
            window.admit(start).unwrap();
        }
        assert!(matches!(
            window.admit(start + Duration::from_millis(999)),
            Err(TunnelError::Overloaded)
        ));
        window.admit(start + Duration::from_secs(1)).unwrap();
    }

    #[test]
    fn only_known_websocket_close_reasons_reach_logs() {
        assert_eq!(close_reason("protocol error"), "protocol error");
        assert_eq!(close_reason(""), "empty");
        assert_eq!(close_reason("protocol error: Bearer private"), "redacted");
        assert_eq!(close_reason("session=private"), "redacted");
    }
}
