use axum::{
    extract::{Request, State},
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use pontia_tunnel::{TunnelError, protocol::MAX_WEBHOOK_BYTES};

use crate::{Edge, browser_http::tunnel_error};

pub(crate) async fn relay(State(edge): State<Edge>, request: Request) -> Response {
    let Some((device_id, hook_id)) = edge
        .access_tokens
        .webhook(request.headers(), request.uri().path())
    else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(connection) = edge.online.connection(device_id) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if request.headers().contains_key(header::TRAILER) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok()?.parse::<u64>().ok())
        .is_some_and(|len| len > MAX_WEBHOOK_BYTES as u64)
    {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    // Leave the external URI and all router extensions behind.
    let (parts, body) = request.into_parts();
    let mut forwarded = Request::new(body);
    *forwarded.method_mut() = Method::POST;
    *forwarded.uri_mut() = format!("https://pontia-device/webhook/v1/{hook_id}")
        .parse()
        .unwrap();
    *forwarded.headers_mut() = parts.headers;
    match connection.request_webhook(forwarded).await {
        Ok(response) => response,
        Err(TunnelError::Overloaded) => StatusCode::TOO_MANY_REQUESTS.into_response(),
        Err(error) => tunnel_error(error),
    }
}
