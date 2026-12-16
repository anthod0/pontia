use super::*;
use crate::mcp::Transport;
use tokens::Failure;

const CLIENT: &str = "Iv23li3leWV0mYoLs0ES";
const RESOURCE: &str = "https://api.githubcopilot.com/mcp/";
const TOKEN: &str = "https://github.com/login/oauth/access_token";

#[derive(Deserialize)]
struct Challenge {
    device_code: String,
    user_code: String,
    expires_in: u64,
    interval: u64,
}

#[derive(Serialize)]
pub struct DeviceLogin {
    state: String,
    user_code: String,
    interval: u64,
}

pub(super) struct PendingDevice {
    state: String,
    code: String,
    expires: Instant,
    next: Instant,
    interval: u64,
}

pub(super) fn is_preset(r: &Record) -> bool {
    r.token_endpoint.as_deref() == Some(TOKEN)
        && r.resource.as_deref() == Some(RESOURCE)
        && r.manual_client_id.as_deref() == Some(CLIENT)
        && r.manual_client_secret_id.is_none()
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
    async fn github_record(&self, id: &str) -> Result<Record> {
        let server = self.get(id).await?;
        let r = self.record(id).await?;
        if server.transport != Transport::Http
            || server.url.as_deref() != Some(RESOURCE)
            || r.manual_client_id.as_deref() != Some(CLIENT)
            || r.manual_client_secret_id.is_some()
            || !r.scopes.is_empty()
        {
            return Err(error("Expected the GitHub MCP preset"));
        }
        Ok(r)
    }

    pub async fn oauth_device_start(&self, id: &str) -> Result<DeviceLogin> {
        let _guard = self.oauth.lock(id).await;
        self.github_record(id).await?;
        let response = self
            .oauth
            .http
            .post("https://github.com/login/device/code")
            .header("Accept", "application/json")
            .form(&[("client_id", CLIENT)])
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|_| network())?;
        let challenge: Challenge = body(response).await?;
        let state = Uuid::new_v4().to_string();
        let now = Instant::now();
        let interval = challenge.interval.max(5);
        let mut devices = self.oauth.devices.lock().unwrap();
        devices.retain(|_, p| p.expires > now);
        devices.insert(
            id.into(),
            PendingDevice {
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
            interval,
        })
    }

    // A delay means the dashboard should poll again. None means the tokens are saved.
    pub async fn oauth_device_poll(&self, id: &str, state: &str) -> Result<Option<u64>> {
        let _guard = self.oauth.lock(id).await;
        let mut pending = {
            let mut devices = self.oauth.devices.lock().unwrap();
            let now = Instant::now();
            let p = devices
                .get(id)
                .filter(|p| p.state == state && p.expires > now)
                .ok_or_else(|| error("Invalid or expired GitHub sign-in"))?;
            if now < p.next {
                return Ok(Some(p.interval));
            }
            devices.remove(id).unwrap()
        };
        let mut r = self.github_record(id).await?;
        r.resource = Some(RESOURCE.into());
        r.authorization_server = Some("https://github.com/login/oauth".into());
        r.token_endpoint = Some(TOKEN.into());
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
                Ok(None)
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
                Ok(Some(delay))
            }
            Err(Failure::Rejected("access_denied")) => Err(error("GitHub sign-in denied")),
            Err(Failure::Rejected("invalid_grant")) => Err(error("GitHub sign-in expired")),
            Err(_) => Err(error("GitHub sign-in failed")),
        }
    }
}
