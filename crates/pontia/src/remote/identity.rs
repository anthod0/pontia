use std::{fs, io::ErrorKind, path::Path};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use pontia_core::private_fs::atomic_write;
use pontia_e2e::DeviceIdentity;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use uuid::Uuid;
use x25519_dalek::{PublicKey as X25519PublicKey, StaticSecret};

use super::Device;
use super::registration_api::{E2eConfig, RegistrationApi};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct StoredIdentity {
    device_id: String,
    key_version: u64,
    private_key: String,
    capability_verification_key: String,
}

pub(super) fn stored_identity_matches_for_status(
    path: &Path,
    device: &Device,
) -> Result<bool, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("failed to read {}: {error}", path.display())),
    };
    let Ok(identity) = serde_json::from_slice::<StoredIdentity>(&bytes) else {
        return Ok(false);
    };
    Ok(identity_matches(&identity, device).unwrap_or(false))
}

pub(super) async fn register_new_identity(
    api: &RegistrationApi<'_>,
    home: &Path,
    device_id: &str,
    name: &str,
    edge_id: &str,
    e2e_config: &E2eConfig,
) -> Result<Device, String> {
    let pending = generate_identity(device_id, 1, e2e_config.capability_verification_key.clone())?;
    let public_key = identity_public_key(&pending)?;
    let proof = identity_proof(&pending, &e2e_config.registration_proof_public_key)?;
    let device = api
        .register_device(device_id, name, edge_id, &public_key, 1, &proof)
        .await?;
    let stored = StoredIdentity {
        capability_verification_key: device.capability_verification_key.clone(),
        ..pending
    };
    write_identity(&home.join("e2e-identity.json"), &stored)?;
    Ok(device)
}

fn generate_identity(
    device_id: &str,
    key_version: u64,
    trust_key: String,
) -> Result<StoredIdentity, String> {
    let id = Uuid::parse_str(device_id).map_err(|_| "invalid device ID".to_string())?;
    let identity = DeviceIdentity::generate(*id.as_bytes(), key_version)
        .map_err(|error| format!("failed to generate device identity: {error}"))?;
    Ok(StoredIdentity {
        device_id: device_id.to_string(),
        key_version,
        private_key: URL_SAFE_NO_PAD.encode(identity.private_bytes()),
        capability_verification_key: trust_key,
    })
}

fn identity_public_key(stored: &StoredIdentity) -> Result<String, String> {
    let id = Uuid::parse_str(&stored.device_id)
        .map_err(|_| "invalid stored device identity".to_string())?;
    let private = URL_SAFE_NO_PAD
        .decode(&stored.private_key)
        .map_err(|_| "invalid stored device identity".to_string())?;
    let identity = DeviceIdentity::from_private_bytes(*id.as_bytes(), stored.key_version, &private)
        .map_err(|_| "invalid stored device identity".to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(identity.public_key()))
}

fn identity_proof(identity: &StoredIdentity, cloud_public_key: &str) -> Result<String, String> {
    let private: [u8; 32] = URL_SAFE_NO_PAD
        .decode(&identity.private_key)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| "invalid stored device identity".to_string())?;
    let cloud_public: [u8; 32] = URL_SAFE_NO_PAD
        .decode(cloud_public_key)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| "Cloud returned an invalid registration proof key".to_string())?;
    let public = identity_public_key(identity)?;
    let public_bytes = URL_SAFE_NO_PAD.decode(public).unwrap();
    let shared = StaticSecret::from(private).diffie_hellman(&X25519PublicKey::from(cloud_public));
    let mut key = [0_u8; 32];
    Hkdf::<Sha256>::new(None, shared.as_bytes())
        .expand(b"pontia-device-key-registration-v1\0", &mut key)
        .map_err(|_| "failed to derive device key proof".to_string())?;
    let mut message = identity.device_id.as_bytes().to_vec();
    message.push(0);
    message.extend_from_slice(&identity.key_version.to_be_bytes());
    message.extend_from_slice(&public_bytes);
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).unwrap();
    mac.update(&message);
    Ok(URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes()))
}

fn read_identity(path: &Path) -> Result<Option<StoredIdentity>, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("failed to read {}: {error}", path.display())),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| format!("invalid device identity in {}", path.display()))
}

fn write_identity(path: &Path, identity: &StoredIdentity) -> Result<(), String> {
    let mut bytes = serde_json::to_vec_pretty(identity)
        .map_err(|error| format!("failed to serialize device identity: {error}"))?;
    bytes.push(b'\n');
    atomic_write(path, &bytes)
}

pub(super) fn stored_identity_matches(path: &Path, device: &Device) -> Result<bool, String> {
    let Some(identity) = read_identity(path)? else {
        return Ok(false);
    };
    identity_matches(&identity, device)
}

fn identity_matches(identity: &StoredIdentity, device: &Device) -> Result<bool, String> {
    Ok(identity.device_id == device.id
        && identity.key_version == device.e2e_key_version
        && identity.capability_verification_key == device.capability_verification_key
        && identity_public_key(identity)? == device.e2e_public_key)
}

pub(super) async fn rotate_registered_identity(
    api: &RegistrationApi<'_>,
    path: &Path,
    device: Device,
    config: &E2eConfig,
) -> Result<Device, String> {
    let key_version = device
        .e2e_key_version
        .checked_add(1)
        .ok_or_else(|| "device identity key version is exhausted".to_string())?;
    let pending = generate_identity(
        &device.id,
        key_version,
        config.capability_verification_key.clone(),
    )?;
    let public_key = identity_public_key(&pending)?;
    let proof = identity_proof(&pending, &config.registration_proof_public_key)?;
    write_identity(path, &pending)?;
    api.register_device(
        &device.id,
        &device.name,
        device.edge_selection(),
        &public_key,
        key_version,
        &proof,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::super::EdgeMode;
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn status_detects_every_local_identity_inconsistency() {
        let root = tempdir().unwrap();
        let path = root.path().join("e2e-identity.json");
        let trust_key = URL_SAFE_NO_PAD.encode([3_u8; 32]);
        let identity =
            generate_identity("0195e7c1-1b22-7c33-9d44-123456789abc", 2, trust_key.clone())
                .unwrap();
        let public_key = identity_public_key(&identity).unwrap();
        write_identity(&path, &identity).unwrap();
        let device = Device {
            id: identity.device_id.clone(),
            handle: "office-mac".to_string(),
            name: "Office Mac".to_string(),
            edge_id: "0195e7c2-1b22-7c33-9d44-123456789abc".to_string(),
            edge_name: "Tokyo".to_string(),
            edge_mode: EdgeMode::Fixed,
            e2e_public_key: public_key,
            e2e_key_version: 2,
            capability_verification_key: trust_key,
        };

        assert!(stored_identity_matches_for_status(&path, &device).unwrap());

        let missing = root.path().join("missing.json");
        assert!(!stored_identity_matches_for_status(&missing, &device).unwrap());

        let mut changed = device;
        changed.id = "0195e7c3-1b22-7c33-9d44-123456789abc".to_string();
        assert!(!stored_identity_matches_for_status(&path, &changed).unwrap());
        changed.id = identity.device_id.clone();
        changed.e2e_key_version = 3;
        assert!(!stored_identity_matches_for_status(&path, &changed).unwrap());
        changed.e2e_key_version = 2;
        changed.e2e_public_key = URL_SAFE_NO_PAD.encode([4_u8; 32]);
        assert!(!stored_identity_matches_for_status(&path, &changed).unwrap());
        changed.e2e_public_key = identity_public_key(&identity).unwrap();
        changed.capability_verification_key = URL_SAFE_NO_PAD.encode([5_u8; 32]);
        assert!(!stored_identity_matches_for_status(&path, &changed).unwrap());
    }
}
