use pontia_cloud_client::{CloudClient, RequestError, saved_token};
use pontia_core::{Error, Result};
use pontia_trigger::{WebhookRoutes, sampler::Task};
use std::path::PathBuf;
use tokio::sync::watch;
use uuid::Uuid;

pub(super) struct CloudRoutes {
    pub home: PathBuf,
    pub origin: String,
    pub device: Option<Uuid>,
}
fn remote_required() -> Error {
    Error::Conflict {
        code: "remote_access_required",
        message: "Run pontia login and register this device for remote access".into(),
    }
}
impl CloudRoutes {
    fn credentials(&self) -> Result<(String, Uuid)> {
        let device = self.device.ok_or_else(remote_required)?;
        let token = saved_token(&self.home)
            .ok()
            .flatten()
            .ok_or_else(remote_required)?;
        Ok((token, device))
    }

    fn client(&self) -> Result<(CloudClient, Uuid)> {
        let (token, device) = self.credentials()?;
        let origin = self.origin.parse().map_err(|_| remote_required())?;
        Ok((
            CloudClient::new(origin, token).map_err(Error::Unavailable)?,
            device,
        ))
    }
}
pub async fn track(
    mut connected: watch::Receiver<Option<pontia_tunnel::protocol::TunnelProtocol>>,
    edge: watch::Sender<bool>,
) {
    while connected.changed().await.is_ok() {
        edge.send_replace(connected.borrow_and_update().is_some());
    }
    edge.send_replace(false);
}
impl WebhookRoutes for CloudRoutes {
    fn remote_ready(&self) -> bool {
        self.credentials().is_ok()
    }

    fn create_route(&self, hook: Uuid) -> Task<'_, String> {
        Box::pin(async move {
            let (client, device) = self.client()?;
            client
                .create_webhook_route(device, hook)
                .await
                .map_err(route_error)
        })
    }
    fn delete_route(&self, hook: Uuid) -> Task<'_, ()> {
        Box::pin(async move {
            let (client, device) = self.client()?;
            client
                .delete_webhook_route(device, hook)
                .await
                .map_err(route_error)
        })
    }
}
fn route_error(e: RequestError) -> Error {
    match e {
        RequestError::Unauthorized(_) | RequestError::NotFound(_) => remote_required(),
        _ => Error::Unavailable("Cloud webhook route request failed".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn forwards_active_tunnel_and_clears_on_disconnect() {
        let (tunnel, rx) = watch::channel(None);
        let (tx, mut observed) = watch::channel(false);
        let task = tokio::spawn(track(rx, tx));
        tunnel.send_replace(Some(pontia_tunnel::protocol::TunnelProtocol::Mux));
        observed.changed().await.unwrap();
        assert!(*observed.borrow());
        tunnel.send_replace(None);
        observed.changed().await.unwrap();
        assert!(!*observed.borrow());
        drop(tunnel);
        task.await.unwrap();
    }

    #[test]
    fn readiness_requires_registration_and_current_login() {
        let home = tempfile::tempdir().unwrap();
        let mut routes = CloudRoutes {
            home: home.path().into(),
            origin: "https://cloud.test".into(),
            device: None,
        };
        let path = home.path().join("auth.json");
        let token = format!("ptr_v1_{}_{}", Uuid::now_v7(), "A".repeat(43));
        std::fs::write(&path, format!(r#"{{"token":"{token}"}}"#)).unwrap();
        assert!(!routes.remote_ready());
        routes.device = Some(Uuid::now_v7());
        assert!(routes.remote_ready());
        std::fs::remove_file(path).unwrap();
        assert!(!routes.remote_ready());
    }

    #[tokio::test]
    async fn missing_login_prevents_route_creation() {
        let home = tempfile::tempdir().unwrap();
        let routes = CloudRoutes {
            home: home.path().into(),
            origin: "https://cloud.test".into(),
            device: Some(Uuid::now_v7()),
        };
        assert!(matches!(
            routes.create_route(Uuid::now_v7()).await,
            Err(Error::Conflict {
                code: "remote_access_required",
                ..
            })
        ));
    }
}
