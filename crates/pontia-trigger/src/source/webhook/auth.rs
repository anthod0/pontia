use super::*;
use crate::source::verification::{self, Encoding, Verified, standard_key};
#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Auth {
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
            Self::HmacSha256 { secret_name, .. } | Self::StandardWebhooks { secret_name, .. } => {
                secret_name
            }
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
        let valid = match self {
            Self::HmacSha256 {
                header: Some(h), ..
            } => axum::http::HeaderName::from_bytes(h.as_bytes())
                .is_ok_and(|name| pontia_tunnel::protocol::webhook_header_allowed(&name)),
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
