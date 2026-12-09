//! Signed update manifests.
//!
//! The update path is deliberately split into two trust steps that can be
//! audited independently:
//!
//! 1. A detached Ed25519 signature over the **exact bytes** of the manifest
//!    file proves the manifest is the one the release key holder published.
//!    Nothing is parsed before the signature checks out.
//! 2. A SHA-256 hash and byte length over the downloaded artifact prove the
//!    file matches the entry the signature covered.
//!
//! This crate performs both checks and answers "is a newer release available
//! for this platform and channel". It then offers the portable install path
//! used on Linux: a verified artifact is downloaded through the shared
//! `devicelab-downloader`, extracted under `versions/<version>/`, and made
//! active by rewriting `install.json`; the previous version stays on disk for
//! an explicit rollback. Distribution packages (deb, rpm, AppImage) are owned
//! by the package manager and are not replaced by this code.

use std::collections::BTreeSet;
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::str::FromStr;

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub mod download;
pub mod install;
pub mod keygen;

pub use download::{StagedArtifact, download_release};
pub use install::{
    BINARY_NAME, EXTRACT_LIMIT, HISTORY_FILE, HISTORY_SCHEMA, InstallEvent, InstallEventKind,
    InstallHistory, InstallOutcome, Installer, MAX_ENTRIES, extract_tar_gz, extract_tar_gz_capped,
};
pub use keygen::{SEED_LEN, generate_seed, write_seed_file};

/// The only manifest schema this build understands.
pub const MANIFEST_SCHEMA: u32 = 1;

/// Largest manifest this build parses, in bytes.
///
/// A manifest must already be Ed25519-signed before it is parsed, so an
/// oversized file is a denial-of-service attempt against the verifier (it is
/// hashed whole, in memory) rather than a way to inject content. The bound is
/// enforced before the JSON deserialiser sees the text; `docs/security/`
/// INDEPENDENT_SECURITY_REVIEW.md records the residual in-memory cost of the
/// signature check itself.
pub const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

/// Largest trust-root file this build parses, in bytes.
pub const MAX_TRUST_BYTES: u64 = 64 * 1024;

/// Everything that can go wrong while verifying an update.
#[derive(Debug)]
pub enum UpdateError {
    /// A file could not be read.
    Io(std::io::Error),
    /// The manifest is not valid JSON for its schema.
    Json(serde_json::Error),
    /// The manifest declares a schema this build cannot evaluate.
    UnsupportedSchema(u32),
    /// A version or the update floor is not valid semver.
    InvalidVersion { value: String, reason: String },
    /// A channel name is not `stable`, `beta` or `nightly`.
    InvalidChannel(String),
    /// A SHA-256 field is not 64 hexadecimal characters.
    InvalidHash(String),
    /// A release URL is not an absolute HTTPS URL.
    InvalidUrl(String),
    /// A release entry states something that cannot be true.
    InvalidRelease(String),
    /// A public key, signature or message failed verification.
    InvalidSignature(String),
    /// The signature file itself is malformed (length, hex, encoding).
    MalformedSignature(String),
    /// The embedded trust root does not describe a usable key.
    InvalidTrust(String),
    /// A manifest or trust file is larger than this build will parse.
    Oversized(String),
    /// No release matches the requested version and platform.
    NoSuchRelease { version: String, platform: String },
    /// The artifact transfer failed before verification.
    Download(String),
    /// The release archive breaks the layout contract or cannot be read.
    Archive(String),
    /// Installation was refused or the install root could not be updated.
    Install(String),
    /// A signing key file could not be created or would be overwritten.
    KeyFile(String),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "could not read a file: {error}"),
            Self::Json(error) => write!(f, "manifest is not valid JSON: {error}"),
            Self::UnsupportedSchema(schema) => write!(
                f,
                "manifest schema {schema} is newer than this build (supports {MANIFEST_SCHEMA}); \
                 refusing to guess"
            ),
            Self::InvalidVersion { value, reason } => {
                write!(f, "invalid version '{value}': {reason}")
            }
            Self::InvalidChannel(value) => write!(
                f,
                "unknown channel '{value}'; expected stable, beta or nightly"
            ),
            Self::InvalidHash(value) => write!(
                f,
                "sha256 must be 64 hexadecimal characters, got '{}'",
                truncate(value)
            ),
            Self::InvalidUrl(value) => write!(
                f,
                "release URL must be absolute HTTPS, got '{}'",
                truncate(value)
            ),
            Self::InvalidRelease(reason) => write!(f, "invalid release entry: {reason}"),
            Self::InvalidSignature(reason) => {
                write!(f, "signature verification failed: {reason}")
            }
            Self::MalformedSignature(reason) => {
                write!(f, "signature file is malformed: {reason}")
            }
            Self::InvalidTrust(reason) => write!(f, "trust root is unusable: {reason}"),
            Self::Oversized(reason) => write!(f, "input is too large to parse: {reason}"),
            Self::NoSuchRelease { version, platform } => {
                write!(f, "manifest has no release {version} for {platform}")
            }
            Self::Download(reason) => write!(f, "download failed: {reason}"),
            Self::Archive(reason) => write!(f, "release archive is not usable: {reason}"),
            Self::Install(reason) => write!(f, "installation refused: {reason}"),
            Self::KeyFile(reason) => write!(f, "signing key refused: {reason}"),
        }
    }
}

impl std::error::Error for UpdateError {}

impl From<std::io::Error> for UpdateError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for UpdateError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

fn truncate(value: &str) -> String {
    let mut shortened: String = value.chars().take(24).collect();
    if shortened.len() < value.len() {
        shortened.push('…');
    }
    shortened
}

/// A release channel, ordered from least to most risky.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    /// Production releases only.
    Stable,
    /// Stable plus prereleases that the maintainers consider usable.
    Beta,
    /// Every published build, including nightlies.
    Nightly,
}

impl Channel {
    /// Does a client on this channel accept a release published on `other`?
    ///
    /// A nightly client may install stable builds; a stable client never sees
    /// a nightly build, even if its version number is higher.
    #[must_use]
    pub const fn accepts(self, other: Self) -> bool {
        (other as u8) <= (self as u8)
    }
}

impl FromStr for Channel {
    type Err = UpdateError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "stable" => Ok(Self::Stable),
            "beta" => Ok(Self::Beta),
            "nightly" => Ok(Self::Nightly),
            other => Err(UpdateError::InvalidChannel(other.to_owned())),
        }
    }
}

impl fmt::Display for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
            Self::Nightly => "nightly",
        })
    }
}

/// One downloadable build.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Release {
    /// Semantic version, for example `0.3.0` or `0.3.0-rc.1`.
    pub version: String,
    /// Channel this build was published on.
    pub channel: Channel,
    /// Platform id such as `linux-aarch64`.
    pub platform: String,
    /// Absolute HTTPS URL of the artifact.
    pub url: String,
    /// Exact artifact length in bytes.
    pub bytes: u64,
    /// Lowercase or uppercase hex SHA-256 of the artifact.
    pub sha256: String,
    /// Publication date, `YYYY-MM-DD`.
    #[serde(default)]
    pub published: String,
    /// Oldest installed version allowed to jump straight to this release.
    #[serde(default)]
    pub minimum_from: Option<String>,
    /// Human-readable release note.
    #[serde(default)]
    pub notes: String,
}

impl Release {
    /// The release version as semver.
    pub fn parsed_version(&self) -> Result<Version, UpdateError> {
        parse_version(&self.version, "version")
    }

    /// Hash and measure a downloaded file against this entry.
    pub fn verify_artifact(&self, path: &Path) -> Result<ArtifactVerification, UpdateError> {
        verify_artifact(path, self)
    }
}

/// The outcome of comparing the installed version with a signed manifest.
#[derive(Debug)]
pub enum Check<'a> {
    /// Nothing newer is published for this platform and channel.
    UpToDate {
        /// Newest eligible release, if the manifest has any for this platform.
        latest: Option<&'a Release>,
    },
    /// A newer release exists and the installed version may install it.
    Available(&'a Release),
    /// A newer release exists but it demands a newer base version first.
    Blocked {
        /// The release that cannot be reached directly.
        release: &'a Release,
        /// The minimum installed version it accepts.
        minimum: &'a str,
    },
}

/// A parsed, validated update manifest.
///
/// Construct it with [`Manifest::parse`] after verifying the detached
/// signature with [`verify_manifest`]. Parsing does not imply trust.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    /// Manifest schema; must equal [`MANIFEST_SCHEMA`].
    pub schema: u32,
    /// Publisher-supplied date, `YYYY-MM-DD`.
    #[serde(default)]
    pub updated: String,
    /// Published builds.
    pub releases: Vec<Release>,
}

impl Manifest {
    /// Parse and validate a manifest.
    ///
    /// Validation is strict on purpose: a malformed or contradictory release
    /// entry is rejected instead of being skipped, because silently ignoring
    /// an entry can hide the fact that a security fix was published.
    pub fn parse(source: &str) -> Result<Self, UpdateError> {
        let bytes = source.len() as u64;
        if bytes > MAX_MANIFEST_BYTES {
            return Err(UpdateError::Oversized(format!(
                "manifest is {bytes} bytes; this build parses at most {MAX_MANIFEST_BYTES}"
            )));
        }
        let manifest: Self = serde_json::from_str(source)?;
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<(), UpdateError> {
        if self.schema != MANIFEST_SCHEMA {
            return Err(UpdateError::UnsupportedSchema(self.schema));
        }
        if self.releases.is_empty() {
            return Err(UpdateError::InvalidRelease(
                "the manifest lists no releases".to_owned(),
            ));
        }
        let mut seen = BTreeSet::new();
        for release in &self.releases {
            let version = release.parsed_version()?;
            if release.platform.trim().is_empty() {
                return Err(UpdateError::InvalidRelease(format!(
                    "{version} has an empty platform"
                )));
            }
            if !release.url.starts_with("https://") || release.url.len() <= 8 {
                return Err(UpdateError::InvalidUrl(release.url.clone()));
            }
            if release.bytes == 0 {
                return Err(UpdateError::InvalidRelease(format!(
                    "{version} for {} has a zero byte length",
                    release.platform
                )));
            }
            if release.sha256.len() != 64 || !release.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(UpdateError::InvalidHash(release.sha256.clone()));
            }
            if let Some(minimum) = &release.minimum_from {
                let floor = parse_version(minimum, "minimum_from")?;
                if floor >= version {
                    return Err(UpdateError::InvalidVersion {
                        value: minimum.clone(),
                        reason: format!(
                            "minimum_from must be older than the release itself ({version})"
                        ),
                    });
                }
            }
            if !seen.insert((release.version.as_str(), release.platform.as_str())) {
                return Err(UpdateError::InvalidRelease(format!(
                    "duplicate entry for {version} on {}",
                    release.platform
                )));
            }
        }
        Ok(())
    }

    /// Every platform id mentioned in the manifest, sorted.
    #[must_use]
    pub fn platforms(&self) -> BTreeSet<&str> {
        self.releases
            .iter()
            .map(|release| release.platform.as_str())
            .collect()
    }

    /// Every channel mentioned in the manifest, sorted by risk.
    #[must_use]
    pub fn channels(&self) -> BTreeSet<Channel> {
        self.releases
            .iter()
            .map(|release| release.channel)
            .collect()
    }

    /// Newest eligible release, regardless of the installed version.
    #[must_use]
    pub fn latest_for(&self, channel: Channel, platform: &str) -> Option<&Release> {
        self.releases
            .iter()
            .filter(|release| release.platform == platform && channel.accepts(release.channel))
            .filter_map(|release| {
                release
                    .parsed_version()
                    .ok()
                    .map(|version| (version, release))
            })
            .max_by(|left, right| left.0.cmp(&right.0))
            .map(|(_, release)| release)
    }

    /// Find one exact release entry.
    #[must_use]
    pub fn release(&self, version: &str, platform: &str) -> Option<&Release> {
        self.releases
            .iter()
            .find(|release| release.version == version && release.platform == platform)
    }

    /// Compare an installed version with the manifest.
    ///
    /// Prereleases follow semver ordering: `0.3.0-rc.1` is older than `0.3.0`,
    /// so a beta client on `0.3.0-rc.1` is offered the final `0.3.0`.
    #[must_use]
    pub fn check(&self, current: &Version, channel: Channel, platform: &str) -> Check<'_> {
        let Some(latest) = self.latest_for(channel, platform) else {
            return Check::UpToDate { latest: None };
        };
        let Ok(latest_version) = latest.parsed_version() else {
            return Check::UpToDate {
                latest: Some(latest),
            };
        };
        if latest_version <= *current {
            return Check::UpToDate {
                latest: Some(latest),
            };
        }
        if let Some(minimum) = latest.minimum_from.as_deref()
            && let Ok(floor) = Version::parse(minimum)
            && *current < floor
        {
            return Check::Blocked {
                release: latest,
                minimum,
            };
        }
        Check::Available(latest)
    }
}

fn parse_version(value: &str, field: &str) -> Result<Version, UpdateError> {
    Version::parse(value).map_err(|error| UpdateError::InvalidVersion {
        value: value.to_owned(),
        reason: format!("{field}: {error}"),
    })
}

/// Hex characters for a byte slice.
#[must_use]
pub fn encode_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// Decode hex, tolerating whitespace and line breaks around or inside it.
pub fn decode_hex(source: &str, what: &str) -> Result<Vec<u8>, UpdateError> {
    let cleaned: String = source.chars().filter(|c| !c.is_whitespace()).collect();
    if !cleaned.len().is_multiple_of(2) {
        return Err(UpdateError::MalformedSignature(format!(
            "{what} has an odd number of hex digits"
        )));
    }
    let mut bytes = Vec::with_capacity(cleaned.len() / 2);
    let raw = cleaned.as_bytes();
    for pair in raw.chunks(2) {
        let hi = hex_digit(pair[0], what)?;
        let lo = hex_digit(pair[1], what)?;
        bytes.push((hi << 4) | lo);
    }
    Ok(bytes)
}

fn hex_digit(byte: u8, what: &str) -> Result<u8, UpdateError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(UpdateError::MalformedSignature(format!(
            "{what} contains a non-hex character"
        ))),
    }
}

/// Verify a detached Ed25519 signature over the exact manifest bytes.
///
/// The caller must pass the bytes read from disk untouched. Re-serialising
/// JSON before verification invalidates the signature by design.
pub fn verify_manifest(
    manifest_bytes: &[u8],
    signature_hex: &str,
    public_key_hex: &str,
) -> Result<(), UpdateError> {
    let key_bytes = decode_hex(public_key_hex, "public key")
        .map_err(|error| UpdateError::InvalidSignature(format!("public key: {error}")))?;
    let key_array: [u8; 32] = key_bytes.try_into().map_err(|_| {
        UpdateError::InvalidSignature("public key must be 32 bytes of hex".to_owned())
    })?;
    let key = VerifyingKey::from_bytes(&key_array)
        .map_err(|error| UpdateError::InvalidSignature(format!("public key: {error}")))?;

    let signature_bytes = decode_hex(signature_hex, "signature")?;
    let signature_array: [u8; 64] = signature_bytes.try_into().map_err(|_| {
        UpdateError::MalformedSignature("expected 64 bytes of signature hex".to_owned())
    })?;
    let signature = Signature::from_bytes(&signature_array);

    key.verify_strict(manifest_bytes, &signature)
        .map_err(|error| UpdateError::InvalidSignature(format!("{error}")))
}

/// Sign manifest bytes with an Ed25519 seed.
///
/// The seed is 32 raw bytes. The returned hex string is the detached
/// signature over `manifest_bytes` exactly as given; callers must sign the
/// file bytes they will publish, not a re-serialised copy.
#[must_use]
pub fn sign_manifest(manifest_bytes: &[u8], seed: &[u8; 32]) -> String {
    let key = SigningKey::from_bytes(seed);
    encode_hex(&key.sign(manifest_bytes).to_bytes())
}

/// Public key that belongs to a signing seed, as hex.
#[must_use]
pub fn public_key_for(seed: &[u8; 32]) -> String {
    encode_hex(SigningKey::from_bytes(seed).verifying_key().as_bytes())
}

/// Verify the signature, then parse. The only safe order.
///
/// The byte-size bound in [`Manifest::parse`] is checked after the signature,
/// so an oversized manifest is refused by the parser rather than deserialised.
pub fn parse_verified(
    manifest_bytes: &[u8],
    signature_hex: &str,
    public_key_hex: &str,
) -> Result<Manifest, UpdateError> {
    verify_manifest(manifest_bytes, signature_hex, public_key_hex)?;
    let source = std::str::from_utf8(manifest_bytes).map_err(|error| {
        UpdateError::InvalidSignature(format!("manifest is not UTF-8 text: {error}"))
    })?;
    Manifest::parse(source)
}

/// Short fingerprint of a public key so two operators can compare it out of
/// band without reading 64 hex characters aloud.
pub fn key_fingerprint(public_key_hex: &str) -> Result<String, UpdateError> {
    let bytes = decode_hex(public_key_hex, "public key")
        .map_err(|error| UpdateError::InvalidSignature(format!("public key: {error}")))?;
    if bytes.len() != 32 {
        return Err(UpdateError::InvalidSignature(
            "public key must be 32 bytes of hex".to_owned(),
        ));
    }
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(encode_hex(&hasher.finalize()).chars().take(16).collect())
}

/// Result of hashing a downloaded artifact.
#[derive(Debug, Clone, Serialize)]
pub struct ArtifactVerification {
    /// File that was measured.
    pub path: String,
    /// Actual byte length.
    pub bytes: u64,
    /// Actual SHA-256, lowercase hex.
    pub sha256: String,
    /// Byte length the signed manifest expects.
    pub expected_bytes: u64,
    /// SHA-256 the signed manifest expects.
    pub expected_sha256: String,
    /// Actual length equals the signed length.
    pub size_matches: bool,
    /// Actual hash equals the signed hash.
    pub hash_matches: bool,
}

impl ArtifactVerification {
    /// Both the length and the hash match.
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.size_matches && self.hash_matches
    }
}

/// SHA-256 and length of a file, streamed in fixed-size chunks.
pub fn sha256_file(path: &Path) -> Result<(u64, String), UpdateError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut bytes = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        bytes += read as u64;
    }
    Ok((bytes, encode_hex(&hasher.finalize())))
}

/// Hash a downloaded file and compare it with a signed release entry.
pub fn verify_artifact(
    path: &Path,
    release: &Release,
) -> Result<ArtifactVerification, UpdateError> {
    let (bytes, sha256) = sha256_file(path)?;
    Ok(ArtifactVerification {
        path: path.display().to_string(),
        bytes,
        size_matches: bytes == release.bytes,
        hash_matches: sha256.eq_ignore_ascii_case(&release.sha256),
        sha256,
        expected_bytes: release.bytes,
        expected_sha256: release.sha256.clone(),
    })
}

/// The key material compiled into this build.
///
/// `public_key` is `None` until the owner generates an offline release key and
/// pins it here. A build without a pinned key can still verify a private
/// channel when the operator passes the key explicitly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustStore {
    /// Trust-store schema; must be 1.
    pub schema: u32,
    /// Stable identifier for the key, shown to operators.
    pub key_id: String,
    /// 32-byte Ed25519 public key as hex, or `None` when not yet pinned.
    pub public_key: Option<String>,
    /// Why the key is absent or how it is managed.
    #[serde(default)]
    pub notes: String,
}

impl TrustStore {
    /// Load the trust root compiled into this build.
    pub fn embedded() -> Result<Self, UpdateError> {
        Self::parse(include_str!("../keys/trust.json"))
    }

    /// Parse and check a trust root.
    pub fn parse(source: &str) -> Result<Self, UpdateError> {
        let bytes = source.len() as u64;
        if bytes > MAX_TRUST_BYTES {
            return Err(UpdateError::Oversized(format!(
                "trust root is {bytes} bytes; this build parses at most {MAX_TRUST_BYTES}"
            )));
        }
        let store: Self = serde_json::from_str(source)?;
        store.validate()?;
        Ok(store)
    }

    fn validate(&self) -> Result<(), UpdateError> {
        if self.schema != 1 {
            return Err(UpdateError::InvalidTrust(format!(
                "schema {} is not supported",
                self.schema
            )));
        }
        if self.key_id.trim().is_empty() {
            return Err(UpdateError::InvalidTrust("key_id is empty".to_owned()));
        }
        if let Some(key) = &self.public_key {
            let bytes = decode_hex(key, "trusted public key")
                .map_err(|error| UpdateError::InvalidTrust(error.to_string()))?;
            if bytes.len() != 32 {
                return Err(UpdateError::InvalidTrust(
                    "trusted public key must be 32 bytes".to_owned(),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    const TEST_KEY: [u8; 32] = [7u8; 32];

    fn keypair() -> (SigningKey, String) {
        let signing = SigningKey::from_bytes(&TEST_KEY);
        let public = encode_hex(signing.verifying_key().as_bytes());
        (signing, public)
    }

    fn release(version: &str, channel: Channel, platform: &str) -> Release {
        Release {
            version: version.to_owned(),
            channel,
            platform: platform.to_owned(),
            url: format!("https://updates.example/{version}/{platform}.tar.gz"),
            bytes: 1024,
            sha256: "a".repeat(64),
            published: "2026-12-01".to_owned(),
            minimum_from: None,
            notes: String::new(),
        }
    }

    fn manifest(releases: Vec<Release>) -> String {
        serde_json::to_string_pretty(&serde_json::json!({
            "schema": 1,
            "updated": "2026-12-07",
            "releases": releases,
        }))
        .unwrap()
    }

    fn sign(bytes: &[u8]) -> (String, String) {
        let (signing, public) = keypair();
        (encode_hex(&signing.sign(bytes).to_bytes()), public)
    }

    #[test]
    fn channels_order_from_stable_to_nightly() {
        assert!(Channel::Stable.accepts(Channel::Stable));
        assert!(!Channel::Stable.accepts(Channel::Beta));
        assert!(!Channel::Stable.accepts(Channel::Nightly));
        assert!(Channel::Beta.accepts(Channel::Stable));
        assert!(Channel::Beta.accepts(Channel::Beta));
        assert!(!Channel::Beta.accepts(Channel::Nightly));
        assert!(Channel::Nightly.accepts(Channel::Stable));
        assert_eq!("beta".parse::<Channel>().unwrap(), Channel::Beta);
        assert!("alpha".parse::<Channel>().is_err());
    }

    #[test]
    fn signature_round_trip_and_tamper_detection() {
        let bytes = manifest(vec![release("0.3.0", Channel::Stable, "linux-aarch64")]);
        let (signature, public) = sign(bytes.as_bytes());

        verify_manifest(bytes.as_bytes(), &signature, &public).unwrap();
        let parsed = parse_verified(bytes.as_bytes(), &signature, &public).unwrap();
        assert_eq!(parsed.releases.len(), 1);

        let mut tampered = bytes.clone().into_bytes();
        tampered.push(b' ');
        let error = verify_manifest(&tampered, &signature, &public).unwrap_err();
        assert!(matches!(error, UpdateError::InvalidSignature(_)));

        let (other_signing, _) = {
            let mut seed = TEST_KEY;
            seed[0] ^= 0xff;
            (SigningKey::from_bytes(&seed), String::new())
        };
        let wrong_public = encode_hex(other_signing.verifying_key().as_bytes());
        let error = verify_manifest(bytes.as_bytes(), &signature, &wrong_public).unwrap_err();
        assert!(matches!(error, UpdateError::InvalidSignature(_)));
    }

    #[test]
    fn malformed_signatures_are_rejected_before_crypto() {
        let bytes = b"{}";
        let (_signing, public) = keypair();
        assert!(matches!(
            verify_manifest(bytes, "zz", &public),
            Err(UpdateError::MalformedSignature(_))
        ));
        assert!(matches!(
            verify_manifest(bytes, "abc", &public),
            Err(UpdateError::MalformedSignature(_))
        ));
        assert!(matches!(
            verify_manifest(bytes, &"00".repeat(63), &public),
            Err(UpdateError::MalformedSignature(_))
        ));
        assert!(matches!(
            verify_manifest(bytes, &"00".repeat(64), &"00".repeat(16)),
            Err(UpdateError::InvalidSignature(_))
        ));
    }

    #[test]
    fn hex_helpers_round_trip() {
        assert_eq!(encode_hex(&[0x00, 0x0f, 0xff]), "000fff");
        assert_eq!(
            decode_hex("00 0f\nff", "test").unwrap(),
            vec![0x00, 0x0f, 0xff]
        );
        assert!(decode_hex("0", "test").is_err());
        assert!(decode_hex("gg", "test").is_err());
    }

    #[test]
    fn key_fingerprint_is_short_stable_and_key_specific() {
        let (_, public) = keypair();
        let fingerprint = key_fingerprint(&public).unwrap();
        assert_eq!(fingerprint.len(), 16);
        assert_eq!(fingerprint, key_fingerprint(&public).unwrap());
        let mut other = TEST_KEY;
        other[0] ^= 0x01;
        let other_public = encode_hex(SigningKey::from_bytes(&other).verifying_key().as_bytes());
        assert_ne!(fingerprint, key_fingerprint(&other_public).unwrap());
        assert!(key_fingerprint("00").is_err());
    }

    #[test]
    fn parse_rejects_unsupported_schema_and_empty_manifests() {
        let unsupported = serde_json::json!({
            "schema": 2,
            "releases": [release("0.3.0", Channel::Stable, "linux-aarch64")],
        });
        assert!(matches!(
            Manifest::parse(&unsupported.to_string()),
            Err(UpdateError::UnsupportedSchema(2))
        ));
        assert!(matches!(
            Manifest::parse(&serde_json::json!({"schema": 1, "releases": []}).to_string()),
            Err(UpdateError::InvalidRelease(_))
        ));
    }

    #[test]
    fn parse_rejects_inconsistent_release_entries() {
        let mut bad_version = release("not-a-version", Channel::Stable, "linux-aarch64");
        bad_version.version = "not-a-version".to_owned();
        assert!(matches!(
            Manifest::parse(&manifest(vec![bad_version])),
            Err(UpdateError::InvalidVersion { .. })
        ));

        let mut bad_hash = release("0.3.0", Channel::Stable, "linux-aarch64");
        bad_hash.sha256 = "x".repeat(64);
        assert!(matches!(
            Manifest::parse(&manifest(vec![bad_hash])),
            Err(UpdateError::InvalidHash(_))
        ));

        let mut insecure_url = release("0.3.0", Channel::Stable, "linux-aarch64");
        insecure_url.url = "http://updates.example/x.tar.gz".to_owned();
        assert!(matches!(
            Manifest::parse(&manifest(vec![insecure_url])),
            Err(UpdateError::InvalidUrl(_))
        ));

        let mut zero_bytes = release("0.3.0", Channel::Stable, "linux-aarch64");
        zero_bytes.bytes = 0;
        assert!(matches!(
            Manifest::parse(&manifest(vec![zero_bytes])),
            Err(UpdateError::InvalidRelease(_))
        ));

        let duplicate = release("0.3.0", Channel::Stable, "linux-aarch64");
        assert!(matches!(
            Manifest::parse(&manifest(vec![duplicate.clone(), duplicate])),
            Err(UpdateError::InvalidRelease(_))
        ));

        let mut unreachable_floor = release("0.3.0", Channel::Stable, "linux-aarch64");
        unreachable_floor.minimum_from = Some("0.3.0".to_owned());
        assert!(matches!(
            Manifest::parse(&manifest(vec![unreachable_floor])),
            Err(UpdateError::InvalidVersion { .. })
        ));
    }

    #[test]
    fn newest_release_wins_within_the_channel() {
        let parsed = Manifest::parse(&manifest(vec![
            release("0.2.1", Channel::Stable, "linux-aarch64"),
            release("0.3.0", Channel::Stable, "linux-aarch64"),
            release("0.4.0", Channel::Beta, "linux-aarch64"),
            release("0.5.0", Channel::Nightly, "linux-aarch64"),
            release("9.9.9", Channel::Stable, "windows-x86_64"),
        ]))
        .unwrap();

        let stable = parsed.latest_for(Channel::Stable, "linux-aarch64").unwrap();
        assert_eq!(stable.version, "0.3.0");
        let beta = parsed.latest_for(Channel::Beta, "linux-aarch64").unwrap();
        assert_eq!(beta.version, "0.4.0");
        let nightly = parsed
            .latest_for(Channel::Nightly, "linux-aarch64")
            .unwrap();
        assert_eq!(nightly.version, "0.5.0");
        assert!(parsed.latest_for(Channel::Stable, "linux-x86_64").is_none());
        assert_eq!(
            parsed.platforms().into_iter().collect::<Vec<_>>(),
            vec!["linux-aarch64", "windows-x86_64"]
        );
    }

    #[test]
    fn check_reports_available_up_to_date_and_blocked() {
        let mut floor = release("0.4.0", Channel::Stable, "linux-aarch64");
        floor.minimum_from = Some("0.2.0".to_owned());
        let parsed = Manifest::parse(&manifest(vec![
            release("0.3.0", Channel::Stable, "linux-aarch64"),
            floor,
        ]))
        .unwrap();

        match parsed.check(
            &Version::parse("0.2.0").unwrap(),
            Channel::Stable,
            "linux-aarch64",
        ) {
            Check::Available(release) => assert_eq!(release.version, "0.4.0"),
            other => panic!("expected an available update, got {other:?}"),
        }
        match parsed.check(
            &Version::parse("0.2.0").unwrap(),
            Channel::Stable,
            "linux-x86_64",
        ) {
            Check::UpToDate { latest: None } => {}
            other => panic!("expected an unsupported platform, got {other:?}"),
        }
        match parsed.check(
            &Version::parse("0.1.0").unwrap(),
            Channel::Stable,
            "linux-aarch64",
        ) {
            Check::Blocked { release, minimum } => {
                assert_eq!(release.version, "0.4.0");
                assert_eq!(minimum, "0.2.0");
            }
            other => panic!("expected a blocked update, got {other:?}"),
        }
        match parsed.check(
            &Version::parse("0.4.0").unwrap(),
            Channel::Stable,
            "linux-aarch64",
        ) {
            Check::UpToDate {
                latest: Some(release),
            } => assert_eq!(release.version, "0.4.0"),
            other => panic!("expected up to date, got {other:?}"),
        }
        // A newer installed build is never downgraded by `check`.
        match parsed.check(
            &Version::parse("1.0.0").unwrap(),
            Channel::Nightly,
            "linux-aarch64",
        ) {
            Check::UpToDate { .. } => {}
            other => panic!("expected up to date, got {other:?}"),
        }
    }

    #[test]
    fn artifact_verification_compares_size_and_hash() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("artifact.bin");
        std::fs::write(&path, b"devicelab artifact").unwrap();
        let (bytes, sha256) = sha256_file(&path).unwrap();
        assert_eq!(bytes, 18);
        // Known vector: SHA-256("abc").
        let abc = dir.path().join("abc");
        std::fs::write(&abc, b"abc").unwrap();
        assert_eq!(
            sha256_file(&abc).unwrap().1,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let mut entry = release("0.3.0", Channel::Stable, "linux-aarch64");
        entry.bytes = bytes;
        entry.sha256 = sha256;
        let verified = entry.verify_artifact(&path).unwrap();
        assert!(verified.is_valid());

        entry.bytes += 1;
        assert!(!entry.verify_artifact(&path).unwrap().is_valid());
        entry.bytes -= 1;
        entry.sha256 = "b".repeat(64);
        let checked = entry.verify_artifact(&path).unwrap();
        assert!(checked.size_matches);
        assert!(!checked.hash_matches);
        assert!(!checked.is_valid());
    }

    #[test]
    fn embedded_trust_root_parses_and_documents_its_state() {
        let trust = TrustStore::embedded().unwrap();
        assert_eq!(trust.schema, 1);
        assert!(!trust.key_id.is_empty());
        // When the owner pins a key this assertion starts failing on purpose:
        // the test then needs to be updated together with the trust root.
        assert!(trust.public_key.is_none());
        assert!(trust.notes.contains("No official release key exists yet"));
        assert!(TrustStore::parse(r#"{"schema":1,"key_id":"k","public_key":"00"}"#).is_err());
    }

    #[test]
    fn an_oversized_manifest_is_refused_before_parsing() {
        let mut big = release("0.3.0", Channel::Stable, "linux-aarch64");
        big.notes = "x".repeat(MAX_MANIFEST_BYTES as usize + 64);
        let bytes = manifest(vec![big]);
        assert!(bytes.len() as u64 > MAX_MANIFEST_BYTES);

        let error = Manifest::parse(&bytes).expect_err("must refuse");
        assert!(matches!(error, UpdateError::Oversized(_)), "{error}");
        // The reason must not echo megabytes of caller-supplied text.
        assert!(error.to_string().len() < 200, "unbounded reason: {error}");

        // A correct signature over oversized bytes is still refused before the
        // JSON deserialiser runs: the bound sits between the two trust steps.
        let (signature, public) = sign(bytes.as_bytes());
        let error = parse_verified(bytes.as_bytes(), &signature, &public).expect_err("must refuse");
        assert!(matches!(error, UpdateError::Oversized(_)), "{error}");
    }

    #[test]
    fn nested_json_is_refused_without_recursing() {
        // No member of this schema accepts a nested container: `schema` is a
        // number and every other member is a scalar or a flat list, so a
        // document that nests containers is refused as a shape error instead of
        // being descended into.
        let nested_schema = format!("{{\"schema\":{}{}}}", "[".repeat(4096), "]".repeat(4096));
        let error = Manifest::parse(&nested_schema).expect_err("must refuse");
        assert!(matches!(error, UpdateError::Json(_)), "{error}");
        assert!(error.to_string().len() < 200, "unbounded reason: {error}");

        // A document inside the byte cap that nests deeply in a member this
        // schema does not define is refused for its shape and does not crash:
        // serde_json skips unknown members without recursion.
        let mut document = String::from("{\"unknown\":");
        document.push_str(&"[".repeat(50_000));
        document.push_str(&"]".repeat(50_000));
        document.push('}');
        assert!(document.len() <= MAX_MANIFEST_BYTES as usize);
        let error = Manifest::parse(&document).expect_err("must refuse");
        assert!(matches!(error, UpdateError::Json(_)), "{error}");
    }

    #[test]
    fn error_messages_never_print_secret_material() {
        let seed = generate_seed().expect("an ephemeral test seed");
        let public = public_key_for(&seed);
        let seed_hex = encode_hex(&seed);

        let malformed_signature = verify_manifest(b"{}", "zz", &public).expect_err("bad hex");
        let malformed_key =
            verify_manifest(b"{}", &"00".repeat(64), "not-hex").expect_err("bad key hex");
        let malformed_length =
            verify_manifest(b"{}", &"00".repeat(63), &public).expect_err("bad length");
        for error in [malformed_signature, malformed_key, malformed_length] {
            let text = error.to_string();
            assert!(!text.contains(&seed_hex), "seed leaked into: {text}");
            assert!(!text.contains(&public), "key leaked into: {text}");
            assert!(text.len() < 200, "unbounded error text: {text}");
        }

        // The keygen refusal path names the file it would have overwritten,
        // never the bytes it was handed.
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("release.seed");
        write_seed_file(&path, &seed).expect("write the first seed");
        let error = write_seed_file(&path, &seed).expect_err("must refuse");
        let text = error.to_string();
        assert!(!text.contains(&seed_hex), "seed leaked into: {text}");
        assert!(text.contains("refusing to overwrite"), "{text}");
    }

    #[test]
    fn signed_manifest_drives_end_to_end_selection() {
        let mut available = release("0.3.0", Channel::Stable, "linux-aarch64");
        available.bytes = 4;
        available.sha256 = sha256_file_for(b"data");
        let bytes = manifest(vec![available]);
        let (signature, public) = sign(bytes.as_bytes());

        let parsed = parse_verified(bytes.as_bytes(), &signature, &public).unwrap();
        let Check::Available(release) = parsed.check(
            &Version::parse("0.2.0").unwrap(),
            Channel::Stable,
            "linux-aarch64",
        ) else {
            panic!("expected an update");
        };
        assert_eq!(release.version, "0.3.0");
    }

    fn sha256_file_for(content: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(content);
        encode_hex(&hasher.finalize())
    }
}
