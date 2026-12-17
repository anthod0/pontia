use std::{
    convert::Infallible,
    error::Error as StdError,
    future::Future,
    io,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    extract::ws::{CloseFrame as AxumCloseFrame, Message as AxumMessage, WebSocket},
    http::{Request, Response, StatusCode, Uri},
};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt, future::BoxFuture};
use http_body::{Body as HttpBody, Frame};
use hyper::{body::Incoming, client::conn::http2::SendRequest, service::service_fn};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, DuplexStream},
    sync::{Mutex, OwnedSemaphorePermit, Semaphore, oneshot, watch},
    task::JoinHandle,
    time::timeout,
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream,
    tungstenite::{
        Error as WebSocketError, Message as TungsteniteMessage,
        error::ProtocolError,
        protocol::frame::{CloseFrame as TungsteniteCloseFrame, coding::CloseCode},
    },
};

use crate::protocol::{self, HeaderDirection, TunnelRoute};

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
    sender: Arc<Mutex<SendRequest<Body>>>,
    e2e_streams: Arc<Semaphore>,
    webhook_streams: Arc<Semaphore>,
    webhook_window: Arc<std::sync::Mutex<WebhookWindow>>,
    preview_http_streams: Arc<Semaphore>,
    preview_ws_streams: Arc<Semaphore>,
    unavailable: Arc<AtomicBool>,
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
            if matches!(route, TunnelRoute::Webhook { .. })
                && !protocol::webhook_headers_fit(&parts.headers)
            {
                return Err(TunnelError::InvalidRequest);
            }
        }
        let body_is_empty = body.is_end_stream();
        let invalid_body = Arc::new(AtomicBool::new(false));
        let (body_finished, finished) = oneshot::channel();
        let request = Request::from_parts(
            parts,
            Body::new(TunnelRequestBody {
                remaining: body_budget(route),
                inner: body,
                _permit: permit.clone(),
                finished: if body_is_empty {
                    let _ = body_finished.send(());
                    None
                } else {
                    Some(body_finished)
                },
                invalid: invalid_body.clone(),
            }),
        );
        let response = {
            let mut sender = self.sender.lock().await;
            sender
                .ready()
                .await
                .map_err(|_| self.connection_error(&invalid_body))?;
            sender.send_request(request)
        };
        let head_deadline = async {
            if route == TunnelRoute::E2e && finished.await.is_err() {
                std::future::pending::<()>().await;
            }
            tokio::time::sleep(head_timeout).await;
        };
        let response = tokio::select! {
            result = response => result.map_err(|_| self.connection_error(&invalid_body))?,
            () = head_deadline => return Err(TunnelError::Timeout),
        };
        let (parts, body) = response.into_parts();
        let permit = (!body.is_end_stream()).then_some(permit);
        Ok(Response::from_parts(
            parts,
            Body::new(PermitBody {
                inner: body,
                permit,
            }),
        ))
    }

    pub fn mark_unavailable(&self) {
        self.unavailable.store(true, Ordering::Release);
        self.e2e_streams.close();
        self.webhook_streams.close();
        self.preview_http_streams.close();
        self.preview_ws_streams.close();
    }

    fn connection_error(&self, invalid_body: &AtomicBool) -> TunnelError {
        if invalid_body.load(Ordering::Acquire) {
            TunnelError::InvalidRequest
        } else if self.unavailable.load(Ordering::Acquire) {
            TunnelError::Unavailable
        } else {
            TunnelError::Failure
        }
    }
}

type BoxError = Box<dyn StdError + Send + Sync>;

fn body_budget(route: TunnelRoute) -> usize {
    if matches!(route, TunnelRoute::Webhook { .. }) {
        protocol::MAX_WEBHOOK_BYTES
    } else {
        usize::MAX
    }
}

fn fits_budget(remaining: &mut usize, frame: &Frame<Bytes>) -> bool {
    let Some(left) = remaining.checked_sub(frame.data_ref().map_or(0, Bytes::len)) else {
        return false;
    };
    *remaining = left;
    true
}

struct TunnelRequestBody {
    remaining: usize,
    _permit: Arc<OwnedSemaphorePermit>,
    inner: Body,
    finished: Option<oneshot::Sender<()>>,
    invalid: Arc<AtomicBool>,
}

impl HttpBody for TunnelRequestBody {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match Pin::new(&mut self.inner).poll_frame(cx) {
            Poll::Ready(Some(Ok(frame))) if frame.is_trailers() => {
                self.invalid.store(true, Ordering::Release);
                Poll::Ready(Some(Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "HTTP trailers are not supported",
                )
                .into())))
            }
            Poll::Ready(Some(Ok(frame))) => {
                if !fits_budget(&mut self.remaining, &frame) {
                    self.invalid.store(true, Ordering::Release);
                    return Poll::Ready(Some(Err("webhook payload too large".into())));
                }
                Poll::Ready(Some(Ok(frame)))
            }
            Poll::Ready(Some(Err(error))) => Poll::Ready(Some(Err(error.into()))),
            Poll::Ready(None) => {
                if let Some(finished) = self.finished.take() {
                    let _ = finished.send(());
                }
                Poll::Ready(None)
            }
            Poll::Pending => Poll::Pending,
        }
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> http_body::SizeHint {
        http_body::SizeHint::default()
    }
}

struct PermitBody {
    inner: Incoming,
    permit: Option<Arc<OwnedSemaphorePermit>>,
}

impl HttpBody for PermitBody {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let result = Pin::new(&mut self.inner).poll_frame(cx);
        if matches!(result, Poll::Ready(None)) || self.inner.is_end_stream() {
            self.permit.take();
        }
        result
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> http_body::SizeHint {
        self.inner.size_hint()
    }
}

pub struct TunnelRuntime {
    driver: JoinHandle<Result<(), hyper::Error>>,
    bridge: JoinHandle<io::Result<()>>,
}

impl TunnelRuntime {
    pub async fn run(mut self) -> Result<(), TunnelError> {
        tokio::select! {
            result = &mut self.driver => result.map_err(|_| TunnelError::Failure)?.map_err(|_| TunnelError::Failure),
            result = &mut self.bridge => result.map_err(|_| TunnelError::Failure)?.map_err(|_| TunnelError::Failure),
        }
    }
}

impl Drop for TunnelRuntime {
    fn drop(&mut self) {
        self.driver.abort();
        self.bridge.abort();
    }
}

pub async fn connect_edge(
    socket: WebSocket,
) -> Result<(TunnelConnection, TunnelRuntime), TunnelError> {
    let (io, bridge, peer_ready) = edge_bridge(socket);
    let mut builder = hyper::client::conn::http2::Builder::new(TokioExecutor::new());
    configure_client(&mut builder);
    let handshake = timeout(HANDSHAKE_TIMEOUT, builder.handshake(TokioIo::new(io)))
        .await
        .map_err(|_| TunnelError::Timeout)?
        .map_err(|_| TunnelError::Failure);
    let (mut sender, connection) = match handshake {
        Ok(connection) => connection,
        Err(error) => {
            bridge.abort();
            return Err(error);
        }
    };
    let mut driver = tokio::spawn(connection);
    tokio::select! {
        result = peer_ready => result.map_err(|_| TunnelError::Failure)?,
        _ = &mut driver => {
            bridge.abort();
            return Err(TunnelError::Failure);
        }
        _ = tokio::time::sleep(HANDSHAKE_TIMEOUT) => {
            driver.abort();
            bridge.abort();
            return Err(TunnelError::Timeout);
        }
    }
    let sender_ready = timeout(HANDSHAKE_TIMEOUT, sender.ready()).await;
    if !matches!(sender_ready, Ok(Ok(_))) {
        driver.abort();
        bridge.abort();
        return Err(if sender_ready.is_err() {
            TunnelError::Timeout
        } else {
            TunnelError::Failure
        });
    }
    Ok((
        TunnelConnection {
            sender: Arc::new(Mutex::new(sender)),
            e2e_streams: Arc::new(Semaphore::new(64)),
            webhook_streams: Arc::new(Semaphore::new(16)),
            webhook_window: Arc::new(std::sync::Mutex::new(WebhookWindow {
                start: Instant::now(),
                requests: 0,
            })),
            preview_http_streams: Arc::new(Semaphore::new(128)),
            preview_ws_streams: Arc::new(Semaphore::new(32)),
            unavailable: Arc::new(AtomicBool::new(false)),
        },
        TunnelRuntime { driver, bridge },
    ))
}

pub async fn serve_device(
    socket: DeviceSocket,
    handler: DeviceRequestHandler,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), TunnelError> {
    let (io, bridge) = device_bridge(socket);
    let service = service_fn(move |request| {
        let handler = handler.clone();
        async move { Ok::<_, Infallible>(handle_device_request(handler, request).await) }
    });
    let mut builder = hyper::server::conn::http2::Builder::new(TokioExecutor::new());
    configure_server(&mut builder);
    let connection = builder.serve_connection(TokioIo::new(io), service);
    tokio::pin!(connection);
    let result = tokio::select! {
        result = &mut connection => result.map_err(device_h2_error),
        _ = wait_for_shutdown(&mut shutdown) => {
            connection.as_mut().graceful_shutdown();
            match timeout(DRAIN_TIMEOUT, &mut connection).await {
                Ok(result) => result.map_err(device_h2_error),
                Err(_) => {
                    tracing::warn!(drain_timeout_secs = DRAIN_TIMEOUT.as_secs(), "device tunnel shutdown timed out");
                    Err(TunnelError::Timeout)
                }
            }
        }
    };
    bridge.abort();
    result
}

fn device_h2_error(error: hyper::Error) -> TunnelError {
    if error.is_timeout() {
        tracing::warn!(
            keep_alive_interval_secs = KEEP_ALIVE_INTERVAL.as_secs(),
            keep_alive_timeout_secs = KEEP_ALIVE_TIMEOUT.as_secs(),
            "device tunnel H2 keep-alive timed out"
        );
    } else {
        let h2 = error
            .source()
            .and_then(|cause| cause.downcast_ref::<h2::Error>());
        let io = error
            .source()
            .and_then(|cause| cause.downcast_ref::<io::Error>());
        tracing::warn!(
            error = %error,
            h2_reason = h2.and_then(h2::Error::reason).map(tracing::field::debug),
            peer_initiated = h2.map(h2::Error::is_remote),
            io_kind = io.map(|cause| tracing::field::debug(cause.kind())),
            "device tunnel H2 connection failed"
        );
    }
    TunnelError::Failure
}

async fn handle_device_request(
    handler: DeviceRequestHandler,
    request: Request<Incoming>,
) -> Response<Body> {
    let Some(route) = device_route(&request) else {
        return invalid_response();
    };
    let (mut parts, body) = request.into_parts();
    let origin = parts
        .uri
        .path_and_query()
        .expect("validated tunnel URI has path")
        .as_str()
        .parse::<Uri>()
        .expect("validated tunnel URI is valid origin-form");
    parts.uri = origin;
    parts.headers = protocol::tunnel_headers(&parts.headers, route, HeaderDirection::Request);
    if matches!(route, TunnelRoute::Webhook { .. })
        && !protocol::webhook_headers_fit(&parts.headers)
    {
        return invalid_response();
    }
    let response = handler
        .handle(Request::from_parts(
            parts,
            Body::new(DeviceRequestBody {
                remaining: body_budget(route),
                inner: body,
                idle: (!matches!(route, TunnelRoute::PreviewWs { .. }))
                    .then(|| Box::pin(tokio::time::sleep(REQUEST_BODY_IDLE_TIMEOUT))),
            }),
        ))
        .await;
    let (mut parts, body) = response.into_parts();
    if parts.status.is_informational() || parts.status == StatusCode::SWITCHING_PROTOCOLS {
        return invalid_response();
    }
    parts.headers = protocol::tunnel_headers(&parts.headers, route, HeaderDirection::Response);
    Response::from_parts(parts, Body::new(ResponseBody(body)))
}

struct DeviceRequestBody {
    remaining: usize,
    inner: Incoming,
    idle: Option<Pin<Box<tokio::time::Sleep>>>,
}

impl HttpBody for DeviceRequestBody {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match Pin::new(&mut self.inner).poll_frame(cx) {
            Poll::Ready(Some(Ok(frame))) if frame.is_trailers() => {
                Poll::Ready(Some(Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "HTTP trailers are not supported",
                )
                .into())))
            }
            Poll::Ready(Some(Ok(frame))) => {
                if !fits_budget(&mut self.remaining, &frame) {
                    return Poll::Ready(Some(Err("webhook payload too large".into())));
                }
                if let Some(idle) = &mut self.idle {
                    idle.as_mut()
                        .reset(tokio::time::Instant::now() + REQUEST_BODY_IDLE_TIMEOUT);
                }
                Poll::Ready(Some(Ok(frame)))
            }
            Poll::Ready(Some(Err(error))) => Poll::Ready(Some(Err(error.into()))),
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending
                if self
                    .idle
                    .as_mut()
                    .is_some_and(|idle| idle.as_mut().poll(cx).is_ready()) =>
            {
                Poll::Ready(Some(Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "tunnel request body timed out",
                )
                .into())))
            }
            Poll::Pending => Poll::Pending,
        }
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> http_body::SizeHint {
        http_body::SizeHint::default()
    }
}

struct ResponseBody(Body);

impl HttpBody for ResponseBody {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match Pin::new(&mut self.0).poll_frame(cx) {
            Poll::Ready(Some(Ok(frame))) if frame.is_trailers() => {
                Poll::Ready(Some(Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "HTTP trailers are not supported",
                )
                .into())))
            }
            Poll::Ready(Some(Ok(frame))) => Poll::Ready(Some(Ok(frame))),
            Poll::Ready(Some(Err(error))) => Poll::Ready(Some(Err(error.into()))),
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }

    fn is_end_stream(&self) -> bool {
        self.0.is_end_stream()
    }

    fn size_hint(&self) -> http_body::SizeHint {
        http_body::SizeHint::default()
    }
}

fn device_route(request: &Request<Incoming>) -> Option<TunnelRoute> {
    let uri = request.uri();
    let route = TunnelRoute::parse(uri)?;
    (uri.scheme_str() == Some("https")
        && uri.authority()?.as_str() == "pontia-device"
        && route.allows(request.method())
        && (route != TunnelRoute::E2e
            || request
                .headers()
                .keys()
                .all(protocol::request_header_allowed)))
    .then_some(route)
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

fn configure_client(builder: &mut hyper::client::conn::http2::Builder<TokioExecutor>) {
    builder
        .timer(TokioTimer::new())
        .initial_stream_window_size(protocol::STREAM_WINDOW_BYTES)
        .initial_connection_window_size(protocol::CONNECTION_WINDOW_BYTES)
        .max_frame_size(protocol::MAX_FRAME_BYTES)
        .max_header_list_size(protocol::MAX_HEADER_LIST_BYTES)
        .max_send_buf_size(protocol::MAX_WRITER_BUFFER_BYTES)
        .keep_alive_interval(Some(KEEP_ALIVE_INTERVAL))
        .keep_alive_timeout(KEEP_ALIVE_TIMEOUT)
        .keep_alive_while_idle(true);
}

fn configure_server(builder: &mut hyper::server::conn::http2::Builder<TokioExecutor>) {
    builder
        .timer(TokioTimer::new())
        .initial_stream_window_size(protocol::STREAM_WINDOW_BYTES)
        .initial_connection_window_size(protocol::CONNECTION_WINDOW_BYTES)
        .max_frame_size(protocol::MAX_FRAME_BYTES)
        .max_header_list_size(protocol::MAX_HEADER_LIST_BYTES)
        .max_concurrent_streams(protocol::MAX_CONCURRENT_STREAMS as u32)
        .max_send_buf_size(protocol::MAX_WRITER_BUFFER_BYTES)
        .keep_alive_interval(Some(KEEP_ALIVE_INTERVAL))
        .keep_alive_timeout(KEEP_ALIVE_TIMEOUT);
}

fn edge_bridge(
    socket: WebSocket,
) -> (
    DuplexStream,
    JoinHandle<io::Result<()>>,
    oneshot::Receiver<()>,
) {
    let (hyper_io, bridge_io) = tokio::io::duplex(protocol::ADAPTER_BUFFER_BYTES);
    let (ready_tx, ready_rx) = oneshot::channel();
    let task = tokio::spawn(async move {
        let (sink, stream) = socket.split();
        bridge_axum(bridge_io, sink, stream, ready_tx).await
    });
    (hyper_io, task, ready_rx)
}

fn device_bridge(socket: DeviceSocket) -> (DuplexStream, JoinHandle<io::Result<()>>) {
    let (hyper_io, bridge_io) = tokio::io::duplex(protocol::ADAPTER_BUFFER_BYTES);
    let task = tokio::spawn(async move {
        let (sink, stream) = socket.split();
        bridge_tungstenite(bridge_io, sink, stream).await
    });
    (hyper_io, task)
}

async fn bridge_axum(
    io: DuplexStream,
    mut sink: futures_util::stream::SplitSink<WebSocket, AxumMessage>,
    mut stream: futures_util::stream::SplitStream<WebSocket>,
    ready: oneshot::Sender<()>,
) -> io::Result<()> {
    let (mut reader, mut writer) = tokio::io::split(io);
    let protocol_error = {
        let inbound = async {
            let mut ready = Some(ready);
            while let Some(message) = stream.next().await {
                match message.map_err(io::Error::other)? {
                    AxumMessage::Binary(bytes)
                        if bytes.len() <= protocol::MAX_WEBSOCKET_MESSAGE_BYTES =>
                    {
                        if let Some(ready) = ready.take() {
                            let _ = ready.send(());
                        }
                        writer.write_all(&bytes).await?
                    }
                    AxumMessage::Ping(_) | AxumMessage::Pong(_) => {}
                    AxumMessage::Close(_) => return Ok::<bool, io::Error>(false),
                    _ => return Ok::<bool, io::Error>(true),
                }
            }
            Ok(false)
        };
        let outbound = async {
            let mut bytes = vec![0; protocol::MAX_WEBSOCKET_MESSAGE_BYTES];
            loop {
                let count = reader.read(&mut bytes).await?;
                if count == 0 {
                    return Ok(());
                }
                sink.send(AxumMessage::Binary(Bytes::copy_from_slice(&bytes[..count])))
                    .await
                    .map_err(io::Error::other)?;
            }
        };
        tokio::select! {
            result = inbound => result?,
            result = outbound => return result,
        }
    };
    if protocol_error {
        sink.send(AxumMessage::Close(Some(AxumCloseFrame {
            code: 1002,
            reason: "protocol error".into(),
        })))
        .await
        .map_err(io::Error::other)?;
    }
    Ok(())
}

async fn bridge_tungstenite(
    io: DuplexStream,
    mut sink: futures_util::stream::SplitSink<DeviceSocket, TungsteniteMessage>,
    mut stream: futures_util::stream::SplitStream<DeviceSocket>,
) -> io::Result<()> {
    let (mut reader, mut writer) = tokio::io::split(io);
    let protocol_error = {
        let inbound = async {
            while let Some(message) = stream.next().await {
                match message
                    .inspect_err(|error| log_websocket_error("read", error))
                    .map_err(io::Error::other)?
                {
                    TungsteniteMessage::Binary(bytes)
                        if bytes.len() <= protocol::MAX_WEBSOCKET_MESSAGE_BYTES =>
                    {
                        writer.write_all(&bytes).await?
                    }
                    TungsteniteMessage::Ping(_) | TungsteniteMessage::Pong(_) => {}
                    TungsteniteMessage::Close(frame) => {
                        tracing::info!(
                            close_code = frame.as_ref().map(|frame| u16::from(frame.code)),
                            close_reason = frame.as_ref().map(|frame| close_reason(&frame.reason)),
                            "edge closed device WebSocket"
                        );
                        return Ok::<bool, io::Error>(false);
                    }
                    _ => return Ok::<bool, io::Error>(true),
                }
            }
            tracing::info!("device WebSocket stream ended");
            Ok(false)
        };
        let outbound = async {
            let mut bytes = vec![0; protocol::MAX_WEBSOCKET_MESSAGE_BYTES];
            loop {
                let count = reader.read(&mut bytes).await?;
                if count == 0 {
                    return Ok(());
                }
                sink.send(TungsteniteMessage::Binary(Bytes::copy_from_slice(
                    &bytes[..count],
                )))
                .await
                .inspect_err(|error| log_websocket_error("write", error))
                .map_err(io::Error::other)?;
            }
        };
        tokio::select! {
            result = inbound => result?,
            result = outbound => return result,
        }
    };
    if protocol_error {
        tracing::warn!("device received invalid tunnel WebSocket message");
        sink.send(TungsteniteMessage::Close(Some(TungsteniteCloseFrame {
            code: CloseCode::Protocol,
            reason: "protocol error".into(),
        })))
        .await
        .inspect_err(|error| log_websocket_error("write", error))
        .map_err(io::Error::other)?;
    }
    Ok(())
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
