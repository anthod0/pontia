use super::*;
use crate::source::verification::{self, Encoding, Verified, standard_key};
#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Auth {
    #[serde(rename = "basic_auth")]
    Basic {
        username: String,
        secret_name: String,
    },
    HeaderToken {
        secret_name: String,
        header: Option<String>,
        prefix: Option<String>,
    },
    HmacSha256 {
        secret_name: String,
        header: Option<String>,
        prefix: Option<String>,
        #[serde(default)]
        encoding: Encoding,
    },
    StandardWebhooks {
        secret_name: String,
        tolerance_sec: Option<u32>,
    },
}

impl Auth {
    fn secret_name(&self) -> &str {
        match self {
            Self::Basic { secret_name, .. }
            | Self::HeaderToken { secret_name, .. }
            | Self::HmacSha256 { secret_name, .. }
            | Self::StandardWebhooks { secret_name, .. } => secret_name,
        }
    }
    fn secret(&self, store: Option<&dyn TriggerSecretStore>) -> Verified<Vec<u8>> {
        let key = verification::secret(store.ok_or("missing secret store")?, self.secret_name())?;
        if matches!(self, Self::StandardWebhooks { .. }) {
            return standard_key(&key);
        }
        Ok(key)
    }
    pub(super) fn validate(&self, store: Option<&dyn TriggerSecretStore>) -> Result<()> {
        if let Self::Basic { username, .. } = self
            && (username.is_empty()
                || username.contains(':')
                || username.chars().any(char::is_control))
        {
            return Err(Error::Domain("invalid basic auth username".into()));
        }
        let valid = match self {
            Self::HmacSha256 {
                header: Some(h), ..
            }
            | Self::HeaderToken {
                header: Some(h), ..
            } => axum::http::HeaderName::from_bytes(h.as_bytes()).is_ok_and(|name| {
                pontia_tunnel::protocol::webhook_header_allowed(&name)
                    && match self {
                        Self::HmacSha256 { .. } => name != axum::http::header::AUTHORIZATION,
                        // Never put a static credential in event metadata or dedup keys.
                        _ => !matches!(
                            name.as_str(),
                            "x-webhook-event"
                                | "x-gitlab-event"
                                | "x-webhook-delivery"
                                | "webhook-id"
                                | "x-gitlab-event-uuid"
                                | "content-type"
                                | "content-encoding"
                        ),
                    }
            }),
            _ => true,
        };
        if !valid {
            return Err(Error::Domain("invalid authentication header".into()));
        }
        if !self.secret_name().is_empty() {
            self.secret(store).map_err(|e| Error::Domain(e.into()))?;
        }
        Ok(())
    }
    pub(crate) fn verify(
        &self,
        store: Option<&dyn TriggerSecretStore>,
        headers: &HeaderMap,
        body: &[u8],
        now: i64,
    ) -> Verified<()> {
        let key = self.secret(store)?;
        match self {
            Self::Basic { username, .. } => verification::basic_auth(&key, headers, username),
            Self::HeaderToken { header, prefix, .. } => verification::header_token(
                &key,
                headers,
                header.as_deref().unwrap_or("x-webhook-token"),
                prefix.as_deref().unwrap_or_default(),
            ),
            Self::StandardWebhooks { tolerance_sec, .. } => verification::standard_webhooks(
                &key,
                headers,
                body,
                now,
                tolerance_sec.unwrap_or(300),
            ),
            Self::HmacSha256 {
                header,
                prefix,
                encoding,
                ..
            } => verification::hmac_sha256(
                &key,
                headers,
                body,
                header.as_deref().unwrap_or("x-webhook-signature-256"),
                prefix.as_deref().unwrap_or("sha256="),
                encoding,
            ),
        }
    }
}
