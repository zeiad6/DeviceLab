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
    /// Capabilities the plugin declares it needs, e.g. `measurement.read`.
    ///
    /// Absent or empty means the plugin requests, and receives, **nothing**
    /// (default-deny). An empty list is omitted from the signed bytes, so a
    /// manifest signed before capability support existed still verifies; a
    /// non-empty list is covered by the signature and cannot be edited by a
    /// third party.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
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
    #[error("unknown capability kind: {0}")]
    UnknownCapability(String),
    #[error("malformed capability declaration: {0}")]
    MalformedCapability(String),
    #[error("capability string is longer than {max} bytes")]
    CapabilityTooLong { raw: String, max: usize },
    #[error("manifest declares {found} capabilities, at most {max} are allowed")]
    TooManyCapabilities { found: usize, max: usize },
    #[error("capability is not granted by host policy: {0}")]
    CapabilityNotGranted(String),
}

/// Maximum length of one capability string, in bytes.
pub const MAX_CAPABILITY_LEN: usize = 128;
/// Maximum number of capabilities a single manifest may declare.
pub const MAX_CAPABILITIES: usize = 16;
/// Maximum length of a scoped capability value (e.g. a filesystem path).
pub const MAX_CAPABILITY_VALUE_LEN: usize = 96;

/// A capability the host understands and can grant to a plugin.
///
/// The set is closed on purpose: a string this build does not parse is an
/// error, not an open-ended grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Capability {
    /// Read one relative path inside the plugin's own folder.
    FilesystemRead(String),
    /// Local network access.
    Network,
    /// Spawn or observe operating-system processes.
    Process,
    /// Read the measurement plane (probes, sensors, device data).
    MeasurementRead,
}

impl Capability {
    /// Parse one strict capability string.
    ///
    /// Grammar: `<kind>` or `filesystem.read:<relative-path>`. The kind is
    /// lowercase ASCII; only `filesystem.read` accepts a scope. A scope must be
    /// a relative POSIX path with no `.` or `..` component, no leading `/`, no
    /// backslash, no NUL and no control characters, because it is later joined
    /// onto a base directory by the caller.
    pub fn parse(raw: &str) -> Result<Self, PluginError> {
        if raw.is_empty() {
            return Err(PluginError::MalformedCapability(String::new()));
        }
        if raw.len() > MAX_CAPABILITY_LEN {
            return Err(PluginError::CapabilityTooLong {
                raw: raw.to_owned(),
                max: MAX_CAPABILITY_LEN,
            });
        }
        if raw
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte == b' ' || byte == b'\\' || byte == 0x7f)
        {
            return Err(PluginError::MalformedCapability(raw.to_owned()));
        }
        let (kind, scope) = match raw.split_once(':') {
            Some((kind, scope)) => (kind, Some(scope)),
            None => (raw, None),
        };
        match kind {
            "measurement.read" | "network" | "process" => {
                if scope.is_some() {
                    return Err(PluginError::MalformedCapability(raw.to_owned()));
                }
                match kind {
                    "measurement.read" => Ok(Self::MeasurementRead),
                    "network" => Ok(Self::Network),
                    _ => Ok(Self::Process),
                }
            }
            "filesystem.read" => {
                let scope =
                    scope.ok_or_else(|| PluginError::MalformedCapability(raw.to_owned()))?;
                if scope.is_empty() || scope.len() > MAX_CAPABILITY_VALUE_LEN {
                    return Err(PluginError::MalformedCapability(raw.to_owned()));
                }
                if scope.starts_with('/') || scope.contains("//") || scope.ends_with('/') {
                    return Err(PluginError::MalformedCapability(raw.to_owned()));
                }
                for part in scope.split('/') {
                    if part.is_empty() || part == "." || part == ".." {
                        return Err(PluginError::MalformedCapability(raw.to_owned()));
                    }
                }
                Ok(Self::FilesystemRead(scope.to_owned()))
            }
            _ => Err(PluginError::UnknownCapability(raw.to_owned())),
        }
    }

    /// Canonical string form, stable enough to log and re-parse.
    #[must_use]
    pub fn as_str(&self) -> String {
        match self {
            Self::FilesystemRead(path) => format!("filesystem.read:{path}"),
            Self::Network => "network".to_owned(),
            Self::Process => "process".to_owned(),
            Self::MeasurementRead => "measurement.read".to_owned(),
        }
    }
}

impl std::fmt::Display for Capability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.as_str())
    }
}

/// Host-side grant policy. Defaults to granting nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapabilityPolicy {
    granted: Vec<Capability>,
}

impl CapabilityPolicy {
    /// Build a policy from capability strings, e.g. `["measurement.read"]`.
    ///
    /// # Errors
    ///
    /// Returns an error when a grant string does not parse.
    pub fn from_specs(specs: &[String]) -> Result<Self, PluginError> {
        let mut granted = Vec::with_capacity(specs.len());
        for spec in specs {
            granted.push(Capability::parse(spec)?);
        }
        Ok(Self { granted })
    }

    /// Add one grant.
    pub fn grant(&mut self, capability: Capability) {
        if !self.granted.contains(&capability) {
            self.granted.push(capability);
        }
    }

    /// Whether one capability is granted.
    #[must_use]
    pub fn grants(&self, capability: &Capability) -> bool {
        self.granted.contains(capability)
    }

    /// The granted set, for audit output.
    #[must_use]
    pub fn granted(&self) -> &[Capability] {
        &self.granted
    }
}

/// Parse and validate every capability a manifest declares.
///
/// # Errors
///
/// Returns an error when a declaration is unknown, malformed, oversized, or
/// when the manifest declares more than [`MAX_CAPABILITIES`] capabilities. An
/// empty list is valid and grants nothing.
pub fn parse_capabilities(declared: &[String]) -> Result<Vec<Capability>, PluginError> {
    if declared.len() > MAX_CAPABILITIES {
        return Err(PluginError::TooManyCapabilities {
            found: declared.len(),
            max: MAX_CAPABILITIES,
        });
    }
    let mut parsed = Vec::with_capacity(declared.len());
    for raw in declared {
        parsed.push(Capability::parse(raw)?);
    }
    Ok(parsed)
}

/// Capabilities a manifest may actually use under a host policy.
///
/// Fail-closed: a declared capability the policy does not grant is an error,
/// so a plugin can never be used with a capability its publisher did not sign
/// for, and signing never escalates past policy.
///
/// # Errors
///
/// Returns an error when a declaration is invalid or a declared capability is
/// not granted.
pub fn granted_capabilities(
    manifest: &PluginManifest,
    policy: &CapabilityPolicy,
) -> Result<Vec<Capability>, PluginError> {
    let declared = parse_capabilities(&manifest.capabilities)?;
    let mut granted = Vec::with_capacity(declared.len());
    for capability in declared {
        if !policy.grants(&capability) {
            return Err(PluginError::CapabilityNotGranted(capability.as_str()));
        }
        granted.push(capability);
    }
    Ok(granted)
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

    /// Verify a manifest and its entrypoint, then apply a capability policy.
    ///
    /// Order is deliberate and unmovable: API compatibility first, entrypoint
    /// hash second, signature third, capabilities last. A manifest that fails
    /// any earlier check never reaches the capability stage, so an unsigned or
    /// stale plugin cannot be "fixed up" by editing its capability list.
    ///
    /// # Errors
    ///
    /// Returns the first failure in that order, including
    /// [`PluginError::CapabilityNotGranted`].
    pub fn verify_with_capabilities(
        &self,
        manifest: &PluginManifest,
        entrypoint_bytes: &[u8],
        policy: &CapabilityPolicy,
    ) -> Result<Vec<Capability>, PluginError> {
        self.verify(manifest, entrypoint_bytes)?;
        granted_capabilities(manifest, policy)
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
            capabilities: Vec::new(),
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

    fn signed_no_capabilities(key: &SigningKey, entrypoint: &str) -> PluginManifest {
        let mut manifest = manifest(entrypoint, PLUGIN_API_VERSION);
        sign_manifest(&mut manifest, key).unwrap();
        manifest
    }

    /// A manifest that predates the capability field: JSON without
    /// `capabilities`, signed over the canonical bytes of the old shape.
    fn legacy_signed_manifest(key: &SigningKey, entrypoint: &str) -> PluginManifest {
        let mut document = serde_json::json!({
            "id": "org.devicelab.legacy",
            "name": "Legacy plugin",
            "version": "0.1.0",
            "api_version": PLUGIN_API_VERSION,
            "publisher": "DeviceLab",
            "entrypoint": "bin/plugin",
            "entrypoint_sha256": sha256_hex(entrypoint.as_bytes()),
        });
        let payload = canonical_json(&document).unwrap();
        let signature = to_hex(&key.sign(payload.as_bytes()).to_bytes());
        document
            .as_object_mut()
            .unwrap()
            .insert("signature".to_owned(), serde_json::json!(signature));
        serde_json::from_str(&document.to_string()).unwrap()
    }

    #[test]
    fn legacy_manifest_without_capabilities_still_verifies() {
        let key = key();
        let manifest = legacy_signed_manifest(&key, "plugin-bytes");
        assert!(manifest.capabilities.is_empty());
        let store = TrustStore::from_hex_keys(&[to_hex(key.verifying_key().as_bytes())]).unwrap();
        assert!(store.verify(&manifest, b"plugin-bytes").is_ok());
    }

    #[test]
    fn legacy_manifest_gains_no_capabilities_by_default() {
        let manifest = legacy_signed_manifest(&key(), "plugin-bytes");
        let policy = CapabilityPolicy::default();
        assert!(granted_capabilities(&manifest, &policy).unwrap().is_empty());
    }

    #[test]
    fn declared_capabilities_are_covered_by_the_signature() {
        let key = key();
        let mut manifest = signed_no_capabilities(&key, "plugin-bytes");
        let store = TrustStore::from_hex_keys(&[to_hex(key.verifying_key().as_bytes())]).unwrap();
        assert!(store.verify(&manifest, b"plugin-bytes").is_ok());

        manifest.capabilities.push("process".to_owned());
        assert!(matches!(
            store.verify(&manifest, b"plugin-bytes"),
            Err(PluginError::UntrustedSignature)
        ));
    }

    #[test]
    fn signed_capability_list_verifies_and_grants() {
        let key = key();
        let mut manifest = signed_no_capabilities(&key, "plugin-bytes");
        manifest
            .capabilities
            .extend(["measurement.read".to_owned(), "network".to_owned()]);
        sign_manifest(&mut manifest, &key).unwrap();
        let store = TrustStore::from_hex_keys(&[to_hex(key.verifying_key().as_bytes())]).unwrap();
        let policy =
            CapabilityPolicy::from_specs(&["measurement.read".to_owned(), "network".to_owned()])
                .unwrap();
        let granted = store
            .verify_with_capabilities(&manifest, b"plugin-bytes", &policy)
            .unwrap();
        assert_eq!(
            granted,
            vec![Capability::MeasurementRead, Capability::Network]
        );

        manifest.capabilities.push("process".to_owned());
        assert!(matches!(
            store.verify(&manifest, b"plugin-bytes"),
            Err(PluginError::UntrustedSignature)
        ));
    }

    #[test]
    fn declared_capability_not_granted_is_rejected() {
        let key = key();
        let mut manifest = signed_no_capabilities(&key, "plugin-bytes");
        manifest.capabilities.push("network".to_owned());
        sign_manifest(&mut manifest, &key).unwrap();
        let store = TrustStore::from_hex_keys(&[to_hex(key.verifying_key().as_bytes())]).unwrap();
        assert!(matches!(
            store.verify_with_capabilities(
                &manifest,
                b"plugin-bytes",
                &CapabilityPolicy::default()
            ),
            Err(PluginError::CapabilityNotGranted(_))
        ));
    }

    #[test]
    fn capability_strings_round_trip() {
        for raw in [
            "measurement.read",
            "network",
            "process",
            "filesystem.read:data/config.toml",
        ] {
            let parsed = Capability::parse(raw).unwrap();
            assert_eq!(parsed.as_str(), raw);
            assert_eq!(parsed, Capability::parse(&parsed.as_str()).unwrap());
        }
    }

    #[test]
    fn unknown_capability_kind_is_rejected() {
        for raw in [
            "filesystem.write:logs",
            "camera",
            "Measurement.Read",
            "measurement.read;network",
            "",
            "measurement.read ",
        ] {
            assert!(matches!(
                Capability::parse(raw),
                Err(PluginError::UnknownCapability(_)) | Err(PluginError::MalformedCapability(_))
            ));
        }
    }

    #[test]
    fn scoped_capability_without_scope_is_rejected() {
        assert!(matches!(
            Capability::parse("filesystem.read"),
            Err(PluginError::MalformedCapability(_))
        ));
    }

    #[test]
    fn scope_on_unscoped_capability_is_rejected() {
        for raw in ["network:local", "process:spawn", "measurement.read:all"] {
            assert!(matches!(
                Capability::parse(raw),
                Err(PluginError::MalformedCapability(_))
            ));
        }
    }

    #[test]
    fn hostile_scopes_are_rejected() {
        for raw in [
            "filesystem.read:../../etc/passwd",
            "filesystem.read:/etc/passwd",
            "filesystem.read:./config",
            "filesystem.read:data//config",
            "filesystem.read:data/",
            "filesystem.read:C:\\Windows\\system32",
            "filesystem.read:plu\x01gin",
            "filesystem.read:plug\x00in",
        ] {
            assert!(
                matches!(
                    Capability::parse(raw),
                    Err(PluginError::MalformedCapability(_))
                ),
                "accepted malicious scope: {raw}"
            );
        }
    }

    #[test]
    fn oversized_capability_is_rejected() {
        let oversize = format!("filesystem.read:{}", "a".repeat(MAX_CAPABILITY_LEN));
        assert!(matches!(
            Capability::parse(&oversize),
            Err(PluginError::CapabilityTooLong { .. })
        ));
        let long_scope = format!(
            "filesystem.read:{}",
            "a".repeat(MAX_CAPABILITY_VALUE_LEN + 1)
        );
        assert!(matches!(
            Capability::parse(&long_scope),
            Err(PluginError::MalformedCapability(_))
        ));
    }

    #[test]
    fn too_many_declared_capabilities_is_rejected() {
        let declared: Vec<String> = (0..MAX_CAPABILITIES + 1)
            .map(|index| format!("filesystem.read:data/{index}"))
            .collect();
        assert!(matches!(
            parse_capabilities(&declared),
            Err(PluginError::TooManyCapabilities { .. })
        ));
    }

    #[test]
    fn signature_is_checked_before_capabilities() {
        let mut manifest = manifest("plugin-bytes", PLUGIN_API_VERSION);
        manifest.capabilities.push("not-a-capability".to_owned());
        let store = TrustStore::default();
        assert!(matches!(
            store.verify_with_capabilities(
                &manifest,
                b"plugin-bytes",
                &CapabilityPolicy::default()
            ),
            Err(PluginError::Unsigned)
        ));
    }

    #[test]
    fn api_version_is_checked_before_capabilities() {
        let key = key();
        let mut manifest = manifest("plugin-bytes", "2.0.0");
        manifest.capabilities.push("not-a-capability".to_owned());
        sign_manifest(&mut manifest, &key).unwrap();
        let store = TrustStore::from_hex_keys(&[to_hex(key.verifying_key().as_bytes())]).unwrap();
        assert!(matches!(
            store.verify_with_capabilities(
                &manifest,
                b"plugin-bytes",
                &CapabilityPolicy::default()
            ),
            Err(PluginError::IncompatibleApi { .. })
        ));
    }

    #[test]
    fn policy_rejects_unknown_grants_and_dedupes() {
        assert!(matches!(
            CapabilityPolicy::from_specs(&["root".to_owned()]),
            Err(PluginError::UnknownCapability(_))
        ));
        let mut policy = CapabilityPolicy::default();
        policy.grant(Capability::MeasurementRead);
        policy.grant(Capability::MeasurementRead);
        assert_eq!(policy.granted(), &[Capability::MeasurementRead]);
        assert!(policy.grants(&Capability::MeasurementRead));
        assert!(!policy.grants(&Capability::Network));
    }
}
