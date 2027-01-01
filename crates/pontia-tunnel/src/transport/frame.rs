use crate::protocol::{self, HeaderDirection, TunnelRoute};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Uri};
use bytes::{Buf, BufMut, Bytes, BytesMut};

pub const MAX_PAYLOAD: usize = protocol::MAX_WEBSOCKET_MESSAGE_BYTES - 8;
pub const REQUEST_WINDOW: usize = 256 * 1024;
pub const RESPONSE_WINDOW: usize = 512 * 1024;
pub const MAX_WINDOW: usize = 4 * 1024 * 1024;

pub const HELLO: u8 = 1;
pub const GO_AWAY: u8 = 2;
pub const PING: u8 = 3;
pub const OPEN: u8 = 0x10;
pub const RESPONSE: u8 = 0x11;
pub const DATA: u8 = 0x12;
pub const END: u8 = 0x13;
pub const RESET: u8 = 0x14;
pub const CREDIT: u8 = 0x15;

pub const CANCEL: u16 = 0;
pub const PROTOCOL: u16 = 1;
pub const FLOW: u16 = 2;
pub const OVERLOADED: u16 = 3;
pub const TOO_LARGE: u16 = 4;
pub const IDLE: u16 = 5;
pub const INTERNAL: u16 = 6;
pub const SHUTDOWN: u16 = 7;

#[derive(Debug, PartialEq)]
pub struct Frame {
    pub kind: u8,
    pub flag: bool,
    pub aux: u16,
    pub id: u32,
    pub payload: Bytes,
}

impl Frame {
    pub fn new(kind: u8, id: u32, aux: u16) -> Self {
        Self {
            kind,
            id,
            aux,
            flag: false,
            payload: Bytes::new(),
        }
    }

    pub fn encode(self) -> Bytes {
        let mut out = BytesMut::with_capacity(8 + self.payload.len());
        out.put_u8(self.kind);
        out.put_u8(self.flag.into());
        out.put_u16(self.aux);
        out.put_u32(self.id);
        out.extend_from_slice(&self.payload);
        out.freeze()
    }
    // Zero identifies a connection error. Invalid stream frames affect only their stream.
    pub fn decode(mut bytes: Bytes) -> Result<Self, u32> {
        if !(8..=protocol::MAX_WEBSOCKET_MESSAGE_BYTES).contains(&bytes.len()) {
            return Err(0);
        }
        let kind = bytes.get_u8();
        let flags = bytes.get_u8();
        let aux = bytes.get_u16();
        let id = bytes.get_u32();
        let n = bytes.len();
        if matches!(kind, HELLO | GO_AWAY | PING) && id != 0 {
            return Err(0);
        }
        let valid = match kind {
            HELLO => aux == 0 && n == 12,
            GO_AWAY => aux <= 3 && n == 0,
            PING => aux == 0 && n == 8,
            OPEN => id != 0 && n >= 8,
            RESPONSE => id != 0 && (200..=599).contains(&aux) && n >= 6,
            DATA => id != 0 && aux == 0 && (n > 0 || flags == 1),
            END => id != 0 && aux == 0 && n == 0,
            RESET => id != 0 && aux <= SHUTDOWN && n == 0,
            CREDIT => id != 0 && aux == 0 && n == 4,
            _ => false,
        };
        if !valid || flags > u8::from(matches!(kind, PING | OPEN | RESPONSE | DATA)) {
            return Err(id);
        }
        Ok(Self {
            kind,
            flag: flags == 1,
            aux,
            id,
            payload: bytes,
        })
    }
}

pub struct Limits {
    pub payload: usize,
    pub credit: usize,
    pub streams: usize,
}

impl Limits {
    pub fn hello(device: bool) -> Frame {
        let mut payload = BytesMut::with_capacity(12);
        payload.put_u32(MAX_PAYLOAD as u32);
        payload.put_u32(if device { REQUEST_WINDOW as u32 } else { 0 });
        payload.put_u16(if device {
            protocol::MAX_CONCURRENT_STREAMS as u16
        } else {
            240
        });
        payload.put_u16(0);
        Frame {
            payload: payload.freeze(),
            ..Frame::new(HELLO, 0, 0)
        }
    }

    pub fn parse(frame: Frame, device: bool) -> Option<Self> {
        if frame.kind != HELLO {
            return None;
        }
        let mut p = frame.payload;
        let payload = p.get_u32() as usize;
        let credit = p.get_u32() as usize;
        let streams = p.get_u16() as usize;
        let credit_ok = if device {
            (REQUEST_WINDOW..=MAX_WINDOW).contains(&credit)
        } else {
            credit == 0
        };
        (credit_ok && (16384..=MAX_PAYLOAD).contains(&payload) && streams > 0 && p.get_u16() == 0)
            .then_some(Self {
                payload,
                credit,
                streams,
            })
    }
}

const METHODS: [Method; 7] = [
    Method::GET,
    Method::HEAD,
    Method::POST,
    Method::PUT,
    Method::PATCH,
    Method::DELETE,
    Method::OPTIONS,
];
fn route_id(route: TunnelRoute) -> u16 {
    match route {
        TunnelRoute::E2e => 1,
        TunnelRoute::Webhook { .. } => 2,
        TunnelRoute::PreviewHttp { .. } => 3,
        TunnelRoute::PreviewWs { .. } => 4,
    }
}

pub fn open(
    id: u32,
    route: TunnelRoute,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
) -> Option<Frame> {
    let method = METHODS.iter().position(|m| m == method)? as u16 + 1;
    let path = uri.path_and_query()?.as_str();
    if path.len() > 8192 {
        return None;
    }
    let mut p = BytesMut::new();
    p.put_u32(RESPONSE_WINDOW as u32);
    put_string(&mut p, path.as_bytes());
    put_headers(&mut p, headers, route)?;
    Some(Frame {
        payload: p.freeze(),
        ..Frame::new(OPEN, id, route_id(route) << 8 | method)
    })
}

pub struct RequestHead {
    pub route: TunnelRoute,
    pub method: Method,
    pub uri: Uri,
    pub headers: HeaderMap,
}

pub fn request(aux: u16, p: &mut Bytes) -> Option<RequestHead> {
    let path = string(p, 8192)?;
    if !path.starts_with(b"/") || path.contains(&b'#') {
        return None;
    }
    let uri = std::str::from_utf8(&path).ok()?.parse().ok()?;
    let route = TunnelRoute::parse(&uri)?;
    let method = METHODS.get(usize::from(aux & 255).checked_sub(1)?)?.clone();
    if aux >> 8 != route_id(route) || !route.allows(&method) {
        return None;
    }
    let headers = headers(p, route, HeaderDirection::Request)?;
    Some(RequestHead {
        route,
        method,
        uri,
        headers,
    })
}

pub fn response(id: u32, status: u16, headers: &HeaderMap, route: TunnelRoute) -> Option<Frame> {
    if !(200..=599).contains(&status) {
        return None;
    }
    let mut p = BytesMut::new();
    p.put_u32(0);
    put_headers(&mut p, headers, route)?;
    Some(Frame {
        payload: p.freeze(),
        ..Frame::new(RESPONSE, id, status)
    })
}

fn put_string(out: &mut BytesMut, s: &[u8]) {
    out.put_u16(s.len() as u16);
    out.extend_from_slice(s);
}

fn string(p: &mut Bytes, max: usize) -> Option<Bytes> {
    if p.len() < 2 {
        return None;
    }
    let n = p.get_u16() as usize;
    (n <= max && n <= p.len()).then(|| p.split_to(n))
}

fn put_headers(out: &mut BytesMut, h: &HeaderMap, route: TunnelRoute) -> Option<()> {
    if !protocol::headers_fit(h, route) {
        return None;
    }
    out.put_u16(h.len() as u16);
    for (name, value) in h {
        let name = name.as_str().as_bytes();
        put_string(out, name);
        put_string(out, value.as_bytes());
    }
    Some(())
}

pub fn headers(p: &mut Bytes, route: TunnelRoute, direction: HeaderDirection) -> Option<HeaderMap> {
    if p.len() < 2 {
        return None;
    }
    let count = p.get_u16();
    if count > 128 || matches!(route, TunnelRoute::Webhook { .. }) && count > 64 {
        return None;
    }
    let mut h = HeaderMap::new();
    let mut total = 0;
    for _ in 0..count {
        let name = HeaderName::from_lowercase(&string(p, 256)?).ok()?;
        let value = HeaderValue::from_bytes(&string(p, 8192)?).ok()?;
        total += name.as_str().len() + value.len() + 32;
        if total > protocol::MAX_HEADER_LIST_BYTES as usize {
            return None;
        }
        h.append(name, value);
    }
    (p.is_empty() && protocol::tunnel_headers(&h, route, direction).len() == h.len()).then_some(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_frames() {
        let vectors: std::collections::HashMap<String, String> =
            serde_json::from_str(include_str!("../../tests/fixtures/mux-v1.json")).unwrap();
        let id = 0x01020304;
        let h = HeaderMap::new();
        let uri = "/e2e/v1/requests".parse().unwrap();
        let ping = |flag| Frame {
            flag,
            payload: Bytes::from_static(&[0, 1, 2, 3, 4, 5, 6, 7]),
            ..Frame::new(PING, 0, 0)
        };
        for (name, frame) in [
            ("deviceHello", Limits::hello(true)),
            ("edgeHello", Limits::hello(false)),
            ("goAway", Frame::new(GO_AWAY, 0, 1)),
            ("ping", ping(false)),
            ("pong", ping(true)),
            (
                "open",
                Frame {
                    flag: true,
                    ..open(id, TunnelRoute::E2e, &Method::POST, &uri, &h).unwrap()
                },
            ),
            ("response", response(id, 200, &h, TunnelRoute::E2e).unwrap()),
            (
                "data",
                Frame {
                    payload: Bytes::from_static(&[0, 255]),
                    ..Frame::new(DATA, id, 0)
                },
            ),
            ("end", Frame::new(END, id, 0)),
            ("reset", Frame::new(RESET, id, FLOW)),
            (
                "credit",
                Frame {
                    payload: Bytes::from_static(&[0, 4, 0, 0]),
                    ..Frame::new(CREDIT, id, 0)
                },
            ),
        ] {
            let bytes = Bytes::from(
                vectors[name]
                    .as_bytes()
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                    .collect::<Vec<_>>(),
            );
            assert_eq!(Frame::decode(bytes.clone()).unwrap(), frame, "{name}");
            assert_eq!(frame.encode(), bytes, "{name}");
        }
    }

    #[test]
    fn malformed_frames_are_scoped() {
        assert_eq!(Frame::decode(Bytes::from_static(&[0; 7])), Err(0));
        assert_eq!(Frame::decode(Bytes::from(vec![0; MAX_PAYLOAD + 9])), Err(0));
        for (kind, flag, aux, id, error) in [
            (END, 0, 0, 0, 0),
            (END, 1, 0, 1, 1),
            (GO_AWAY, 0, 0, 1, 0),
            (DATA, 0, 0, 1, 1),
            (DATA, 1, 1, 2, 2),
            (RESET, 0, 8, 3, 3),
            (0xff, 0, 0, 4, 4),
            (GO_AWAY, 2, 0, 0, 0),
        ] {
            assert_eq!(
                Frame::decode(Bytes::from(vec![kind, flag, 0, aux, 0, 0, 0, id])),
                Err(error)
            );
        }
        assert!(Limits::parse(Limits::hello(true), false).is_none());
        let mut f = Limits::hello(true);
        let mut p = f.payload.to_vec();
        p[11] = 1;
        f.payload = p.into();
        assert!(Limits::parse(f, true).is_none());
    }

    #[test]
    fn headers_are_lossless_and_strict() {
        let route = TunnelRoute::PreviewHttp { port: 80 };
        let mut h = HeaderMap::new();
        h.append("set-cookie", "a=1".parse().unwrap());
        h.append("set-cookie", HeaderValue::from_bytes(b"b=\xff").unwrap());
        let f = response(1, 200, &h, route).unwrap();
        let mut p = f.payload.slice(4..);
        assert_eq!(
            headers(&mut p, route, HeaderDirection::Response).unwrap(),
            h
        );
        for name in ["connection", "trailer", "x-pontia-preview-token"] {
            let mut h = HeaderMap::new();
            h.insert(name, "x".parse().unwrap());
            let mut p = response(1, 200, &h, route).unwrap().payload.slice(4..);
            assert!(headers(&mut p, route, HeaderDirection::Response).is_none());
        }
        assert!(response(1, 101, &h, route).is_none());
        for (aux, path) in [
            (0x103, "/preview/v1/http/80/"),
            (0x101, "/e2e/v1/requests"),
            (0x103, "https://host/e2e/v1/requests"),
        ] {
            let mut p = BytesMut::new();
            put_string(&mut p, path.as_bytes());
            p.put_u16(0);
            assert!(request(aux, &mut p.freeze()).is_none())
        }
    }
}
