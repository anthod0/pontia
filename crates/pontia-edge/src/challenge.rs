use std::{collections::HashMap, sync::Arc};

use anyhow::{Context, Result};
use axum::{
    Router,
    extract::{Path, State},
    http::StatusCode,
    middleware,
    response::IntoResponse,
    routing::get,
};
use tokio::{
    net::TcpListener,
    sync::{RwLock, oneshot},
};

use crate::network::bind_listener;

#[derive(Clone, Default)]
pub struct ChallengeResponses(Arc<RwLock<HashMap<String, String>>>);

impl ChallengeResponses {
    pub async fn set(&self, token: String, response: String) {
        self.0.write().await.insert(token, response);
    }

    pub(crate) async fn is_active(&self) -> bool {
        !self.0.read().await.is_empty()
    }

    pub async fn remove(&self, token: &str) {
        self.0.write().await.remove(token);
    }
}

pub struct ChallengeServer {
    responses: ChallengeResponses,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<Result<()>>>,
}

impl ChallengeServer {
    pub async fn start_acme(port: u16) -> Result<Self> {
        TcpListener::from_std(bind_listener(port)?)
            .map(Self::serve)
            .with_context(|| format!("failed to listen for HTTP challenges on port {port}"))
    }

    fn serve(
        listener: impl axum::serve::Listener<Addr = std::net::SocketAddr, Io = tokio::net::TcpStream>,
    ) -> Self {
        let responses = ChallengeResponses::default();
        let router = router(responses.clone());
        let (shutdown, done) = oneshot::channel();
        let task = tokio::spawn(async move {
            axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = done.await;
                })
                .await
                .context("HTTP challenge server failed")
        });
        Self {
            responses,
            shutdown: Some(shutdown),
            task: Some(task),
        }
    }

    pub fn responses(&self) -> ChallengeResponses {
        self.responses.clone()
    }

    pub async fn stop(mut self) -> Result<()> {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        self.task
            .take()
            .context("HTTP challenge task is missing")?
            .await
            .context("HTTP challenge task failed")??;
        Ok(())
    }
}

impl Drop for ChallengeServer {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

pub(crate) fn router(responses: ChallengeResponses) -> Router {
    Router::new()
        .route("/.well-known/acme-challenge/{token}", get(acme_challenge))
        .with_state(responses)
        .layer(middleware::from_fn(crate::disallow_indexing))
}

async fn acme_challenge(
    State(responses): State<ChallengeResponses>,
    Path(token): Path<String>,
) -> impl IntoResponse {
    match responses.0.read().await.get(&token).cloned() {
        Some(response) => (StatusCode::OK, response),
        None => (StatusCode::NOT_FOUND, String::new()),
    }
}

#[cfg(test)]
mod tests {
    use axum::serve::ListenerExt;

    use super::*;

    #[tokio::test]
    async fn serves_only_registered_acme_challenges() {
        let listener = bind_listener(0).unwrap();
        let address =
            std::net::SocketAddr::from(([127, 0, 0, 1], listener.local_addr().unwrap().port()));

        let marker = Arc::new(());
        let weak = Arc::downgrade(&marker);
        let listener = TcpListener::from_std(listener).unwrap().tap_io(move |_| {
            let _ = &marker;
        });
        let server = ChallengeServer::serve(listener);
        let task = server.task.as_ref().unwrap().abort_handle();
        server
            .responses()
            .set("token".into(), "authorization".into())
            .await;
        let client = reqwest::Client::builder()
            .pool_max_idle_per_host(0)
            .build()
            .unwrap();
        let response = client
            .get(format!("http://{address}/.well-known/acme-challenge/token"))
            .send()
            .await
            .unwrap();
        assert_eq!(
            response.headers()["x-robots-tag"],
            "noindex, nofollow, noarchive, nosnippet"
        );
        assert_eq!(response.text().await.unwrap(), "authorization");
        for path in [
            "/.well-known/acme-challenge/other",
            &format!("/.well-known/pontia-edge-address/{}", "A".repeat(43)),
        ] {
            let response = client
                .get(format!("http://{address}{path}"))
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            assert_eq!(
                response.headers()["x-robots-tag"],
                "noindex, nofollow, noarchive, nosnippet"
            );
        }
        assert!(weak.upgrade().is_some());
        server.stop().await.unwrap();
        assert!(task.is_finished());
        assert!(weak.upgrade().is_none());
    }
}
