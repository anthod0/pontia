use axum::{
    extract::{State, WebSocketUpgrade, ws::WebSocket},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use pontia_tunnel::{connect_edge, protocol};
use tokio::{sync::OwnedSemaphorePermit, time::timeout};
use tracing::{info, warn};
use uuid::Uuid;

use crate::{Edge, auth::bearer_token, tickets::RedeemError};

pub(crate) async fn upgrade(
    State(edge): State<Edge>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let ws = ws.protocols([protocol::SUBPROTOCOL, protocol::H2_SUBPROTOCOL]);
    let Some(selected) = ws
        .selected_protocol()
        .and_then(protocol::TunnelProtocol::from_header)
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let permit = match edge.pending.clone().try_acquire_owned() {
        Ok(permit) => permit,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let ticket = match bearer_token(&headers) {
        Some(ticket) => ticket,
        None => return unauthorized(),
    };
    let device_id = match timeout(
        edge.limits.ticket_redeem_timeout,
        edge.redeemer.redeem(ticket),
    )
    .await
    {
        Ok(Ok(device_id)) => device_id,
        Ok(Err(RedeemError::Rejected)) => return unauthorized(),
        Ok(Err(RedeemError::Unavailable)) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    ws.max_message_size(selected.max_message_bytes())
        .max_frame_size(selected.max_message_bytes())
        .write_buffer_size(protocol::WRITE_BUFFER_BYTES)
        .max_write_buffer_size(protocol::MAX_WRITER_BUFFER_BYTES)
        .on_upgrade(move |socket| connection(edge, socket, device_id, permit))
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"))],
    )
        .into_response()
}

async fn connection(edge: Edge, socket: WebSocket, device_id: Uuid, permit: OwnedSemaphorePermit) {
    let (handle, runtime) = match connect_edge(socket).await {
        Ok(connection) => connection,
        Err(error) => {
            warn!(%device_id, %error, "device tunnel initialization failed");
            return;
        }
    };
    drop(permit);
    let (lease, mut replaced) = edge.online.register(device_id, handle.clone());
    info!(%device_id, "device online");
    let mut shutdown = edge.shutdown.subscribe();
    let run = runtime.run();
    tokio::pin!(run);
    let result = tokio::select! {
        biased;
        _ = shutdown.wait_for(|stop| *stop) => {
            handle.mark_unavailable();
            None
        },
        _ = replaced.wait_for(|stop| *stop) => {
            handle.replaced();
            None
        },
        result = &mut run => Some(result),
    };
    drop(lease);
    let result = match result {
        Some(result) => result,
        None => run.await,
    };
    if let Err(error) = result {
        warn!(%device_id, %error, "device connection closed");
    }
    info!(%device_id, "device disconnected");
}
