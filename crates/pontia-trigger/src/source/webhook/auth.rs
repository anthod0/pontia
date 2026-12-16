use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use subtle::ConstantTimeEq;

#[derive(Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    #[default]
    Hex,
    Base64,
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Auth {
    GithubHmacSha256 {
        secret_name: String,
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
    StaticToken {
        secret_name: String,
        header: Option<String>,
    },
    None {},
}

type Verified<T> = std::result::Result<T, &'static str>;

fn required<'a>(headers: &'a HeaderMap, key: &str) -> Verified<&'a str> {
    if headers.get_all(key).iter().count() > 1 {
        return Err("ambiguous header");
    }
    header(headers, key).ok_or("missing header")
}

fn standard_key(secret: &[u8]) -> Verified<Vec<u8>> {
    STANDARD
        .decode(secret.strip_prefix(b"whsec_").unwrap_or(secret))
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or("invalid standard webhook key")
}

impl Auth {
    fn secret(&self, store: Option<&dyn TriggerSecretStore>) -> Verified<Vec<u8>> {
        let name = match self {
            Self::None {} => return Ok(vec![]),
            Self::GithubHmacSha256 { secret_name }
            | Self::HmacSha256 { secret_name, .. }
            | Self::StandardWebhooks { secret_name, .. }
            | Self::StaticToken { secret_name, .. } => secret_name,
        };
        let mut key = store
            .ok_or("missing secret store")?
            .read_secret(name)
            .map_err(|_| "secret unavailable")?;
        if matches!(self, Self::GithubHmacSha256 { .. }) {
            while matches!(key.last(), Some(b'\r' | b'\n')) {
                key.pop();
            }
        }
        if key.is_empty() {
            return Err("empty secret");
        }
        if matches!(self, Self::StandardWebhooks { .. }) {
            return standard_key(&key);
        }
        Ok(key)
    }
    pub(super) fn validate(&self, store: Option<&dyn TriggerSecretStore>) -> Result<()> {
        let valid = match self {
            Self::StaticToken {
                header: Some(h), ..
            } => matches!(h.as_str(), "x-webhook-secret" | "x-gitlab-token"),
            Self::HmacSha256 {
                header: Some(h), ..
            } => matches!(
                h.as_str(),
                "x-webhook-signature-256" | "x-hub-signature-256"
            ),
            _ => true,
        };
        if !valid {
            return Err(Error::Domain("invalid authentication header".into()));
        }
        self.secret(store).map_err(|e| Error::Domain(e.into()))?;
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
        let valid = match self {
            Self::None {} => true,
            Self::StaticToken { header, .. } => {
                let value = required(headers, header.as_deref().unwrap_or("x-webhook-secret"))?;
                Sha256::digest(value.as_bytes())
                    .ct_eq(&Sha256::digest(key))
                    .into()
            }
            Self::StandardWebhooks { tolerance_sec, .. } => {
                let id = required(headers, "webhook-id")?;
                let time = required(headers, "webhook-timestamp")?;
                if now.abs_diff(time.parse().map_err(|_| "invalid timestamp")?)
                    > u64::from(tolerance_sec.unwrap_or(300))
                {
                    return Err("timestamp outside tolerance");
                }
                let mut mac = Hmac::<Sha256>::new_from_slice(&key).unwrap();
                mac.update(format!("{id}.{time}.").as_bytes());
                mac.update(body);
                let expected = mac.finalize().into_bytes();
                required(headers, "webhook-signature")?
                    .split_ascii_whitespace()
                    .filter_map(|part| STANDARD.decode(part.strip_prefix("v1,")?).ok())
                    .any(|sig| bool::from(expected.as_slice().ct_eq(&sig)))
            }
            Self::GithubHmacSha256 { .. } | Self::HmacSha256 { .. } => {
                let (name, prefix, encoding) = match self {
                    Self::HmacSha256 {
                        header,
                        prefix,
                        encoding,
                        ..
                    } => (
                        header.as_deref().unwrap_or("x-webhook-signature-256"),
                        prefix.as_deref().unwrap_or("sha256="),
                        encoding,
                    ),
                    _ => ("x-hub-signature-256", "sha256=", &Encoding::Hex),
                };
                let sig = required(headers, name)?
                    .strip_prefix(prefix)
                    .ok_or("invalid signature prefix")?;
                let decoded = match encoding {
                    Encoding::Hex => hex::decode(sig).ok(),
                    Encoding::Base64 => STANDARD.decode(sig).ok(),
                }
                .ok_or("invalid signature encoding")?;
                let mut mac = Hmac::<Sha256>::new_from_slice(&key).unwrap();
                mac.update(body);
                mac.verify_slice(&decoded).is_ok()
            }
        };
        valid.then_some(()).ok_or("invalid signature")
    }
}
