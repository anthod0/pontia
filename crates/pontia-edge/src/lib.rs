pub mod acme;
mod acme_dns;
mod auth;
pub use auth::AccessTokenVerifier;
mod browser_http;
pub mod certificate;
pub mod challenge;
pub mod config;
mod connection;
pub mod credential;
pub mod enrollment;
mod files;
pub mod network;
mod notify_update;
mod online;
mod ownership;
pub mod pending_init;
pub mod port;
mod preview;
pub mod systemd;
mod tickets;
pub mod tls;
mod webhook;

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, HeaderValue},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
};
use axum_server::tls_rustls::RustlsConfig;
use config::PortPreviewConfig;
use tokio::sync::{Semaphore, watch};

pub use browser_http::{BrowserOrigins, REQUESTS_PATH, SESSIONS_PATH};
pub use online::OnlineDevices;
pub use tickets::TicketRedeemer;

#[derive(Clone)]
pub struct ConnectionLimits {
    pub max_pending: usize,
    pub ticket_redeem_timeout: Duration,
}

impl Default for ConnectionLimits {
    fn default() -> Self {
        Self {
            max_pending: 256,
            ticket_redeem_timeout: Duration::from_secs(10),
        }
    }
}

#[derive(Clone)]
pub struct Edge {
    pub(crate) redeemer: TicketRedeemer,
    pub(crate) origins: BrowserOrigins,
    access_tokens: AccessTokenVerifier,
    updates: notify_update::Notifications,
    online: OnlineDevices,
    pending: Arc<Semaphore>,
    limits: ConnectionLimits,
    shutdown: watch::Sender<bool>,
}

impl Edge {
    pub fn new(
        redeemer: TicketRedeemer,
        access_tokens: AccessTokenVerifier,
        origins: BrowserOrigins,
        limits: ConnectionLimits,
    ) -> Self {
        Self {
            redeemer,
            origins,
            access_tokens,
            updates: Default::default(),
            online: OnlineDevices::default(),
            pending: Arc::new(Semaphore::new(limits.max_pending)),
            limits,
            shutdown: watch::channel(false).0,
        }
    }

    pub fn online(&self) -> &OnlineDevices {
        &self.online
    }

    pub fn router(&self, hostname: &str, port: u16, preview_base: Option<&str>) -> Router {
        self.router_inner(hostname, port, preview_base, None, false)
    }

    pub fn router_with_custom_preview(&self, hostname: &str, port: u16, base: &str) -> Router {
        self.router_inner(hostname, port, Some(base), None, true)
    }

    pub fn router_with_port_preview(
        &self,
        hostname: &str,
        port: u16,
        preview_base: Option<&str>,
        config: Option<&PortPreviewConfig>,
        tls: RustlsConfig,
    ) -> Router {
        let manager = config.map(|config| {
            preview::port_manager::PreviewPortManager::new(
                self.clone(),
                hostname,
                port,
                config,
                tls,
            )
        });
        self.router_inner(hostname, port, preview_base, manager, false)
    }

    fn router_inner(
        &self,
        hostname: &str,
        port: u16,
        preview_base: Option<&str>,
        port_preview: Option<preview::port_manager::PreviewPortManager>,
        custom_preview: bool,
    ) -> Router {
        let ownership_host = hostname.to_owned();
        let preview_open = match port_preview {
            Some(manager) => Router::new()
                .route(
                    "/__pontia/preview/open",
                    post(preview::port_manager::PreviewPortManager::open)
                        .options(browser_http::preflight),
                )
                .with_state(manager),
            None => Router::new().route(
                "/__pontia/preview/open",
                post(preview::port_manager::PreviewPortManager::unavailable)
                    .options(browser_http::preflight),
            ),
        }
        .route_layer(middleware::from_fn_with_state(
            self.clone(),
            browser_http::cors,
        ));
        let control = Router::new()
            .route("/healthz", get(notify_update::health))
            .route("/__pontia/version", post(notify_update::version))
            .route("/__pontia/notify-update", post(notify_update::notify))
            .route(
                "/__pontia/verify-ownership",
                get(
                    move |State(edge): State<Edge>, headers: HeaderMap| async move {
                        ownership::verify(edge, headers, &ownership_host, port).await
                    },
                ),
            )
            .route("/tunnel", get(connection::upgrade))
            .route("/hooks", post(webhook::relay))
            .route("/hooks/{token}", post(webhook::relay))
            .merge(
                Router::new()
                    .route(
                        browser_http::SESSIONS_PATH,
                        post(browser_http::relay).options(browser_http::preflight),
                    )
                    .route(
                        browser_http::REQUESTS_PATH,
                        post(browser_http::relay).options(browser_http::preflight),
                    )
                    .route_layer(middleware::from_fn_with_state(
                        self.clone(),
                        browser_http::cors,
                    )),
            )
            .merge(preview_open)
            .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
            .with_state(self.clone());
        preview::router(
            self.clone(),
            control,
            hostname,
            port,
            preview_base,
            custom_preview,
        )
        .layer(middleware::from_fn(disallow_indexing))
    }

    pub fn shutdown(&self) {
        self.pending.close();
        self.shutdown.send_replace(true);
    }
}

pub(crate) async fn disallow_indexing(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        "x-robots-tag",
        HeaderValue::from_static("noindex, nofollow, noarchive, nosnippet"),
    );
    response
}
