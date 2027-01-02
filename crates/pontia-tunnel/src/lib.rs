mod client;
pub mod endpoint;
mod preview_token;
pub use preview_token::{PreviewTokenVerifier, VerifiedPreviewToken, official_preview_host};
pub mod protocol;
mod transport;
pub mod ws_frame;
pub use ws_frame::WsTunnelFrame;

pub use client::RemoteClient;
pub use transport::{
    DeviceRequestHandler, TunnelConnection, TunnelError, TunnelRuntime, connect_edge, serve_device,
    serve_device_with_protocol,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Protocol(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;
