//! Plugin contract.
//!
//! A plugin is described by a manifest and an entrypoint file. Before the host
//! runs anything it checks three things: the declared API version is
//! compatible, the entrypoint hash matches the file on disk, and the manifest
//! signature verifies against a key in the local trust store.
//!
//! DeviceLab never `dlopen`s arbitrary libraries into its own process. This
//! crate verifies identity and integrity; execution belongs to a separate,
//! documented process boundary (planned for a later phase).

use devicelab_common::{canonical_json, sha256_hex};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// API version implemented by this host build.
pub const PLUGIN_API_VERSION: &str = "1.0.0";

/// Signed description of a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    /// Stable reverse-DNS style identifier, e.g. `org.devicelab.cpu-stress`.
    pub id: String,
    pub name: String,
    /// Plugin's own version, semantic versioning.
    pub version: String,
    /// API version the plugin was built against.
    pub api_version: String,
    pub publisher: String,
    /// Relative path of the executable or archive inside the plugin folder.
    pub entrypoint: String,
    /// Lowercase hex SHA-256 of the entrypoint bytes.
    pub entrypoint_sha256: String,
    /// Lowercase hex Ed25519 signature over the canonical manifest without this
    /// field.
    pub signature: String,
}

/// Failure to accept a plugin.
#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("manifest serialisation failed: {0}")]
    Serialise(#[from] serde_json::Error),
    #[error("invalid semantic version: {0}")]
    InvalidVersion(String),
    #[error("plugin API {plugin} is not compatible with host API {host}")]
    IncompatibleApi { plugin: String, host: String },
    #[error("entrypoint hash mismatch: manifest {declared}, file {actual}")]
    EntrypointHashMismatch { declared: String, actual: String },
    #[error("invalid signature encoding")]
    InvalidSignatureEncoding,
    #[error("invalid public key encoding")]
    InvalidKeyEncoding,
    #[error("signature does not verify against any trusted key")]
    UntrustedSignature,
    #[error("manifest is unsigned")]
    Unsigned,
}

/// Encode bytes as lowercase hex.
#[must_use]
pub fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let (pairs, remainder) = text.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    for [high_byte, low_byte] in pairs {
        let high = (*high_byte as char).to_digit(16)?;
        let low = (*low_byte as char).to_digit(16)?;
        out.push(((high << 4) | low) as u8);
    }
    Some(out)
}

/// Bytes that are signed: canonical JSON of the manifest without `signature`.
pub fn signing_bytes(manifest: &PluginManifest) -> Result<Vec<u8>, PluginError> {
    let mut value = serde_json::to_value(manifest)?;
    if let Some(object) = value.as_object_mut() {
        object.remove("signature");
    }
    Ok(canonical_json(&value)?.into_bytes())
}

/// Sign a manifest in place with the supplied Ed25519 key.
pub fn sign_manifest(manifest: &mut PluginManifest, key: &SigningKey) -> Result<(), PluginError> {
    let bytes = signing_bytes(manifest)?;
    manifest.signature = to_hex(&key.sign(&bytes).to_bytes());
    Ok(())
}

/// Host/plugin API compatibility.
///
/// The major version must match exactly and the plugin minor version must not
/// be newer than the host. Patch differences are irrelevant.
pub fn api_compatible(plugin: &str, host: &str) -> Result<bool, PluginError> {
    let plugin = semver::Version::parse(plugin)
        .map_err(|_| PluginError::InvalidVersion(plugin.to_owned()))?;
    let host =
        semver::Version::parse(host).map_err(|_| PluginError::InvalidVersion(host.to_owned()))?;
    Ok(plugin.major == host.major && plugin.minor <= host.minor)
}

/// Local set of publishers the user or administrator trusts.
#[derive(Debug, Clone, Default)]
pub struct TrustStore {
    keys: Vec<VerifyingKey>,
}

impl TrustStore {
    /// Build a trust store from lowercase or uppercase hex Ed25519 public keys.
    pub fn from_hex_keys(keys: &[String]) -> Result<Self, PluginError> {
        let mut parsed = Vec::with_capacity(keys.len());
        for key in keys {
            let bytes = from_hex(key).ok_or(PluginError::InvalidKeyEncoding)?;
            let array: [u8; 32] = bytes
                .try_into()
                .map_err(|_| PluginError::InvalidKeyEncoding)?;
            let verifying =
                VerifyingKey::from_bytes(&array).map_err(|_| PluginError::InvalidKeyEncoding)?;
            parsed.push(verifying);
        }
        Ok(Self { keys: parsed })
    }

    pub fn add_hex_key(&mut self, key: &str) -> Result<(), PluginError> {
        let bytes = from_hex(key).ok_or(PluginError::InvalidKeyEncoding)?;
        let array: [u8; 32] = bytes
            .try_into()
            .map_err(|_| PluginError::InvalidKeyEncoding)?;
        let verifying =
            VerifyingKey::from_bytes(&array).map_err(|_| PluginError::InvalidKeyEncoding)?;
        self.keys.push(verifying);
        Ok(())
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Verify a manifest against the entrypoint bytes on disk.
    pub fn verify(
        &self,
        manifest: &PluginManifest,
        entrypoint_bytes: &[u8],
    ) -> Result<(), PluginError> {
        if !api_compatible(&manifest.api_version, PLUGIN_API_VERSION)? {
            return Err(PluginError::IncompatibleApi {
                plugin: manifest.api_version.clone(),
                host: PLUGIN_API_VERSION.to_owned(),
            });
        }

        let actual = sha256_hex(entrypoint_bytes);
        if actual != manifest.entrypoint_sha256 {
            return Err(PluginError::EntrypointHashMismatch {
                declared: manifest.entrypoint_sha256.clone(),
                actual,
            });
        }

        if manifest.signature.is_empty() {
            return Err(PluginError::Unsigned);
        }
        let signature_bytes =
            from_hex(&manifest.signature).ok_or(PluginError::InvalidSignatureEncoding)?;
        let signature_array: [u8; 64] = signature_bytes
            .try_into()
            .map_err(|_| PluginError::InvalidSignatureEncoding)?;
        let signature = Signature::from_bytes(&signature_array);

        let payload = signing_bytes(manifest)?;
        for key in &self.keys {
            if key.verify(&payload, &signature).is_ok() {
                return Ok(());
            }
        }
        Err(PluginError::UntrustedSignature)
    }

    /// Hash of a public key, shown in audit logs instead of the key itself.
    #[must_use]
    pub fn key_fingerprint(key: &VerifyingKey) -> String {
        let digest = Sha256::digest(key.as_bytes());
        to_hex(&digest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(entrypoint: &str, api: &str) -> PluginManifest {
        PluginManifest {
            id: "org.devicelab.test".into(),
            name: "Test plugin".into(),
            version: "0.1.0".into(),
            api_version: api.into(),
            publisher: "DeviceLab".into(),
            entrypoint: "bin/plugin".into(),
            entrypoint_sha256: sha256_hex(entrypoint.as_bytes()),
            signature: String::new(),
        }
    }

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }

    #[test]
    fn signed_manifest_verifies() {
        let key = key();
        let mut manifest = manifest("plugin-bytes", PLUGIN_API_VERSION);
        sign_manifest(&mut manifest, &key).unwrap();
        let store = TrustStore::from_hex_keys(&[to_hex(key.verifying_key().as_bytes())]).unwrap();
        assert!(store.verify(&manifest, b"plugin-bytes").is_ok());
    }

    #[test]
    fn tampered_manifest_is_rejected() {
        let key = key();
        let mut manifest = manifest("plugin-bytes", PLUGIN_API_VERSION);
        sign_manifest(&mut manifest, &key).unwrap();
        let store = TrustStore::from_hex_keys(&[to_hex(key.verifying_key().as_bytes())]).unwrap();
        manifest.name = "Evil plugin".into();
        assert!(matches!(
            store.verify(&manifest, b"plugin-bytes"),
            Err(PluginError::UntrustedSignature)
        ));
    }

    #[test]
    fn tampered_entrypoint_is_rejected() {
        let key = key();
        let mut manifest = manifest("plugin-bytes", PLUGIN_API_VERSION);
        sign_manifest(&mut manifest, &key).unwrap();
        let store = TrustStore::from_hex_keys(&[to_hex(key.verifying_key().as_bytes())]).unwrap();
        assert!(matches!(
            store.verify(&manifest, b"other-bytes"),
            Err(PluginError::EntrypointHashMismatch { .. })
        ));
    }

    #[test]
    fn unsigned_manifest_is_rejected() {
        let store = TrustStore::default();
        let manifest = manifest("plugin-bytes", PLUGIN_API_VERSION);
        assert!(matches!(
            store.verify(&manifest, b"plugin-bytes"),
            Err(PluginError::Unsigned)
        ));
    }

    #[test]
    fn wrong_key_is_rejected() {
        let mut manifest = manifest("plugin-bytes", PLUGIN_API_VERSION);
        sign_manifest(&mut manifest, &key()).unwrap();
        let other = SigningKey::from_bytes(&[9u8; 32]);
        let store = TrustStore::from_hex_keys(&[to_hex(other.verifying_key().as_bytes())]).unwrap();
        assert!(matches!(
            store.verify(&manifest, b"plugin-bytes"),
            Err(PluginError::UntrustedSignature)
        ));
    }

    #[test]
    fn incompatible_api_is_rejected_before_signature() {
        let key = key();
        let mut manifest = manifest("plugin-bytes", "2.0.0");
        sign_manifest(&mut manifest, &key).unwrap();
        let store = TrustStore::from_hex_keys(&[to_hex(key.verifying_key().as_bytes())]).unwrap();
        assert!(matches!(
            store.verify(&manifest, b"plugin-bytes"),
            Err(PluginError::IncompatibleApi { .. })
        ));
    }

    #[test]
    fn api_compatibility_rules() {
        assert!(api_compatible("1.0.0", "1.0.0").unwrap());
        assert!(api_compatible("1.0.9", "1.0.0").unwrap());
        assert!(!api_compatible("1.1.0", "1.0.0").unwrap());
        assert!(!api_compatible("2.0.0", "1.0.0").unwrap());
        assert!(api_compatible("bad-version", "1.0.0").is_err());
    }

    #[test]
    fn hex_round_trip() {
        let bytes = [0u8, 1, 15, 16, 255];
        assert_eq!(from_hex(&to_hex(&bytes)).unwrap(), bytes.to_vec());
        assert!(from_hex("abc").is_none());
        assert!(from_hex("zz").is_none());
    }
}
