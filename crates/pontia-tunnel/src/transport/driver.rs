use super::{
    Call, DRAIN_TIMEOUT, DeviceRequestHandler, DeviceSocket, HANDSHAKE_TIMEOUT,
    KEEP_ALIVE_INTERVAL, KEEP_ALIVE_TIMEOUT, TunnelError, WebSocketError, close_reason,
    flow::Channel, frame::*, log_websocket_error, protocol,
};
use axum::extract::ws::{CloseFrame, Message};
use bytes::Bytes;
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use std::{
    collections::{HashMap, VecDeque},
    future::{Future, poll_fn, ready},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
};
use tokio::{
    sync::mpsc,
    time::{Instant, sleep_until, timeout},
};
use tokio_tungstenite::tungstenite::{Message as Ws, protocol::CloseFrame as WsClose};

pub fn device_socket(
    socket: DeviceSocket,
) -> impl Stream<Item = Result<Message, WebSocketError>> + Sink<Message, Error = WebSocketError> + Unpin
{
    socket
        .with(|m| {
            ready(Ok(match m {
                Message::Binary(b) => Ws::Binary(b),
                Message::Ping(b) => Ws::Ping(b),
                Message::Pong(b) => Ws::Pong(b),
                Message::Close(f) => Ws::Close(f.map(|f| WsClose {
                    code: f.code.into(),
                    reason: f.reason.as_str().into(),
                })),
                Message::Text(_) => unreachable!(),
            }))
        })
        .map(|r| {
            r.inspect_err(|e| log_websocket_error("read", e))
                .map(|m| match m {
                    Ws::Binary(b) => Message::Binary(b),
                    Ws::Ping(b) => Message::Ping(b),
                    Ws::Pong(b) => Message::Pong(b),
                    Ws::Close(f) => {
                        tracing::info!(
                            close_code = f.as_ref().map(|f| u16::from(f.code)),
                            close_reason = f.as_ref().map(|f| close_reason(&f.reason)),
                            "edge closed device WebSocket"
                        );
                        Message::Close(None)
                    }
                    _ => Message::Text("".into()),
                })
        })
}

fn close(code: u16) -> Message {
    Message::Close(Some(CloseFrame {
        code,
        reason: "".into(),
    }))
}

pub async fn handshake<E>(
    socket: &mut (impl Stream<Item = Result<Message, E>> + Sink<Message> + Unpin),
    device: bool,
) -> Result<Limits, TunnelError> {
    timeout(HANDSHAKE_TIMEOUT, async {
        let hello = Message::Binary(Limits::hello(device).encode());
        if device {
            socket
                .send(hello.clone())
                .await
                .map_err(|_| TunnelError::Failure)?;
        }
        loop {
            match socket.next().await {
                Some(Ok(Message::Ping(p))) => socket
                    .send(Message::Pong(p))
                    .await
                    .map_err(|_| TunnelError::Failure)?,
                Some(Ok(Message::Pong(_))) => {}
                Some(Ok(Message::Binary(b)))
                    if b.len() <= protocol::MAX_WEBSOCKET_MESSAGE_BYTES =>
                {
                    if let Some(limits) = Frame::decode(b)
                        .ok()
                        .and_then(|f| Limits::parse(f, !device))
                    {
                        if !device {
                            socket.send(hello).await.map_err(|_| TunnelError::Failure)?;
                        }
                        return Ok(limits);
                    }
                    let _ = socket.send(close(1002)).await;
                    return Err(TunnelError::Failure);
                }
                Some(Ok(Message::Close(_))) | None => return Err(TunnelError::Failure),
                other => {
                    let code = if matches!(other, Some(Ok(Message::Text(_)))) {
                        1002
                    } else {
                        1009
                    };
                    let _ = socket.send(close(code)).await;
                    return Err(TunnelError::Failure);
                }
            }
        }
    })
    .await
    .map_err(|_| TunnelError::Timeout)?
}

pub struct Session {
    limits: Limits,
    handler: Option<DeviceRequestHandler>,
    calls: Option<mpsc::Receiver<Call>>,
    unavailable: Arc<AtomicBool>,
    streams: HashMap<u32, Channel>,
    order: VecDeque<u32>,
    priority: VecDeque<Message>,
    next: u32,
    drain: Option<Instant>,
    last_activity: Instant,
    probe: Option<(Bytes, Instant)>,
}

impl Session {
    pub fn edge(limits: Limits, calls: mpsc::Receiver<Call>, unavailable: Arc<AtomicBool>) -> Self {
        Self::new(limits, None, Some(calls), unavailable)
    }

    pub fn device(limits: Limits, handler: DeviceRequestHandler) -> Self {
        Self::new(
            limits,
            Some(handler),
            None,
            Arc::new(AtomicBool::new(false)),
        )
    }

    fn new(
        limits: Limits,
        handler: Option<DeviceRequestHandler>,
        calls: Option<mpsc::Receiver<Call>>,
        unavailable: Arc<AtomicBool>,
    ) -> Self {
        Self {
            limits,
            handler,
            calls,
            unavailable,
            streams: HashMap::new(),
            order: VecDeque::new(),
            priority: VecDeque::new(),
            next: 0,
            drain: None,
            last_activity: Instant::now(),
            probe: None,
        }
    }

    fn enqueue(&mut self, f: Frame) {
        self.priority.push_back(Message::Binary(f.encode()))
    }

    fn remove(&mut self, id: u32) -> Option<Channel> {
        let channel = self.streams.remove(&id)?;
        self.order.retain(|&i| i != id);
        Some(channel)
    }

    fn reset(&mut self, id: u32, reason: u16) {
        if let Some(mut stream) = self.remove(id) {
            stream.fail(reason)
        }
        self.enqueue(Frame::new(RESET, id, reason));
    }

    fn draining(&mut self) {
        if self.drain.is_none() {
            self.unavailable.store(true, Ordering::Release);
            self.calls = None;
            self.drain = Some(Instant::now() + DRAIN_TIMEOUT);
        }
    }

    fn input(&mut self, b: Bytes) -> Result<(), u16> {
        if b.len() > protocol::MAX_WEBSOCKET_MESSAGE_BYTES {
            return Err(1009);
        }
        let f = match Frame::decode(b) {
            Ok(f) => f,
            Err(0) => return Err(1002),
            Err(id) => {
                self.reset(id, PROTOCOL);
                return Ok(());
            }
        };
        let id = f.id;
        match f.kind {
            HELLO => return Err(1002),
            GO_AWAY => self.draining(),
            PING => {
                if !f.flag {
                    self.enqueue(Frame { flag: true, ..f })
                } else if self
                    .probe
                    .as_ref()
                    .is_some_and(|(nonce, _)| nonce == &f.payload)
                {
                    self.probe = None
                }
            }
            OPEN => {
                if self.streams.contains_key(&id) || self.handler.is_none() {
                    self.reset(id, PROTOCOL)
                } else if self.drain.is_some() {
                    self.reset(id, SHUTDOWN)
                } else if self.streams.len() >= protocol::MAX_CONCURRENT_STREAMS {
                    self.reset(id, OVERLOADED)
                } else {
                    match Channel::device(f, self.handler.clone().unwrap()) {
                        Ok(stream) => {
                            self.streams.insert(id, stream);
                            self.order.push_back(id);
                        }
                        Err(reason) => self.reset(id, reason),
                    }
                }
            }
            RESET => {
                if let Some(mut stream) = self.remove(id) {
                    stream.fail(f.aux)
                }
            }
            _ => {
                if let Some(stream) = self.streams.get_mut(&id) {
                    if let Err(reason) = stream.receive(f) {
                        self.reset(id, reason)
                    } else if stream.closed() {
                        self.remove(id);
                    }
                } else if f.kind == RESPONSE && !f.flag {
                    self.reset(id, CANCEL)
                }
            }
        }
        Ok(())
    }

    fn open(&mut self, mut call: Call) {
        if call.reply.is_closed() {
            return;
        }
        if self.streams.len() >= self.limits.streams {
            let _ = call.reply.send(Err(TunnelError::Overloaded));
            return;
        }
        if call.head.payload.len() > self.limits.payload {
            let _ = call.reply.send(Err(TunnelError::InvalidRequest));
            return;
        }
        loop {
            self.next = self.next.wrapping_add(1);
            if self.next != 0 && !self.streams.contains_key(&self.next) {
                break;
            }
        }
        let id = self.next;
        call.head.id = id;
        let (stream, head) = Channel::edge(call, self.limits.credit);
        self.streams.insert(id, stream);
        self.order.push_back(id);
        self.enqueue(head);
        if self.probe.is_none() && self.last_activity.elapsed() >= KEEP_ALIVE_INTERVAL {
            let nonce = Bytes::copy_from_slice(&u64::from(id).to_be_bytes());
            self.probe = Some((nonce.clone(), Instant::now() + HANDSHAKE_TIMEOUT));
            self.enqueue(Frame {
                payload: nonce,
                ..Frame::new(PING, 0, 0)
            });
        }
    }

    fn output(&mut self, cx: &mut Context<'_>) -> Poll<Message> {
        if let Some(m) = self.priority.pop_front() {
            return Poll::Ready(m);
        }
        // Control traffic must not move the round-robin data cursor.
        for (&id, stream) in &mut self.streams {
            match stream.control(id, cx) {
                Ok(None) => continue,
                Ok(Some(f)) if f.payload.len() <= self.limits.payload => {
                    if stream.closed() {
                        self.remove(id);
                    }
                    return Poll::Ready(Message::Binary(f.encode()));
                }
                Ok(Some(_)) => self.reset(id, PROTOCOL),
                Err(reason) => self.reset(id, reason),
            }
            return Poll::Ready(self.priority.pop_front().unwrap());
        }
        if let Some(calls) = &mut self.calls
            && let Poll::Ready(Some(call)) = calls.poll_recv(cx)
        {
            self.open(call);
            if let Some(m) = self.priority.pop_front() {
                return Poll::Ready(m);
            }
            cx.waker().wake_by_ref();
        }
        for _ in 0..self.order.len() {
            let id = self.order.pop_front().unwrap();
            self.order.push_back(id);
            let stream = self.streams.get_mut(&id).unwrap();
            match stream.data(id, self.limits.payload, cx) {
                Ok(None) => continue,
                Err(reason) => {
                    self.reset(id, reason);
                    return Poll::Ready(self.priority.pop_front().unwrap());
                }
                Ok(Some(f)) => {
                    if stream.closed() {
                        self.remove(id);
                    }
                    return Poll::Ready(Message::Binary(f.encode()));
                }
            }
        }
        Poll::Pending
    }

    pub async fn run<E>(
        mut self,
        socket: impl Stream<Item = Result<Message, E>> + Sink<Message> + Unpin,
        stop: impl Future<Output = u16>,
    ) -> Result<(), TunnelError> {
        let (mut sink, mut source) = socket.split();
        tokio::pin!(stop);
        let mut ping_at = Instant::now() + KEEP_ALIVE_INTERVAL;
        let mut waiting = None;
        let mut sequence = 0u64;
        loop {
            let deadline = self
                .drain
                .into_iter()
                .chain(self.probe.as_ref().map(|(_, d)| *d))
                .fold(ping_at, Instant::min);
            tokio::select! {
                reason = &mut stop, if self.drain.is_none() => {
                    self.draining();
                    self.enqueue(Frame::new(GO_AWAY, 0, reason));
                }
                _ = sleep_until(deadline) => {
                    let now = Instant::now();
                    if self.drain.is_some_and(|d| now >= d) {
                        return Err(TunnelError::Timeout);
                    }
                    if self.probe.as_ref().is_some_and(|(_, d)| now >= *d) {
                        return Err(TunnelError::Unavailable);
                    }
                    if waiting.is_some() {
                        tracing::warn!(keep_alive_timeout_secs = KEEP_ALIVE_TIMEOUT.as_secs(),
                            "device tunnel keep-alive timed out");
                        return Err(TunnelError::Timeout);
                    }
                    sequence += 1;
                    let nonce = Bytes::copy_from_slice(&sequence.to_be_bytes());
                    self.priority.push_back(Message::Ping(nonce.clone()));
                    waiting = Some(nonce);
                    ping_at = now + KEEP_ALIVE_TIMEOUT;
                }
                input = source.next(), if self.priority.len() < 256 => {
                    let code = match input {
                        Some(Ok(Message::Close(_))) | None => return Ok(()),
                        Some(Ok(Message::Pong(n))) if waiting.as_ref() != Some(&n) => continue,
                        Some(Ok(Message::Pong(_))) => None,
                        Some(Ok(Message::Ping(p))) => {
                            self.priority.push_back(Message::Pong(p));
                            None
                        }
                        Some(Ok(Message::Binary(b))) => {
                            self.last_activity = Instant::now();
                            self.input(b).err()
                        }
                        Some(Ok(Message::Text(_))) => Some(1002),
                        Some(Err(_)) => Some(1009),
                    };
                    if let Some(code) = code {
                        let _ = timeout(KEEP_ALIVE_TIMEOUT, sink.send(close(code))).await;
                        return Err(TunnelError::Failure);
                    }
                    if waiting.take().is_some() {
                        ping_at = Instant::now() + KEEP_ALIVE_INTERVAL;
                    }
                }
                // Flush concurrently with reads so two full TCP send buffers cannot deadlock.
                message = async {
                    sink.flush().await.map_err(|_| TunnelError::Failure)?;
                    if self.drain.is_some() && self.streams.is_empty() && self.priority.is_empty() {
                        return Ok(None);
                    }
                    Ok::<_, TunnelError>(Some(poll_fn(|cx| self.output(cx)).await))
                } => {
                    let Some(message) = message? else {
                        let _ = timeout(DRAIN_TIMEOUT, sink.close()).await;
                        return Ok(());
                    };
                    sink.feed(message).await.map_err(|_| TunnelError::Failure)?;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::TunnelRoute;
    use axum::http::{HeaderMap, Method};
    use futures_util::task::noop_waker_ref;

    fn device() -> Session {
        Session::device(
            Limits::parse(Limits::hello(false), false).unwrap(),
            DeviceRequestHandler::new(|req| async move {
                let _held = req;
                std::future::pending().await
            }),
        )
    }

    fn open_request(id: u32) -> Frame {
        open(
            id,
            TunnelRoute::E2e,
            &Method::POST,
            &"/e2e/v1/requests".parse().unwrap(),
            &HeaderMap::new(),
        )
        .unwrap()
    }

    fn next(session: &mut Session) -> Frame {
        let Poll::Ready(Message::Binary(bytes)) =
            session.output(&mut Context::from_waker(noop_waker_ref()))
        else {
            panic!("expected a mux frame")
        };
        Frame::decode(bytes).unwrap()
    }
    #[tokio::test]
    async fn overrun_and_late_frames_do_not_affect_other_streams() {
        let mut s = device();
        for id in [999, 1] {
            s.input(open_request(id).encode()).unwrap();
        }
        for _ in 0..4 {
            s.input(
                Frame {
                    payload: Bytes::from(vec![0; 65536]),
                    ..Frame::new(DATA, 1, 0)
                }
                .encode(),
            )
            .unwrap();
        }
        let data = Frame {
            payload: Bytes::from_static(b"x"),
            ..Frame::new(DATA, 1, 0)
        }
        .encode();
        s.input(data.clone()).unwrap();
        assert_eq!(next(&mut s), Frame::new(RESET, 1, FLOW));
        for b in [
            data,
            Frame::new(END, 1, 0).encode(),
            Frame::new(RESET, 1, CANCEL).encode(),
            Frame {
                payload: Bytes::from_static(&[0, 0, 0, 1]),
                ..Frame::new(CREDIT, 1, 0)
            }
            .encode(),
        ] {
            s.input(b).unwrap();
        }
        assert!(s.priority.is_empty());
        assert!(s.streams.contains_key(&999));
        s.input(open_request(999).encode()).unwrap();
        assert_eq!(next(&mut s), Frame::new(RESET, 999, PROTOCOL));
        assert!(s.streams.is_empty());
    }

    #[tokio::test]
    async fn invalid_grants_and_late_responses_reset_only_the_stream() {
        let mut s = device();
        for grant in [0u32, MAX_WINDOW as u32, u32::MAX] {
            s.input(open_request(1).encode()).unwrap();
            s.input(
                Frame {
                    payload: Bytes::copy_from_slice(&grant.to_be_bytes()),
                    ..Frame::new(CREDIT, 1, 0)
                }
                .encode(),
            )
            .unwrap();
            assert_eq!(next(&mut s), Frame::new(RESET, 1, FLOW));
        }
        s.input(
            response(7, 200, &HeaderMap::new(), TunnelRoute::E2e)
                .unwrap()
                .encode(),
        )
        .unwrap();
        assert_eq!(next(&mut s), Frame::new(RESET, 7, CANCEL));
    }

    async fn e2e_response(body: axum::body::Body, credit: usize) -> Session {
        let mut s = device();
        let body = std::sync::Mutex::new(Some(body));
        s.handler = Some(DeviceRequestHandler::new(move |_| {
            let body = body.lock().unwrap().take().unwrap();
            async move { axum::http::Response::new(body) }
        }));
        let mut request = open_request(1);
        request.flag = true;
        let mut payload = request.payload.to_vec();
        payload[..4].copy_from_slice(&(credit as u32).to_be_bytes());
        request.payload = payload.into();
        s.input(request.encode()).unwrap();
        tokio::task::yield_now().await;
        let head = next(&mut s);
        assert_eq!(head.kind, RESPONSE);
        assert!(!head.flag);
        s
    }

    #[tokio::test]
    async fn ready_e2e_records_use_one_data_frame_after_response() {
        let records = ["head", "content", "bhttp-end", "final"];
        let body = axum::body::Body::from_stream(futures_util::stream::iter(
            records.map(Ok::<_, std::io::Error>),
        ));
        let mut s = e2e_response(body, RESPONSE_WINDOW).await;
        let data = next(&mut s);
        assert_eq!(data.kind, DATA);
        assert_eq!(data.payload, records.concat());
        assert!(data.flag);
        assert!(s.streams.is_empty());
    }

    #[tokio::test]
    async fn e2e_data_respects_credit_and_negotiated_payload() {
        let records = [vec![1; 100], vec![2; 40000], vec![3; 20]];
        let expected = records.concat();
        let body = axum::body::Body::from_stream(futures_util::stream::iter(
            records.map(Ok::<_, std::io::Error>),
        ));
        let mut s = e2e_response(body, 200).await;
        s.limits.payload = 16384;
        let first = next(&mut s);
        assert_eq!(first.payload.len(), 200);
        assert!(!first.flag);
        assert!(
            s.output(&mut Context::from_waker(noop_waker_ref()))
                .is_pending()
        );
        s.input(
            Frame {
                payload: Bytes::from(50000u32.to_be_bytes().to_vec()),
                ..Frame::new(CREDIT, 1, 0)
            }
            .encode(),
        )
        .unwrap();
        let mut received = first.payload.to_vec();
        while !s.streams.is_empty() {
            let frame = next(&mut s);
            assert_eq!(frame.kind, DATA);
            assert!(frame.payload.len() <= s.limits.payload);
            received.extend_from_slice(&frame.payload);
            assert_eq!(frame.flag, received.len() == expected.len());
        }
        assert_eq!(received, expected);
    }

    #[tokio::test]
    async fn pending_e2e_stream_flushes_ready_events_immediately() {
        use futures_util::StreamExt;
        let stream = futures_util::stream::iter(["head", "event"].map(Ok::<_, std::io::Error>))
            .chain(futures_util::stream::pending());
        let mut s = e2e_response(axum::body::Body::from_stream(stream), RESPONSE_WINDOW).await;
        let frame = next(&mut s);
        assert_eq!(frame.kind, DATA);
        assert_eq!(frame.payload, "headevent");
        assert!(!frame.flag);
        assert!(
            s.output(&mut Context::from_waker(noop_waker_ref()))
                .is_pending()
        );
    }

    #[tokio::test]
    async fn controls_precede_round_robin_data() {
        let mut s = device();
        s.handler = Some(DeviceRequestHandler::new(|_| async {
            axum::http::Response::new(axum::body::Body::from(vec![7; 4 * 65536]))
        }));
        for id in [1, 2] {
            s.input(
                Frame {
                    flag: true,
                    ..open_request(id)
                }
                .encode(),
            )
            .unwrap();
        }
        tokio::task::yield_now().await;
        for _ in 0..2 {
            assert_eq!(next(&mut s).kind, RESPONSE);
        }
        let ping = Frame {
            payload: Bytes::from_static(b"12345678"),
            ..Frame::new(PING, 0, 0)
        };
        s.input(ping.encode()).unwrap();
        let pong = next(&mut s);
        assert!(pong.flag && pong.kind == PING && pong.payload == "12345678");
        for _ in 0..4 {
            let a = next(&mut s);
            let b = next(&mut s);
            assert_eq!((a.kind, b.kind), (DATA, DATA));
            assert_ne!(a.id, b.id);
        }
        assert!(s.streams.is_empty());
    }

    #[tokio::test]
    async fn idle_edge_opens_without_waiting_for_probe_and_rejects_bad_response_order() {
        use tokio::sync::{Semaphore, oneshot};
        let (calls, rx) = mpsc::channel(1);
        let mut s = Session::edge(
            Limits::parse(Limits::hello(true), true).unwrap(),
            rx,
            Arc::new(AtomicBool::new(false)),
        );
        s.last_activity -= KEEP_ALIVE_INTERVAL;
        let pool = Arc::new(Semaphore::new(2));
        for id in 1..=2 {
            let (reply, mut response_rx) = oneshot::channel();
            let (done, _) = oneshot::channel();
            calls
                .send(Call {
                    head: open_request(0),
                    route: TunnelRoute::E2e,
                    body: axum::body::Body::from(vec![1; 65557]),
                    permit: Arc::new(pool.clone().try_acquire_owned().unwrap()),
                    done,
                    reply,
                })
                .await
                .unwrap();
            assert_eq!(next(&mut s).kind, OPEN);
            if id == 1 {
                let ping = next(&mut s);
                assert_eq!(ping.kind, PING);
                assert!(s.probe.is_some());
                let data = next(&mut s);
                assert_eq!((data.kind, data.payload.len()), (DATA, 65557));
                // Simulate the driver receiving a binary message after the idle period.
                s.last_activity = Instant::now();
                s.input(Frame { flag: true, ..ping }.encode()).unwrap();
                assert!(s.probe.is_none());
                s.input(Frame::new(END, id, 0).encode()).unwrap();
                assert!(matches!(
                    response_rx.try_recv(),
                    Ok(Err(TunnelError::Failure))
                ));
            } else {
                let head = response(id, 200, &HeaderMap::new(), TunnelRoute::E2e)
                    .unwrap()
                    .encode();
                s.input(head.clone()).unwrap();
                s.input(head).unwrap();
            }
            assert_eq!(next(&mut s), Frame::new(RESET, id, PROTOCOL));
        }
    }
}
