use super::{
    Call, DeviceRequestHandler, HeaderDirection, REQUEST_BODY_IDLE_TIMEOUT, TunnelError,
    TunnelRoute, frame::*, protocol,
};
use axum::{
    body::Body,
    http::{Request, Response},
};
use bytes::{Buf, Bytes, BytesMut};
use futures_util::Stream;
use http_body::Body as HttpBody;
use std::future::Future;
use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};
use tokio::{
    sync::{OwnedSemaphorePermit, mpsc, oneshot},
    time::Sleep,
};

// Only the driver mutates the credit counters. The channel is bounded in bytes
// by receive credit, so dispatch never waits for a slow HTTP consumer.
struct Incoming {
    data: mpsc::UnboundedReceiver<Option<Bytes>>,
    ended: bool,
    consumed: usize,
    threshold: usize,
    grants: mpsc::UnboundedSender<usize>,
    permit: Option<Arc<OwnedSemaphorePermit>>,
}

impl Stream for Incoming {
    type Item = Result<Bytes, TunnelError>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if self.ended {
            return Poll::Ready(None);
        }
        match std::task::ready!(self.data.poll_recv(cx)) {
            Some(Some(bytes)) => {
                self.consumed += bytes.len();
                if self.consumed >= self.threshold {
                    let _ = self.grants.send(self.consumed);
                    self.consumed = 0;
                }
                Poll::Ready(Some(Ok(bytes)))
            }
            end => {
                self.ended = true;
                self.permit.take();
                Poll::Ready(end.is_none().then_some(Err(TunnelError::Failure)))
            }
        }
    }
}

pub struct Channel {
    route: TunnelRoute,
    device: bool,
    tx: usize,
    rx: usize,
    budget: usize,
    incoming: Option<mpsc::UnboundedSender<Option<Bytes>>>,
    grants: Option<mpsc::UnboundedReceiver<usize>>,
    outgoing: Option<Body>,
    chunk: Bytes,
    reply: Option<oneshot::Sender<Result<Response<Body>, TunnelError>>>,
    handler: Option<tokio::task::JoinHandle<Response<Body>>>,
    done: Option<oneshot::Sender<()>>,
    permit: Option<Arc<OwnedSemaphorePermit>>,
    idle: Option<Pin<Box<Sleep>>>,
}

impl Drop for Channel {
    fn drop(&mut self) {
        if let Some(task) = &self.handler {
            task.abort()
        }
    }
}

fn poll_chunk(body: &mut Body, cx: &mut Context<'_>) -> Poll<Option<Result<Bytes, u16>>> {
    Pin::new(body).poll_frame(cx).map(|frame| {
        frame.map(|frame| {
            frame
                .map_err(|_| INTERNAL)?
                .into_data()
                .map_err(|_| PROTOCOL)
        })
    })
}

impl Channel {
    fn new(route: TunnelRoute, tx: usize, rx: usize) -> Self {
        Self {
            route,
            device: false,
            tx,
            rx,
            budget: if matches!(route, TunnelRoute::Webhook { .. }) {
                protocol::MAX_WEBHOOK_BYTES
            } else {
                usize::MAX
            },
            incoming: None,
            grants: None,
            outgoing: None,
            chunk: Bytes::new(),
            reply: None,
            handler: None,
            done: None,
            permit: None,
            idle: None,
        }
    }

    pub fn edge(mut call: Call, credit: usize) -> (Self, Frame) {
        let mut s = Self::new(call.route, credit, RESPONSE_WINDOW);
        s.reply = Some(call.reply);
        s.permit = Some(call.permit);
        call.head.flag = call.body.is_end_stream();
        if call.head.flag {
            let _ = call.done.send(());
        } else {
            s.outgoing = Some(call.body);
            s.done = Some(call.done);
        }
        (s, call.head)
    }

    pub fn device(mut f: Frame, handler: DeviceRequestHandler) -> Result<Self, u16> {
        let credit = f.payload.get_u32() as usize;
        if credit > MAX_WINDOW {
            return Err(FLOW);
        }
        let head = request(f.aux, &mut f.payload).ok_or(PROTOCOL)?;
        let mut s = Self::new(head.route, credit, REQUEST_WINDOW);
        s.device = true;
        let mut req = Request::new(s.body(f.flag));
        *req.headers_mut() = head.headers;
        *req.uri_mut() = head.uri;
        *req.method_mut() = head.method;
        if !f.flag && !matches!(s.route, TunnelRoute::PreviewWs { .. }) {
            s.idle = Some(Box::pin(tokio::time::sleep(REQUEST_BODY_IDLE_TIMEOUT)));
        }
        s.handler = Some(tokio::spawn(async move { handler.handle(req).await }));
        Ok(s)
    }

    fn body(&mut self, empty: bool) -> Body {
        if empty {
            return Body::empty();
        }
        let (send, data) = mpsc::unbounded_channel();
        let (grants, recv) = mpsc::unbounded_channel();
        self.incoming = Some(send);
        self.grants = Some(recv);
        Body::from_stream(Incoming {
            data,
            ended: false,
            consumed: 0,
            threshold: (self.rx / 2).max(32768),
            grants,
            permit: self.permit.clone(),
        })
    }

    pub fn closed(&self) -> bool {
        self.reply.is_none()
            && self.handler.is_none()
            && self.incoming.is_none()
            && self.outgoing.is_none()
    }

    pub fn fail(&mut self, code: u16) {
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(Err(match code {
                OVERLOADED => TunnelError::Overloaded,
                TOO_LARGE => TunnelError::InvalidRequest,
                IDLE => TunnelError::Timeout,
                SHUTDOWN => TunnelError::Unavailable,
                _ => TunnelError::Failure,
            }));
        }
    }

    fn grant(&mut self, n: usize) -> Result<(), u16> {
        if n == 0 || n > MAX_WINDOW - self.tx {
            return Err(FLOW);
        }
        self.tx += n;
        Ok(())
    }

    pub fn receive(&mut self, mut f: Frame) -> Result<(), u16> {
        match f.kind {
            RESPONSE => {
                if self.reply.is_none() {
                    return Err(PROTOCOL);
                }
                let extra = f.payload.get_u32() as usize;
                if extra != 0 {
                    self.grant(extra)?
                }
                let headers = headers(&mut f.payload, self.route, HeaderDirection::Response)
                    .ok_or(PROTOCOL)?;
                let mut response = Response::new(self.body(f.flag));
                if self.outgoing.is_none() {
                    self.permit.take();
                }
                *response.headers_mut() = headers;
                *response.status_mut() = f.aux.try_into().map_err(|_| PROTOCOL)?;
                self.reply
                    .take()
                    .unwrap()
                    .send(Ok(response))
                    .map_err(|_| CANCEL)?;
            }
            DATA | END => {
                let sender = self.incoming.as_ref().ok_or(PROTOCOL)?;
                let n = f.payload.len();
                self.rx = self.rx.checked_sub(n).ok_or(FLOW)?;
                if self.device {
                    self.budget = self.budget.checked_sub(n).ok_or(TOO_LARGE)?;
                }
                if n > 0 {
                    if sender.send(Some(f.payload)).is_err() && !self.device {
                        return Err(CANCEL);
                    }
                    if let Some(timer) = &mut self.idle {
                        timer
                            .as_mut()
                            .reset(tokio::time::Instant::now() + REQUEST_BODY_IDLE_TIMEOUT)
                    }
                }
                if f.flag || f.kind == END {
                    let _ = sender.send(None);
                    self.incoming = None;
                    self.idle = None;
                    self.grants = None;
                }
            }
            CREDIT => self.grant(f.payload.get_u32() as usize)?,
            _ => return Err(PROTOCOL),
        }
        Ok(())
    }

    pub fn control(&mut self, id: u32, cx: &mut Context<'_>) -> Result<Option<Frame>, u16> {
        if self
            .reply
            .as_mut()
            .is_some_and(|r| r.poll_closed(cx).is_ready())
        {
            return Err(CANCEL);
        }
        if self
            .idle
            .as_mut()
            .is_some_and(|t| t.as_mut().poll(cx).is_ready())
        {
            return Err(IDLE);
        }
        if let Some(grants) = &mut self.grants {
            match grants.poll_recv(cx) {
                Poll::Ready(Some(n)) => {
                    self.rx += n;
                    return Ok(Some(Frame {
                        payload: Bytes::copy_from_slice(&(n as u32).to_be_bytes()),
                        ..Frame::new(CREDIT, id, 0)
                    }));
                }
                Poll::Ready(None) if !self.device => return Err(CANCEL),
                Poll::Ready(None) => self.grants = None,
                Poll::Pending => {}
            }
        }
        if let Some(task) = self.handler.as_mut()
            && let Poll::Ready(result) = Pin::new(task).poll(cx)
        {
            self.handler = None;
            let (parts, body) = result.map_err(|_| INTERNAL)?.into_parts();
            let h = protocol::tunnel_headers(&parts.headers, self.route, HeaderDirection::Response);
            let mut head = response(id, parts.status.as_u16(), &h, self.route).ok_or(PROTOCOL)?;
            head.flag = body.is_end_stream();
            if !head.flag {
                self.outgoing = Some(body)
            }
            return Ok(Some(head));
        }
        let Some(body) = &mut self.outgoing else {
            return Ok(None);
        };
        if self.tx == 0 {
            return Ok(None);
        }
        if self.chunk.is_empty() {
            match poll_chunk(body, cx) {
                Poll::Pending => return Ok(None),
                Poll::Ready(None) => {
                    self.finish();
                    return Ok(Some(Frame::new(END, id, 0)));
                }
                Poll::Ready(Some(frame)) => {
                    self.chunk = frame?;
                    if self.chunk.is_empty() {
                        cx.waker().wake_by_ref();
                        return Ok(None);
                    }
                    if !self.device {
                        self.budget = self.budget.checked_sub(self.chunk.len()).ok_or(TOO_LARGE)?;
                    }
                }
            }
        }
        Ok(None)
    }

    pub fn data(
        &mut self,
        id: u32,
        max: usize,
        cx: &mut Context<'_>,
    ) -> Result<Option<Frame>, u16> {
        if self.chunk.is_empty() || self.tx == 0 {
            return Ok(None);
        }
        let body = self.outgoing.as_mut().unwrap();
        let len = self.chunk.len();
        let size = if len <= 68 * 1024
            || matches!(self.route, TunnelRoute::PreviewWs { .. }) && len <= max
        {
            len
        } else {
            64 * 1024
        };
        let limit = max.min(self.tx);
        let mut payload = self.chunk.split_to(size.min(limit));
        let mut ended = body.is_end_stream();
        if self.device && matches!(self.route, TunnelRoute::E2e) && self.chunk.is_empty() {
            // Drain only ready records. A pending SSE producer must never delay this DATA.
            let mut combined = BytesMut::from(payload);
            while !ended && combined.len() < limit {
                match poll_chunk(body, cx) {
                    Poll::Pending => break,
                    Poll::Ready(None) => ended = true,
                    Poll::Ready(Some(chunk)) => {
                        self.chunk = chunk?;
                        if self.chunk.is_empty() {
                            break;
                        }
                        let n = self.chunk.len().min(limit - combined.len());
                        combined.extend_from_slice(&self.chunk.split_to(n));
                        ended = body.is_end_stream();
                    }
                }
            }
            payload = combined.freeze();
        }
        self.tx -= payload.len();
        let flag = self.chunk.is_empty() && ended;
        if flag {
            self.finish()
        }
        Ok(Some(Frame {
            flag,
            payload,
            ..Frame::new(DATA, id, 0)
        }))
    }

    fn finish(&mut self) {
        self.outgoing = None;
        if self.reply.is_none() {
            self.permit.take();
        }
        if let Some(done) = self.done.take() {
            let _ = done.send(());
        }
    }
}
