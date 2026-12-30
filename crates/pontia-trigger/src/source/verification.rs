use super::{Deserialize, TriggerSecretStore};
use axum::http::HeaderMap;
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

#[derive(Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub(super) enum Encoding {
    #[default]
    Hex,
    Base64,
}

pub(super) type Verified<T> = std::result::Result<T, &'static str>;

fn required<'a>(headers: &'a HeaderMap, key: &str) -> Verified<&'a str> {
    single_value(headers, key)?.ok_or("missing header")
}

pub(super) fn standard_key(secret: &[u8]) -> Verified<Vec<u8>> {
    STANDARD
        .decode(secret.strip_prefix(b"whsec_").unwrap_or(secret))
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or("invalid standard webhook key")
}

pub(super) fn header<'a>(h: &'a HeaderMap, name: &str) -> Verified<Option<&'a str>> {
    let value = single_value(h, name)?;
    // Fetch combines repeated event and delivery identifiers with commas.
    if value.is_some_and(|v| v.contains(',')) {
        return Err("ambiguous header");
    }
    Ok(value)
}

pub(super) fn single_value<'a>(h: &'a HeaderMap, name: &str) -> Verified<Option<&'a str>> {
    let mut values = h.get_all(name).iter();
    let Some(value) = values.next() else {
        return Ok(None);
    };
    let text = value.to_str().map_err(|_| "invalid header")?;
    if values.next().is_some() {
        return Err("ambiguous header");
    }
    Ok((!text.is_empty()).then_some(text))
}

pub(super) fn secret(store: &dyn TriggerSecretStore, name: &str) -> Verified<Vec<u8>> {
    let key = store.read_secret(name).map_err(|_| "secret unavailable")?;
    if key.is_empty() {
        return Err("empty secret");
    }
    Ok(key)
}

pub(super) fn header_token(
    key: &[u8],
    headers: &HeaderMap,
    name: &str,
    prefix: &str,
) -> Verified<()> {
    let token = required(headers, name)?
        .strip_prefix(prefix)
        .ok_or("invalid token")?;
    verify_token(key, token)
}

pub(super) fn basic_auth(password: &[u8], headers: &HeaderMap, username: &str) -> Verified<()> {
    let (_, credentials) = required(headers, "authorization")?
        .split_once(' ')
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Basic"))
        .ok_or("invalid authorization scheme")?;
    let expected = STANDARD.encode([username.as_bytes(), b":", password].concat());
    verify_token(expected.as_bytes(), credentials.trim_start_matches(' '))
}

fn verify_token(key: &[u8], token: &str) -> Verified<()> {
    // Compare fixed-size digests so the comparison cannot short-circuit on secret length.
    bool::from(Sha256::digest(key).ct_eq(&Sha256::digest(token.as_bytes())))
        .then_some(())
        .ok_or("invalid token")
}

pub(super) fn standard_webhooks(
    key: &[u8],
    headers: &HeaderMap,
    body: &[u8],
    now: i64,
    tolerance_sec: u32,
) -> Verified<()> {
    let id = header(headers, "webhook-id")?.ok_or("missing header")?;
    let time = required(headers, "webhook-timestamp")?;
    if now.abs_diff(time.parse().map_err(|_| "invalid timestamp")?) > u64::from(tolerance_sec) {
        return Err("timestamp outside tolerance");
    }
    let mut mac = Hmac::<Sha256>::new_from_slice(key).unwrap();
    mac.update(format!("{id}.{time}.").as_bytes());
    mac.update(body);
    let expected = mac.finalize().into_bytes();
    let signatures = required(headers, "webhook-signature")?;
    if signatures.contains(", ") {
        return Err("ambiguous header");
    }
    let valid = signatures
        .split_ascii_whitespace()
        .filter_map(|part| STANDARD.decode(part.strip_prefix("v1,")?).ok())
        .any(|sig| bool::from(expected.as_slice().ct_eq(&sig)));
    valid.then_some(()).ok_or("invalid signature")
}
pub(super) fn hmac_sha256(
    key: &[u8],
    headers: &HeaderMap,
    body: &[u8],
    name: &str,
    prefix: &str,
    encoding: &Encoding,
) -> Verified<()> {
    let sig = required(headers, name)?
        .strip_prefix(prefix)
        .ok_or("invalid signature prefix")?;
    let decoded = match encoding {
        Encoding::Hex => hex::decode(sig).ok(),
        Encoding::Base64 => STANDARD.decode(sig).ok(),
    }
    .ok_or("invalid signature encoding")?;
    let mut mac = Hmac::<Sha256>::new_from_slice(key).unwrap();
    mac.update(body);
    mac.verify_slice(&decoded).map_err(|_| "invalid signature")
}
