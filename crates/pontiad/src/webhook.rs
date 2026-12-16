use pontia_cloud_client::{CloudClient, RequestError, saved_token};
use pontia_core::{Error, Result};
use pontia_trigger::{SignedWebhookRoute, WebhookTokenSigner, sampler::Task};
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
    mut connected: watch::Receiver<Option<pontia_tunnel::ActiveEdge>>,
    edge: watch::Sender<Option<pontia_trigger::source::webhook::ActiveEdge>>,
) {
    use pontia_trigger::source::webhook::ActiveEdge;
    while connected.changed().await.is_ok() {
        edge.send_replace(connected.borrow_and_update().as_ref().map(|e| ActiveEdge {
            id: e.id,
            origin: e.origin.clone(),
        }));
    }
    edge.send_replace(None);
}
impl WebhookTokenSigner for CloudRoutes {
    fn remote_ready(&self) -> bool {
        self.credentials().is_ok()
    }

    fn sign_webhook_token(&self, hook: Uuid, ttl: u64) -> Task<'_, SignedWebhookRoute> {
        Box::pin(async move {
            let (client, device) = self.client()?;
            let r = client
                .issue_webhook_token(device, hook, Some(ttl))
                .await
                .map_err(|e| match e {
                    RequestError::Unauthorized(_) | RequestError::NotFound(_) => remote_required(),
                    _ => Error::Unavailable("webhook token issuance failed".into()),
                })?;
            Ok(SignedWebhookRoute {
                token: r.token,
                edge_id: r.edge_id,
                edge_origin: r.edge_origin,
                hook_url: r.hook_url,
                bearer_url: r.bearer_url,
                expires_at: r.expires_at,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn forwards_active_tunnel_and_clears_on_disconnect() {
        let (tunnel, rx) = watch::channel(None);
        let (tx, mut observed) = watch::channel(None);
        let task = tokio::spawn(track(rx, tx));
        let id = Uuid::now_v7();
        tunnel.send_replace(Some(pontia_tunnel::ActiveEdge {
            id: Some(id),
            origin: "https://edge.test".into(),
        }));
        observed.changed().await.unwrap();
        assert_eq!(observed.borrow().as_ref().unwrap().id, Some(id));
        tunnel.send_replace(None);
        observed.changed().await.unwrap();
        assert!(observed.borrow().is_none());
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
    async fn missing_login_prevents_signing() {
        let home = tempfile::tempdir().unwrap();
        let routes = CloudRoutes {
            home: home.path().into(),
            origin: "https://cloud.test".into(),
            device: Some(Uuid::now_v7()),
        };
        assert!(matches!(
            routes.sign_webhook_token(Uuid::now_v7(), 31536000).await,
            Err(Error::Conflict {
                code: "remote_access_required",
                ..
            })
        ));
    }
}
