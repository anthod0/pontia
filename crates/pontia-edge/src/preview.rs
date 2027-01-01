mod auth;
pub(crate) mod port_manager;
mod ws;

use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};

use axum::{
    Router,
    body::Body,
    extract::{FromRequestParts, Request, State, WebSocketUpgrade},
    http::{Method, StatusCode, Uri, header, uri::Authority},
    response::{Html, IntoResponse, Response},
};
use futures_util::{StreamExt, stream};
use pontia_tunnel::{
    TunnelError,
    protocol::{HeaderDirection, TunnelRoute, preview_headers},
};
use tower::ServiceExt;
use uuid::Uuid;

use crate::Edge;

#[derive(Clone, Copy)]
pub(super) struct Target {
    device: Uuid,
    port: u16,
}

#[derive(Clone)]
pub(super) struct Activity {
    last_activity_unix: Arc<AtomicU64>,
    active_ws: Arc<AtomicUsize>,
}

impl Activity {
    pub(super) fn new() -> Self {
        let activity = Self {
            last_activity_unix: Arc::new(AtomicU64::new(0)),
            active_ws: Arc::new(AtomicUsize::new(0)),
        };
        activity.touch();
        activity
    }

    pub(super) fn touch(&self) {
        self.last_activity_unix
            .store(jsonwebtoken::get_current_timestamp(), Ordering::Relaxed);
    }

    pub(super) fn last_activity(&self) -> u64 {
        self.last_activity_unix.load(Ordering::Relaxed)
    }

    pub(super) fn websockets(&self) -> usize {
        self.active_ws.load(Ordering::Relaxed)
    }

    pub(super) fn websocket_opened(&self) {
        self.active_ws.fetch_add(1, Ordering::Relaxed);
        self.touch();
    }

    pub(super) fn websocket_closed(&self) {
        self.active_ws.fetch_sub(1, Ordering::Relaxed);
        self.touch();
    }

    pub(super) fn websocket_guard(&self) -> WebSocketActivity {
        self.websocket_opened();
        WebSocketActivity(self.clone())
    }
}

pub(super) struct WebSocketActivity(Activity);

impl Drop for WebSocketActivity {
    fn drop(&mut self) {
        self.0.websocket_closed();
    }
}

impl Target {
    fn parse(label: &str) -> Option<Self> {
        let (port, hex) = label.split_once('-')?;
        if port.starts_with('0')
            || !port.bytes().all(|b| b.is_ascii_digit())
            || hex.len() != 32
            || !hex.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let port = port.parse().ok()?;
        let device = Uuid::parse_str(hex).ok()?;
        (device.get_version_num() == 7).then_some(Self { device, port })
    }
}

fn authority(req: &Request, port: u16) -> Result<Authority, StatusCode> {
    let mut hosts = req.headers().get_all(header::HOST).iter();
    let header = hosts
        .next()
        .map(|h| Authority::try_from(h.as_bytes()))
        .transpose()
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let uri = req.uri().authority();
    if hosts.next().is_some()
        || matches!((&header, uri), (Some(a), Some(b)) if !authority_host(a).eq_ignore_ascii_case(authority_host(b)))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    for auth in header.iter().chain(uri) {
        if auth.as_str().contains('@') || auth.host().is_empty() {
            return Err(StatusCode::BAD_REQUEST);
        }
        if auth.as_str().len() != auth.host().len() && auth.port_u16() != Some(port) {
            return Err(StatusCode::NOT_FOUND);
        }
    }
    // Preserve an explicit listener port for the device's external origin.
    uri.filter(|auth| auth.port().is_some())
        .cloned()
        .or(header)
        .or_else(|| uri.cloned())
        .ok_or(StatusCode::BAD_REQUEST)
}

fn authority_host(authority: &Authority) -> &str {
    authority
        .host()
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or_else(|| authority.host())
}

pub(super) fn router(
    edge: Edge,
    control: Router,
    hostname: &str,
    port: u16,
    base: Option<&str>,
    custom_preview: bool,
) -> Router {
    Router::new().fallback(dispatch).with_state(Hosts {
        edge,
        control,
        control_hostname: hostname.into(),
        port,
        custom_preview,
        preview_suffix: base.map(|base| format!(".{base}")),
    })
}

#[derive(Clone)]
struct Hosts {
    edge: Edge,
    control: Router,
    control_hostname: String,
    port: u16,
    preview_suffix: Option<String>,
    custom_preview: bool,
}

enum ExpectedTarget<'a> {
    Fixed(Target),
    Official(&'a str),
}

fn verify_target(
    edge: &Edge,
    token: &str,
    expected: ExpectedTarget<'_>,
) -> Option<pontia_tunnel::VerifiedPreviewToken> {
    let verified = edge.access_tokens.preview.verify_any(token)?;
    match expected {
        ExpectedTarget::Official(host) => {
            (verified.preview_host.as_deref() == Some(host)).then_some(verified)
        }
        ExpectedTarget::Fixed(target) => (verified.preview_host.is_none()
            && verified.device == target.device
            && verified.port == target.port)
            .then_some(verified),
    }
}

// The gateway holds only the per-edge derived key, never the service credential.
fn gateway_host(edge: &Edge, req: &mut Request) -> Option<Authority> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use ring::{digest, hmac};
    let headers = req.headers_mut();
    let host = headers.remove("x-pontia-gateway-host")?;
    let host = host.to_str().ok()?;
    if !pontia_tunnel::official_preview_host(host) {
        return None;
    }
    let proof = URL_SAFE_NO_PAD
        .decode(headers.remove("x-pontia-gateway-proof")?)
        .ok()?;
    let (_, secret) = crate::credential::parse_credential(edge.redeemer.service_credential())?;
    let key = digest::digest(
        &digest::SHA256,
        &[b"pontia-preview-gateway-v1\0".as_slice(), &secret].concat(),
    );
    hmac::verify(
        &hmac::Key::new(hmac::HMAC_SHA256, key.as_ref()),
        host.as_bytes(),
        &proof,
    )
    .ok()?;
    host.parse().ok()
}

async fn dispatch(State(hosts): State<Hosts>, mut req: Request) -> Response {
    let auth = match authority(&req, hosts.port) {
        Ok(auth) => auth,
        Err(status) => return status.into_response(),
    };
    let host = authority_host(&auth).to_ascii_lowercase();
    if host.eq_ignore_ascii_case(&hosts.control_hostname) {
        if req.headers().contains_key("x-pontia-gateway-host")
            || req.headers().contains_key("x-pontia-gateway-proof")
        {
            let Some(external) = gateway_host(&hosts.edge, &mut req) else {
                return StatusCode::UNAUTHORIZED.into_response();
            };
            return preview_request(&hosts.edge, None, external, req).await;
        }
        let mut response = hosts.control.oneshot(req).await.unwrap();
        response.headers_mut().insert(
            header::STRICT_TRANSPORT_SECURITY,
            header::HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
        response.headers_mut().insert(
            header::X_CONTENT_TYPE_OPTIONS,
            header::HeaderValue::from_static("nosniff"),
        );
        return response;
    }
    let Some(label) = hosts
        .preview_suffix
        .as_ref()
        .and_then(|s| host.strip_suffix(s))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if label == "probe"
        && req.method() == Method::GET
        && req.uri().path() == "/__pontia_preview_health"
    {
        return "ok".into_response();
    }
    if label == "probe"
        && hosts.custom_preview
        && req.method() == Method::GET
        && req.uri().path() == "/__pontia/verify-ownership"
    {
        return crate::ownership::verify(hosts.edge, req.into_parts().0.headers, &host, hosts.port)
            .await;
    }
    if hosts.preview_suffix.as_deref() == Some(".pontia.run") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(target) = Target::parse(label) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    preview_request(&hosts.edge, Some(target), auth, req).await
}

async fn preview_request(
    edge: &Edge,
    fixed: Option<Target>,
    auth: Authority,
    req: Request,
) -> Response {
    let target = fixed.map_or(ExpectedTarget::Official(auth.host()), ExpectedTarget::Fixed);
    let mut response = if req.uri().path() == "/__pontia_auth" {
        auth::exchange(edge, target, auth::legacy_cookie(), None, req).await
    } else {
        relay(edge, target, &auth, auth::legacy_cookie(), None, req).await
    };
    restrict_embedding(response.headers_mut(), &edge.origins.dashboard);
    response
}

pub(super) fn port_router(
    edge: Edge,
    hostname: &str,
    listen_port: u16,
    target: Target,
    activity: Activity,
) -> Router {
    Router::new().fallback(port_dispatch).with_state(PortHost {
        edge,
        hostname: hostname.to_owned(),
        listen_port,
        target,
        activity,
    })
}

#[derive(Clone)]
struct PortHost {
    edge: Edge,
    hostname: String,
    listen_port: u16,
    target: Target,
    activity: Activity,
}

async fn port_dispatch(State(host): State<PortHost>, req: Request) -> Response {
    let authority = match authority(&req, host.listen_port) {
        Ok(authority) => authority,
        Err(status) => return status.into_response(),
    };
    if !authority_host(&authority).eq_ignore_ascii_case(&host.hostname)
        || authority.port_u16() != Some(host.listen_port)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let cookie = auth::port_cookie(host.listen_port);
    let mut response = if req.uri().path() == "/__pontia_auth" {
        auth::exchange(
            &host.edge,
            ExpectedTarget::Fixed(host.target),
            &cookie,
            Some(host.activity.clone()),
            req,
        )
        .await
    } else {
        relay(
            &host.edge,
            ExpectedTarget::Fixed(host.target),
            &authority,
            &cookie,
            Some(host.activity.clone()),
            req,
        )
        .await
    };
    restrict_embedding(response.headers_mut(), &host.edge.origins.dashboard);
    response
}

fn restrict_embedding(headers: &mut axum::http::HeaderMap, dashboard: &str) {
    // Browsers ignore X-Frame-Options when an enforced frame-ancestors policy exists.
    let denies_dashboard = headers
        .get_all(header::X_FRAME_OPTIONS)
        .iter()
        .any(|value| {
            value.as_bytes().split(|&byte| byte == b',').any(|option| {
                let option = option.trim_ascii();
                option.eq_ignore_ascii_case(b"deny") || option.eq_ignore_ascii_case(b"sameorigin")
            })
        });
    let ancestor = if denies_dashboard {
        "'none'"
    } else {
        dashboard
    };
    headers.append(
        header::CONTENT_SECURITY_POLICY,
        format!("frame-ancestors {ancestor}").parse().unwrap(),
    );
}

fn error(status: StatusCode, navigation: bool, message: &str) -> Response {
    let mut response = if navigation {
        (status, Html(format!("<!doctype html><meta charset=utf-8><title>Pontia preview</title><h1>Preview unavailable</h1><p>{message}</p><a href=\"https://app.pontia.dev\">Return to Dashboard</a>"))).into_response()
    } else {
        status.into_response()
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    response
}

async fn relay(
    edge: &Edge,
    expected: ExpectedTarget<'_>,
    auth: &Authority,
    cookie_name: &str,
    activity: Option<Activity>,
    mut req: Request,
) -> Response {
    let headers = req.headers();
    let is_ws = req.method() == Method::GET
        && headers
            .get(header::UPGRADE)
            .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"websocket"))
        && headers
            .get_all(header::CONNECTION)
            .iter()
            .flat_map(|value| value.as_bytes().split(|&b| b == b','))
            .any(|token| token.trim_ascii().eq_ignore_ascii_case(b"upgrade"));
    let unsafe_method = !req.method().is_safe();
    if unsafe_method
        && headers
            .get_all("sec-fetch-site")
            .iter()
            .any(|value| value.as_bytes().eq_ignore_ascii_case(b"cross-site"))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if is_ws || (unsafe_method && headers.contains_key(header::ORIGIN)) {
        let host = auth.host().to_ascii_lowercase();
        let origin = match auth.port_u16() {
            None | Some(443) => format!("https://{host}"),
            Some(port) => format!("https://{host}:{port}"),
        };
        if !crate::browser_http::exact_origin(headers, &origin) {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    let navigation = headers
        .get("sec-fetch-mode")
        .is_some_and(|v| v == "navigate")
        || headers
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("text/html"));
    let Some((token, target)) = auth::strip_cookie(req.headers_mut(), cookie_name)
        .and_then(|token| verify_target(edge, &token, expected).map(|target| (token, target)))
    else {
        return error(
            StatusCode::UNAUTHORIZED,
            navigation,
            "Reopen this preview from the Dashboard to renew your session.",
        );
    };
    if let Some(activity) = &activity {
        activity.touch();
    }
    let Some(connection) = edge.online.connection(target.device) else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            navigation,
            "The device is offline.",
        );
    };
    let (mut parts, body) = req.into_parts();
    let (kind, route) = if is_ws {
        ("ws", TunnelRoute::PreviewWs { port: target.port })
    } else {
        ("http", TunnelRoute::PreviewHttp { port: target.port })
    };
    let path = parts.uri.path_and_query().map_or("/", |p| p.as_str());
    let Ok(uri) = format!(
        "https://pontia-device/preview/v1/{kind}/{}{path}",
        target.port
    )
    .parse::<Uri>() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let mut forwarded = preview_headers(&parts.headers, route, HeaderDirection::Request);
    let mut token = header::HeaderValue::from_str(&token).expect("verified compact JWT");
    token.set_sensitive(true);
    forwarded.insert(pontia_tunnel::protocol::PREVIEW_TOKEN_HEADER, token);
    forwarded.remove(header::HOST);
    forwarded.insert("x-pontia-preview-host", auth.as_str().parse().unwrap());
    let result = if is_ws {
        let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
            Ok(upgrade) => upgrade,
            Err(e) => return e.into_response(),
        };
        ws::open(connection, uri, forwarded, upgrade, activity).await
    } else {
        parts.uri = uri;
        parts.headers = forwarded;
        connection
            .request_preview_http(Request::from_parts(parts, body))
            .await
    };
    let mut response = match result {
        Ok(response) => response,
        Err(err) => {
            let status = match err {
                TunnelError::Unavailable | TunnelError::Overloaded => {
                    StatusCode::SERVICE_UNAVAILABLE
                }
                TunnelError::Failure => StatusCode::BAD_GATEWAY,
                TunnelError::Timeout => StatusCode::GATEWAY_TIMEOUT,
                TunnelError::InvalidRequest => StatusCode::BAD_REQUEST,
            };
            return error(
                status,
                navigation,
                "The device could not serve this preview. Try again from the Dashboard.",
            );
        }
    };
    if is_ws && response.status() == StatusCode::SWITCHING_PROTOCOLS {
        return response;
    }
    let refused = response
        .headers_mut()
        .remove("x-pontia-preview-error")
        .is_some_and(|v| v == "connection_refused");
    if refused && navigation {
        return error(
            StatusCode::BAD_GATEWAY,
            true,
            &format!("No service is listening on localhost:{}.", target.port),
        );
    }
    *response.headers_mut() = preview_headers(response.headers(), route, HeaderDirection::Response);
    auth::sanitize_cookies(response.headers_mut());
    if navigation && response.status() == StatusCode::BAD_REQUEST {
        return legacy_error(response).await;
    }
    response
}

// Older daemons return this small JSON body for every unknown tunnel route.
// Inspect just its prefix so an application's own 400 response stays streaming.
async fn legacy_error(response: Response) -> Response {
    const LEGACY: &[u8] =
        br#"{"error":{"code":"invalid_tunnel_request","message":"invalid tunneled HTTP request"}}"#;
    let (parts, body) = response.into_parts();
    let mut input = body.into_data_stream();
    let mut seen = Vec::new();
    while let Some(chunk) = input.next().await {
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(e) => {
                return Response::from_parts(
                    parts,
                    Body::from_stream(stream::iter([Ok(bytes::Bytes::from(seen)), Err(e)])),
                );
            }
        };
        if !LEGACY[seen.len()..].starts_with(&chunk) {
            let prefix = stream::iter([Ok(seen.into()), Ok(chunk)]);
            return Response::from_parts(parts, Body::from_stream(prefix.chain(input)));
        }
        seen.extend_from_slice(&chunk);
    }
    if seen == LEGACY {
        error(
            StatusCode::BAD_REQUEST,
            true,
            "Upgrade pontiad on this device and reopen the preview.",
        )
    } else {
        Response::from_parts(parts, Body::from(seen))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedding_requires_dashboard_and_preserves_application_restrictions() {
        let dashboard = "https://app.pontia.dev";
        for (options, ancestor) in [
            (None, dashboard),
            (Some("DENY"), "'none'"),
            (Some("SameOrigin"), "'none'"),
        ] {
            let mut headers = axum::http::HeaderMap::new();
            headers.insert(
                header::CONTENT_SECURITY_POLICY,
                "frame-ancestors 'self'; script-src 'self'".parse().unwrap(),
            );
            if let Some(options) = options {
                headers.insert(header::X_FRAME_OPTIONS, options.parse().unwrap());
            }
            restrict_embedding(&mut headers, dashboard);
            let policies: Vec<_> = headers
                .get_all(header::CONTENT_SECURITY_POLICY)
                .iter()
                .map(|v| v.to_str().unwrap())
                .collect();
            assert_eq!(
                policies,
                [
                    "frame-ancestors 'self'; script-src 'self'",
                    &format!("frame-ancestors {ancestor}")
                ]
            );
        }
    }

    #[test]
    fn authority_requires_a_single_matching_host_and_port() {
        for (uri, hosts, expected) in [
            ("/", vec![], Err(StatusCode::BAD_REQUEST)),
            ("/", vec!["a", "a"], Err(StatusCode::BAD_REQUEST)),
            ("https://b/", vec!["a"], Err(StatusCode::BAD_REQUEST)),
            ("/", vec!["user@a"], Err(StatusCode::BAD_REQUEST)),
            ("/", vec!["a:444"], Err(StatusCode::NOT_FOUND)),
            ("/", vec!["a:99999"], Err(StatusCode::NOT_FOUND)),
            ("https://a:443/", vec![], Ok("a:443")),
            ("https://a/", vec!["a"], Ok("a")),
            ("https://a:443/", vec!["A"], Ok("a:443")),
            ("https://a/", vec!["a:444"], Err(StatusCode::NOT_FOUND)),
            (
                "/",
                vec!["[2606:4700:4700::1111]"],
                Ok("[2606:4700:4700::1111]"),
            ),
            (
                "/",
                vec!["[2606:4700:4700::1111]:443"],
                Ok("[2606:4700:4700::1111]:443"),
            ),
            (
                "https://[2606:4700:4700::1111]/",
                vec![],
                Ok("[2606:4700:4700::1111]"),
            ),
            (
                "https://[2606:4700:4700::1111]:443/",
                vec!["[2606:4700:4700::1111]"],
                Ok("[2606:4700:4700::1111]:443"),
            ),
            (
                "https://[2606:4700:4700::1111]:444/",
                vec![],
                Err(StatusCode::NOT_FOUND),
            ),
        ] {
            let mut req = Request::builder().uri(uri);
            for value in hosts {
                req = req.header(header::HOST, value);
            }
            assert_eq!(
                authority(&req.body(Body::empty()).unwrap(), 443)
                    .as_ref()
                    .map(Authority::as_str)
                    .map_err(|s| *s),
                expected
            );
        }
    }

    #[test]
    fn authority_host_removes_ipv6_brackets_for_control_routing() {
        for (authority, expected) in [
            ("edge.example.com:443", "edge.example.com"),
            ("[2606:4700:4700::1111]", "2606:4700:4700::1111"),
            ("[2606:4700:4700::1111]:443", "2606:4700:4700::1111"),
        ] {
            assert_eq!(authority_host(&authority.parse().unwrap()), expected);
        }
    }

    #[test]
    fn websocket_activity_is_released_when_its_guard_is_dropped() {
        let activity = Activity::new();
        {
            let _guard = activity.websocket_guard();
            assert_eq!(activity.websockets(), 1);
        }
        assert_eq!(activity.websockets(), 0);
    }
}
