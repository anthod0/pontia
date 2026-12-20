use super::*;
use crate::mcp::Transport;
use tokens::Failure;

pub(super) struct DeviceProvider {
    preset_id: &'static str,
    client_id: &'static str,
    resource: &'static str,
    issuer: &'static str,
    device_endpoint: &'static str,
    token_endpoint: &'static str,
    pub send_resource: bool,
    pub accept_success_errors: bool,
}

const PROVIDERS: &[DeviceProvider] = &[DeviceProvider {
    preset_id: "github",
    client_id: "Iv23li3leWV0mYoLs0ES",
    resource: "https://api.githubcopilot.com/mcp/",
    issuer: "https://github.com/login/oauth",
    device_endpoint: "https://github.com/login/device/code",
    token_endpoint: "https://github.com/login/oauth/access_token",
    send_resource: false,
    accept_success_errors: true,
}];

#[derive(Deserialize)]
struct Challenge {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    interval: Option<u64>,
}

#[derive(Serialize)]
pub struct DeviceLogin {
    state: String,
    user_code: String,
    verification_uri: String,
    interval: u64,
}

pub enum DevicePollResult {
    Pending(u64),
    Connected {
        server: Box<McpServer>,
        notify_target: Option<DeliveryTarget>,
    },
}

pub(super) struct PendingDevice {
    notify_target: Option<DeliveryTarget>,
    state: String,
    code: String,
    expires: Instant,
    next: Instant,
    interval: u64,
}

pub(super) fn provider(r: &Record) -> Option<&'static DeviceProvider> {
    PROVIDERS.iter().find(|p| {
        r.token_endpoint.as_deref() == Some(p.token_endpoint)
            && r.resource.as_deref() == Some(p.resource)
            && r.manual_client_id.as_deref() == Some(p.client_id)
            && r.manual_client_secret_id.is_none()
    })
}

pub(super) fn failure(reason: &str) -> Failure {
    match reason {
        "bad_refresh_token" | "invalid_grant" | "expired_token" => {
            Failure::Rejected("invalid_grant")
        }
        "incorrect_client_credentials" | "invalid_client" => Failure::Rejected("invalid_client"),
        "authorization_pending" => Failure::Rejected("authorization_pending"),
        "slow_down" => Failure::Rejected("slow_down"),
        "access_denied" => Failure::Rejected("access_denied"),
        _ => Failure::Transient,
    }
}

impl McpService {
    async fn device_record(&self, id: &str) -> Result<(Record, &'static DeviceProvider)> {
        let server = self.get(id).await?;
        let r = self.record(id).await?;
        let provider = PROVIDERS
            .iter()
            .find(|p| {
                server
                    .preset_id
                    .as_deref()
                    .is_none_or(|id| id == p.preset_id)
                    && server.transport == Transport::Http
                    && server.url.as_deref() == Some(p.resource)
                    && r.manual_client_id.as_deref() == Some(p.client_id)
                    && r.manual_client_secret_id.is_none()
                    && r.scopes.is_empty()
            })
            .ok_or_else(|| error("Expected a device flow preset"))?;
        Ok((r, provider))
    }

    pub async fn oauth_device_start(
        &self,
        id: &str,
        notify_target: Option<DeliveryTarget>,
    ) -> Result<DeviceLogin> {
        let _guard = self.oauth.lock(id).await;
        let (_, provider) = self.device_record(id).await?;
        let response = self
            .oauth
            .http
            .post(provider.device_endpoint)
            .header("Accept", "application/json")
            .form(&[("client_id", provider.client_id)])
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|_| network())?;
        let challenge: Challenge = body(response).await?;
        endpoint(&challenge.verification_uri)?;
        let state = Uuid::new_v4().to_string();
        let now = Instant::now();
        let interval = challenge.interval.unwrap_or(5).max(5);
        let mut devices = self.oauth.devices.lock().unwrap();
        devices.retain(|_, p| p.expires > now);
        devices.insert(
            id.into(),
            PendingDevice {
                notify_target,
                state: state.clone(),
                code: challenge.device_code,
                expires: now + Duration::from_secs(challenge.expires_in),
                next: now + Duration::from_secs(interval),
                interval,
            },
        );
        Ok(DeviceLogin {
            state,
            user_code: challenge.user_code,
            verification_uri: challenge.verification_uri,
            interval,
        })
    }

    pub async fn oauth_device_poll(&self, id: &str, state: &str) -> Result<DevicePollResult> {
        let _guard = self.oauth.lock(id).await;
        let mut pending = {
            let mut devices = self.oauth.devices.lock().unwrap();
            let now = Instant::now();
            let p = devices
                .get(id)
                .filter(|p| p.state == state && p.expires > now)
                .ok_or_else(|| error("Invalid or expired device sign-in"))?;
            if now < p.next {
                return Ok(DevicePollResult::Pending(p.interval));
            }
            devices.remove(id).unwrap()
        };
        let (mut r, provider) = self.device_record(id).await?;
        r.resource = Some(provider.resource.into());
        r.authorization_server = Some(provider.issuer.into());
        r.token_endpoint = Some(provider.token_endpoint.into());
        r.token_endpoint_auth_method = Some("none".into());
        r.revocation_endpoint = None;
        match self
            .request_token(
                &r,
                &[
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ("device_code", &pending.code),
                ],
            )
            .await
        {
            Ok(token) => {
                self.finish_login(id, r, token, String::new()).await?;
                Ok(DevicePollResult::Connected {
                    server: Box::new(self.get(id).await?),
                    notify_target: pending.notify_target,
                })
            }
            Err(Failure::Rejected(reason @ ("authorization_pending" | "slow_down"))) => {
                if reason == "slow_down" {
                    pending.interval += 5;
                }
                let delay = pending.interval;
                pending.next = Instant::now() + Duration::from_secs(delay);
                self.oauth
                    .devices
                    .lock()
                    .unwrap()
                    .insert(id.into(), pending);
                Ok(DevicePollResult::Pending(delay))
            }
            Err(Failure::Rejected("access_denied")) => Err(error("device sign-in denied")),
            Err(Failure::Rejected("invalid_grant")) => Err(error("device sign-in expired")),
            Err(_) => Err(error("device sign-in failed")),
        }
    }
}
