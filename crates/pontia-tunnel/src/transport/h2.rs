use std::{
    convert::Infallible,
    error::Error as StdError,
    io,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use axum::{
    body::Body,
    extract::ws::{CloseFrame as AxumCloseFrame, Message as AxumMessage, WebSocket},
    http::{Request, Response, StatusCode, Uri},
};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use http_body::{Body as HttpBody, Frame};
use hyper::{body::Incoming, client::conn::http2::SendRequest, service::service_fn};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, DuplexStream},
    sync::{Mutex, OwnedSemaphorePermit, oneshot, watch},
    time::timeout,
};
use tokio_tungstenite::tungstenite::{
    Message as TungsteniteMessage,
    protocol::frame::{CloseFrame as TungsteniteCloseFrame, coding::CloseCode},
};

use crate::protocol::{self, HeaderDirection, TunnelRoute};

use super::{
    DRAIN_TIMEOUT, DeviceRequestHandler, DeviceSocket, HANDSHAKE_TIMEOUT, KEEP_ALIVE_INTERVAL,
    KEEP_ALIVE_TIMEOUT, REQUEST_BODY_IDLE_TIMEOUT, TunnelError, TunnelRuntime, close_reason,
    invalid_response, log_websocket_error, wait_for_shutdown,
};

const ADAPTER_BUFFER_BYTES: usize = 64 * 1024;
const STREAM_WINDOW_BYTES: u32 = 1024 * 1024;
const CONNECTION_WINDOW_BYTES: u32 = 16 * 1024 * 1024;
const MAX_FRAME_BYTES: u32 = 16 * 1024;
const MAX_HEADER_LIST_BYTES: u32 = 32 * 1024;

fn webhook_headers_fit(headers: &axum::http::HeaderMap) -> bool {
    let mut bytes = 0;
    headers.len() <= 64
        && headers.iter().all(|(name, value)| {
            bytes += name.as_str().len() + value.len() + 32;
            value.len() <= 8192 && bytes <= MAX_HEADER_LIST_BYTES as usize
        })
}

#[derive(Clone)]
pub(super) struct Client(Arc<Mutex<SendRequest<Body>>>);

impl Client {
    pub(super) async fn send(
        &self,
        request: Request<Body>,
        route: TunnelRoute,
        permit: Arc<OwnedSemaphorePermit>,
        head_timeout: Duration,
        unavailable: &AtomicBool,
    ) -> Result<Response<Body>, TunnelError> {
        let (parts, body) = request.into_parts();
        if matches!(route, TunnelRoute::Webhook { .. }) && !webhook_headers_fit(&parts.headers) {
            return Err(TunnelError::InvalidRequest);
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
            let mut sender = self.0.lock().await;
            sender
                .ready()
                .await
                .map_err(|_| connection_error(&invalid_body, unavailable))?;
            sender.send_request(request)
        };
        let head_deadline = async {
            if route == TunnelRoute::E2e && finished.await.is_err() {
                std::future::pending::<()>().await;
            }
            tokio::time::sleep(head_timeout).await;
        };
        let response = tokio::select! {
            result = response => result.map_err(|_| connection_error(&invalid_body,unavailable))?,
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
}

fn connection_error(invalid_body: &AtomicBool, unavailable: &AtomicBool) -> TunnelError {
    if invalid_body.load(Ordering::Acquire) {
        TunnelError::InvalidRequest
    } else if unavailable.load(Ordering::Acquire) {
        TunnelError::Unavailable
    } else {
        TunnelError::Failure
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

pub(super) async fn connect_edge(
    socket: WebSocket,
    mut shutdown: watch::Receiver<Option<u16>>,
) -> Result<(Client, TunnelRuntime), TunnelError> {
    let (io, bridge_io) = tokio::io::duplex(ADAPTER_BUFFER_BYTES);
    let (ready, peer_ready) = oneshot::channel();

    let mut builder = hyper::client::conn::http2::Builder::new(TokioExecutor::new());
    configure_client(&mut builder);
    let (mut sender, connection) = timeout(HANDSHAKE_TIMEOUT, builder.handshake(TokioIo::new(io)))
        .await
        .map_err(|_| TunnelError::Timeout)?
        .map_err(|_| TunnelError::Failure)?;
    let driver = tokio::spawn(async move {
        let (mut sink, stream) = socket.split();
        tokio::select! {
            _ = shutdown.changed() => {},
            result = connection => result.map_err(|_| TunnelError::Failure)?,
            result = bridge_axum(bridge_io, &mut sink, stream, ready) => result.map_err(|_| TunnelError::Failure)?,
        }
        let _ = timeout(
            DRAIN_TIMEOUT,
            sink.send(AxumMessage::Close(Some(AxumCloseFrame {
                code: 1001,
                reason: "going away".into(),
            }))),
        )
        .await;
        Ok(())
    });
    let runtime = TunnelRuntime { driver };
    timeout(HANDSHAKE_TIMEOUT, async {
        peer_ready.await.map_err(|_| TunnelError::Failure)?;
        sender.ready().await.map_err(|_| TunnelError::Failure)
    })
    .await
    .map_err(|_| TunnelError::Timeout)??;
    Ok((Client(Arc::new(Mutex::new(sender))), runtime))
}

pub(super) async fn serve_device(
    socket: DeviceSocket,
    handler: DeviceRequestHandler,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), TunnelError> {
    let (io, bridge_io) = tokio::io::duplex(ADAPTER_BUFFER_BYTES);
    let (sink, stream) = socket.split();
    let bridge = bridge_tungstenite(bridge_io, sink, stream);
    let service = service_fn(move |request| {
        let handler = handler.clone();
        async move { Ok::<_, Infallible>(handle_device_request(handler, request).await) }
    });
    let mut builder = hyper::server::conn::http2::Builder::new(TokioExecutor::new());
    configure_server(&mut builder);
    let connection = builder.serve_connection(TokioIo::new(io), service);
    tokio::pin!(connection);
    let driver = async {
        tokio::select! {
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
        }
    };
    tokio::select! {
        result = driver => result,
        result = bridge => result.map_err(|_| TunnelError::Failure),
    }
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
    if matches!(route, TunnelRoute::Webhook { .. }) && !webhook_headers_fit(&parts.headers) {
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

fn configure_client(builder: &mut hyper::client::conn::http2::Builder<TokioExecutor>) {
    builder
        .timer(TokioTimer::new())
        .initial_stream_window_size(STREAM_WINDOW_BYTES)
        .initial_connection_window_size(CONNECTION_WINDOW_BYTES)
        .max_frame_size(MAX_FRAME_BYTES)
        .max_header_list_size(MAX_HEADER_LIST_BYTES)
        .max_send_buf_size(protocol::MAX_WRITER_BUFFER_BYTES)
        .keep_alive_interval(Some(KEEP_ALIVE_INTERVAL))
        .keep_alive_timeout(KEEP_ALIVE_TIMEOUT)
        .keep_alive_while_idle(true);
}

fn configure_server(builder: &mut hyper::server::conn::http2::Builder<TokioExecutor>) {
    builder
        .timer(TokioTimer::new())
        .initial_stream_window_size(STREAM_WINDOW_BYTES)
        .initial_connection_window_size(CONNECTION_WINDOW_BYTES)
        .max_frame_size(MAX_FRAME_BYTES)
        .max_header_list_size(MAX_HEADER_LIST_BYTES)
        .max_concurrent_streams(protocol::MAX_CONCURRENT_STREAMS as u32)
        .max_send_buf_size(protocol::MAX_WRITER_BUFFER_BYTES)
        .keep_alive_interval(Some(KEEP_ALIVE_INTERVAL))
        .keep_alive_timeout(KEEP_ALIVE_TIMEOUT);
}

async fn bridge_axum(
    io: DuplexStream,
    sink: &mut futures_util::stream::SplitSink<WebSocket, AxumMessage>,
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
                        if bytes.len() <= protocol::H2_MAX_WEBSOCKET_MESSAGE_BYTES =>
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
            let mut bytes = vec![0; protocol::H2_MAX_WEBSOCKET_MESSAGE_BYTES];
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
                        if bytes.len() <= protocol::H2_MAX_WEBSOCKET_MESSAGE_BYTES =>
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
            let mut bytes = vec![0; protocol::H2_MAX_WEBSOCKET_MESSAGE_BYTES];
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
