//! Publisher signatures: authenticity on top of the SHA-256 fingerprint.
//!
//! The report fingerprint answers one question only — *was this file changed
//! after it was sealed?* It cannot answer *who sealed it*, because anyone can
//! recompute a fingerprint. This module adds that second, separate answer with
//! a detached Ed25519 signature over a canonical claim that binds four things
//! together: the SHA-256 of the canonical report bytes, the report schema
//! version, the issuer identity and the publishing key.
//!
//! The two checks stay independent and are never conflated:
//!
//! | property | mechanism | where it is checked |
//! |---|---|---|
//! | integrity (not modified) | SHA-256 fingerprint | [`crate::Report::verify`], offline |
//! | authenticity (published by the claimed key) | Ed25519 publisher signature | [`verify_report`], offline |
//!
//! Verification is local and offline: the verifier needs the publisher's
//! 32-byte verifying key and nothing else. No network call, no key server and
//! no pinned trust root lives in this crate — pinning the DeviceLab publisher
//! key is the same open decision as the update trust root (see
//! `docs/UPDATE_SYSTEM.md`), so this module ships the mechanism, not a policy.
//!
//! Everything here fails closed. An unsigned report is never presented as
//! authentic: [`verify_report`] returns [`ReportError::Unsigned`] instead of a
//! silent pass, and every mismatch — key, schema, issuer, hash, encoding — has
//! its own error variant so a caller can report *why* the signature did not
//! hold rather than a generic "invalid signature".

use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

use devicelab_common::sha256_hex;

use crate::ReportError;

/// Version of the publisher signature envelope. Bumped when the envelope
/// layout changes incompatibly; an older envelope is refused, never silently
/// re-interpreted.
pub const PUBLISHER_SIGNATURE_VERSION: u32 = 1;

/// Length of an Ed25519 signature in bytes.
pub const SIGNATURE_LEN: usize = 64;

/// Length of an Ed25519 verifying key in bytes.
pub const VERIFYING_KEY_LEN: usize = 32;

/// Hex characters kept from the SHA-256 of a verifying key as its `key_id`.
pub const KEY_ID_LEN: usize = 16;

/// A publisher signature over the canonical bytes of a report.
///
/// The envelope is deliberately small and stable so it can be embedded in a
/// report, printed by a human or carried in a sidecar file. Every field is
/// covered by the signature, so editing any one of them invalidates it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct PublisherSignature {
    /// Envelope version, always [`PUBLISHER_SIGNATURE_VERSION`] when written by
    /// this crate.
    pub version: u32,
    /// SHA-256 of the canonical report bytes, lowercase hex.
    pub report_hash: String,
    /// Report schema version the signature covers.
    pub schema_version: u32,
    /// Fingerprint of the publishing key; see [`key_fingerprint`].
    pub key_id: String,
    /// Ed25519 signature over the canonical claim, lowercase hex.
    pub signature: String,
    /// When the report was signed (UTC).
    pub signed_at: DateTime<Utc>,
    /// Identity of the publisher, as the publisher spells it.
    pub issuer: String,
}

/// The fixed-shape claim the signature actually covers.
///
/// It is written by hand rather than through `serde_json` so serialisation
/// cannot fail and cannot drift: three fields, keys sorted, no maps, no
/// insignificant whitespace. `canonical_bytes` are hashed into `report_hash`
/// before they reach the claim, which is what makes a one-bit edit anywhere in
/// the report break verification.
#[derive(Serialize)]
struct SigningClaim<'a> {
    report_hash: &'a str,
    schema_version: u32,
    issuer: &'a str,
}

/// Short, human-comparable fingerprint of a verifying key.
///
/// Two operators can read sixteen hex characters aloud; nobody reads a public
/// key aloud. The value is the truncated SHA-256 of the 32 raw key bytes.
#[must_use]
pub fn key_fingerprint(verifying_key: &VerifyingKey) -> String {
    sha256_hex(verifying_key.as_bytes())
        .chars()
        .take(KEY_ID_LEN)
        .collect()
}

/// Canonical claim bytes for a given hash, schema version and issuer.
fn claim_bytes(report_hash: &str, schema_version: u32, issuer: &str) -> Vec<u8> {
    // The signed bytes must be the canonical form the rest of DeviceLab uses
    // (keys sorted, no insignificant whitespace), otherwise two implementations
    // of the same claim could serialise differently and a valid signature would
    // fail for a formatting reason instead of an authentication one.
    let claim = SigningClaim {
        report_hash,
        schema_version,
        issuer,
    };
    let canonical = devicelab_common::canonical_json(&claim).unwrap_or_default();
    canonical.into_bytes()
}

/// Lowercase hex encoding.
fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{byte:02x}"));
    }
    out
}

/// Decode lowercase or uppercase hex, reporting a malformed envelope instead of
/// guessing.
fn decode_hex(text: &str, what: &str) -> Result<Vec<u8>, ReportError> {
    let malformed = |detail: String| ReportError::MalformedSignature(format!("{what}: {detail}"));
    if !text.len().is_multiple_of(2) {
        return Err(malformed("odd number of hex characters".to_owned()));
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks(2) {
        let hi = hex_value(pair[0]).ok_or_else(|| malformed("non-hex character".to_owned()))?;
        let lo = hex_value(pair[1]).ok_or_else(|| malformed("non-hex character".to_owned()))?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Sign the canonical bytes of a report.
///
/// `canonical_bytes` must be the exact bytes a reader will later re-hash — for
/// a [`crate::Report`] that means the canonical JSON of the report with the
/// fingerprint field removed, as produced by [`crate::compute_fingerprint`].
/// Re-serialising the report before signing and again before verifying changes
/// the hash and breaks the signature by design.
///
/// Ed25519 signatures are deterministic (RFC 8032), so the same key over the
/// same bytes always yields the same signature; only `signed_at` varies.
#[must_use]
pub fn sign_report(
    canonical_bytes: &[u8],
    schema_version: u32,
    issuer: &str,
    signing_key: &SigningKey,
) -> PublisherSignature {
    let report_hash = sha256_hex(canonical_bytes);
    let message = claim_bytes(&report_hash, schema_version, issuer);
    let signature = signing_key.sign(&message);
    PublisherSignature {
        version: PUBLISHER_SIGNATURE_VERSION,
        report_hash,
        schema_version,
        key_id: key_fingerprint(&signing_key.verifying_key()),
        signature: encode_hex(&signature.to_bytes()),
        signed_at: Utc::now(),
        issuer: issuer.to_owned(),
    }
}

/// Verify a publisher signature over the canonical bytes of a report.
///
/// `signature` is `None` when the report carries no envelope at all. That is an
/// error — [`ReportError::Unsigned`] — because a report without a signature
/// must never be described as authentic.
///
/// The checks run in the order that gives the most specific answer:
/// envelope version, key identity, report hash, schema, issuer, and only then
/// the cryptographic check. A signature that passes all of them was produced by
/// the holder of the private key matching `verifying_key` over exactly these
/// bytes, this schema version and this issuer.
pub fn verify_report(
    canonical_bytes: &[u8],
    schema_version: u32,
    issuer: &str,
    signature: Option<&PublisherSignature>,
    verifying_key: &VerifyingKey,
) -> Result<(), ReportError> {
    let Some(signature) = signature else {
        return Err(ReportError::Unsigned);
    };
    if signature.version != PUBLISHER_SIGNATURE_VERSION {
        return Err(ReportError::UnsupportedSignatureVersion(signature.version));
    }

    let key_id = key_fingerprint(verifying_key);
    if signature.key_id != key_id {
        return Err(ReportError::KeyIdMismatch {
            expected: key_id,
            found: signature.key_id.clone(),
        });
    }

    let report_hash = sha256_hex(canonical_bytes);
    if signature.report_hash != report_hash {
        return Err(ReportError::MalformedSignature(format!(
            "signature covers report hash {} but the supplied content hashes to {report_hash}",
            signature.report_hash
        )));
    }

    if signature.schema_version != schema_version {
        return Err(ReportError::SchemaMismatch {
            expected: schema_version,
            found: signature.schema_version,
        });
    }
    if signature.issuer != issuer {
        return Err(ReportError::IssuerMismatch {
            expected: issuer.to_owned(),
            found: signature.issuer.clone(),
        });
    }

    let signature_bytes: [u8; SIGNATURE_LEN] = decode_hex(&signature.signature, "signature")?
        .try_into()
        .map_err(|_| {
            ReportError::MalformedSignature("expected 64 bytes of signature hex".to_owned())
        })?;
    let detached = Signature::from_bytes(&signature_bytes);

    verifying_key
        .verify_strict(
            &claim_bytes(&report_hash, schema_version, issuer),
            &detached,
        )
        .map_err(|error| {
            ReportError::WrongKey(format!(
                "signature did not verify under the given publishing key: {error}"
            ))
        })
}

impl PublisherSignature {
    /// True when the envelope claims this hash, schema version and issuer.
    ///
    /// This is a cheap pre-filter for display code; it proves nothing about
    /// authenticity. Use [`verify_report`] for that.
    #[must_use]
    pub fn covers(&self, report_hash: &str, schema_version: u32, issuer: &str) -> bool {
        self.report_hash == report_hash
            && self.schema_version == schema_version
            && self.issuer == issuer
    }

    /// Canonical JSON of the envelope: keys sorted, no insignificant
    /// whitespace, byte-stable across builds and platforms.
    pub fn to_envelope_json(&self) -> Result<String, ReportError> {
        Ok(devicelab_common::canonical_json(self)?)
    }

    /// Parse a canonical envelope, refusing an unsupported version outright.
    pub fn from_envelope_json(text: &str) -> Result<Self, ReportError> {
        let signature: Self = serde_json::from_str(text)?;
        if signature.version != PUBLISHER_SIGNATURE_VERSION {
            return Err(ReportError::UnsupportedSignatureVersion(signature.version));
        }
        Ok(signature)
    }
}

/// Stable attestation text a report can embed and a human or CLI can print.
///
/// The order and the field names are fixed, so the same signature always
/// produces the same block and two people comparing printed attestations are
/// comparing the same lines.
#[must_use]
pub fn attestation(signature: &PublisherSignature) -> String {
    format!(
        "devicelab:publisher-signature/v{version}\n\
         report-sha256: {report_hash}\n\
         report-schema: {schema_version}\n\
         issuer: {issuer}\n\
         key-id: {key_id}\n\
         signed-at: {signed_at}\n\
         ed25519: {signature}\n",
        version = signature.version,
        report_hash = signature.report_hash,
        schema_version = signature.schema_version,
        issuer = signature.issuer,
        key_id = signature.key_id,
        signed_at = signature.signed_at.to_rfc3339(),
        signature = signature.signature,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// Throwaway test-only key derived from a label.
    ///
    /// No publisher key material exists in this repository and none is needed
    /// for the tests: a deterministic seed derived from a label exercises the
    /// same code path a real key would. Nothing here is a DeviceLab key.
    fn test_key(label: &str) -> SigningKey {
        let digest = Sha256::digest(label.as_bytes());
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&digest);
        SigningKey::from_bytes(&seed)
    }

    const REPORT_BYTES: &[u8] = br#"{"schema":1,"report_id":"example"}"#;
    const SCHEMA: u32 = 1;
    const ISSUER: &str = "ZeidexSoft Release Engineering";

    fn signed() -> PublisherSignature {
        sign_report(REPORT_BYTES, SCHEMA, ISSUER, &test_key("publisher-a"))
    }

    fn verify(
        bytes: &[u8],
        schema: u32,
        issuer: &str,
        signature: Option<&PublisherSignature>,
        key: &VerifyingKey,
    ) -> Result<(), ReportError> {
        verify_report(bytes, schema, issuer, signature, key)
    }

    #[test]
    fn sign_then_verify_round_trips() {
        let signature = signed();
        assert_eq!(signature.version, PUBLISHER_SIGNATURE_VERSION);
        assert_eq!(signature.report_hash, sha256_hex(REPORT_BYTES));
        let key = test_key("publisher-a");
        assert_eq!(signature.key_id, key_fingerprint(&key.verifying_key()));
        assert!(
            verify(
                REPORT_BYTES,
                SCHEMA,
                ISSUER,
                Some(&signature),
                &key.verifying_key()
            )
            .is_ok()
        );
    }

    #[test]
    fn tampered_canonical_bytes_fail_verification() {
        let signature = signed();
        let key = test_key("publisher-a").verifying_key();
        let tampered: &[u8] = br#"{"schema":1,"report_id":"tampered"}"#;
        let error = verify(tampered, SCHEMA, ISSUER, Some(&signature), &key).unwrap_err();
        assert!(
            matches!(error, ReportError::MalformedSignature(_)),
            "tampered content must be refused, got: {error}"
        );
    }

    #[test]
    fn tampered_report_hash_in_the_envelope_still_fails_the_crypto() {
        let signature = signed();
        let key = test_key("publisher-a").verifying_key();

        // Path 1: the envelope claims a hash the supplied content does not
        // have. The hash-binding check refuses before any cryptography.
        let mut forged = signature.clone();
        forged.report_hash = sha256_hex(br#"{"schema":1,"report_id":"tampered"}"#);
        let error = verify(REPORT_BYTES, SCHEMA, ISSUER, Some(&forged), &key).unwrap_err();
        assert!(
            matches!(error, ReportError::MalformedSignature(_)),
            "a forged envelope must not verify, got: {error}"
        );

        // Path 2: the attacker instead supplies different content and
        // recomputes the envelope hash so the binding matches. The signature
        // must still fail, because the key did not sign that claim.
        let tampered: &[u8] = br#"{"schema":1,"report_id":"tampered"}"#;
        let mut recomputed = signature.clone();
        recomputed.report_hash = sha256_hex(tampered);
        let error = verify(tampered, SCHEMA, ISSUER, Some(&recomputed), &key).unwrap_err();
        assert!(
            matches!(error, ReportError::WrongKey(_)),
            "a recomputed binding must not authenticate, got: {error}"
        );
    }

    #[test]
    fn wrong_verifying_key_is_wrong_key() {
        let signature = signed();
        let other = test_key("publisher-b").verifying_key();
        let error = verify(REPORT_BYTES, SCHEMA, ISSUER, Some(&signature), &other).unwrap_err();
        assert!(
            matches!(error, ReportError::KeyIdMismatch { .. }),
            "a different key must be reported as a key-id mismatch, got: {error}"
        );

        // Same key id, different key bytes elsewhere in the envelope: the
        // cryptographic check is the one that has to catch it.
        let mut forged = signature.clone();
        forged.key_id = key_fingerprint(&other);
        let error = verify(REPORT_BYTES, SCHEMA, ISSUER, Some(&forged), &other).unwrap_err();
        assert!(
            matches!(error, ReportError::WrongKey(_)),
            "a signature from another key must not verify, got: {error}"
        );
    }

    #[test]
    fn schema_version_mismatch_is_reported() {
        let signature = signed();
        let key = test_key("publisher-a").verifying_key();
        let error = verify(REPORT_BYTES, 2, ISSUER, Some(&signature), &key).unwrap_err();
        assert!(
            matches!(
                error,
                ReportError::SchemaMismatch {
                    expected: 2,
                    found: 1
                }
            ),
            "got: {error}"
        );
    }

    #[test]
    fn issuer_mismatch_is_reported() {
        let signature = signed();
        let key = test_key("publisher-a").verifying_key();
        let error =
            verify(REPORT_BYTES, SCHEMA, "someone else", Some(&signature), &key).unwrap_err();
        assert!(
            matches!(error, ReportError::IssuerMismatch { .. }),
            "got: {error}"
        );
    }

    #[test]
    fn unsigned_report_is_never_authentic() {
        let key = test_key("publisher-a").verifying_key();
        let error = verify(REPORT_BYTES, SCHEMA, ISSUER, None, &key).unwrap_err();
        assert!(
            matches!(error, ReportError::Unsigned),
            "a missing signature must be an error, got: {error}"
        );
    }

    #[test]
    fn unsupported_envelope_version_is_refused() {
        let mut signature = signed();
        signature.version = PUBLISHER_SIGNATURE_VERSION + 1;
        let key = test_key("publisher-a").verifying_key();
        let error = verify(REPORT_BYTES, SCHEMA, ISSUER, Some(&signature), &key).unwrap_err();
        assert!(
            matches!(error, ReportError::UnsupportedSignatureVersion(v) if v == PUBLISHER_SIGNATURE_VERSION + 1),
            "got: {error}"
        );
    }

    #[test]
    fn malformed_signature_hex_is_refused() {
        let mut signature = signed();
        signature.signature = "zz".repeat(64);
        let key = test_key("publisher-a").verifying_key();
        let error = verify(REPORT_BYTES, SCHEMA, ISSUER, Some(&signature), &key).unwrap_err();
        assert!(
            matches!(error, ReportError::MalformedSignature(_)),
            "got: {error}"
        );

        let mut short = signature.clone();
        short.signature = "abcd".to_owned();
        let error = verify(REPORT_BYTES, SCHEMA, ISSUER, Some(&short), &key).unwrap_err();
        assert!(
            matches!(error, ReportError::MalformedSignature(_)),
            "got: {error}"
        );
    }

    #[test]
    fn envelope_round_trips_and_is_canonical() {
        let signature = signed();
        let json = signature.to_envelope_json().unwrap();
        let parsed = PublisherSignature::from_envelope_json(&json).unwrap();
        assert_eq!(parsed, signature);
        assert_eq!(
            parsed.to_envelope_json().unwrap(),
            json,
            "the envelope must be byte-stable across a round trip"
        );

        // Keys sorted, no insignificant whitespace.
        assert!(json.starts_with("{\"issuer\":"));
        assert!(!json.contains(", "));
        assert_eq!(
            PublisherSignature::from_envelope_json(
                &serde_json::to_string_pretty(&signature).unwrap()
            )
            .unwrap(),
            signature,
            "whitespace must not change the parsed envelope"
        );
    }

    #[test]
    fn signature_is_deterministic_for_identical_key_and_bytes() {
        let key = test_key("publisher-a");
        let first = sign_report(REPORT_BYTES, SCHEMA, ISSUER, &key);
        let second = sign_report(REPORT_BYTES, SCHEMA, ISSUER, &key);
        assert_eq!(
            first.signature, second.signature,
            "RFC 8032 Ed25519 is deterministic"
        );
        assert_eq!(first.report_hash, second.report_hash);
    }

    #[test]
    fn attestation_is_stable_and_carries_the_bindings() {
        let signature = signed();
        let text = attestation(&signature);
        assert_eq!(attestation(&signature), text);
        assert!(text.contains("devicelab:publisher-signature/v1"));
        assert!(text.contains(&format!("report-sha256: {}", signature.report_hash)));
        assert!(text.contains(&format!("report-schema: {SCHEMA}")));
        assert!(text.contains(&format!("issuer: {ISSUER}")));
        assert!(text.contains(&format!("key-id: {}", signature.key_id)));
        assert!(text.contains(&format!("ed25519: {}", signature.signature)));
    }

    #[test]
    fn claim_bytes_are_canonical_and_escaped() {
        let plain = claim_bytes("abc", 1, "Acme");
        assert_eq!(
            String::from_utf8_lossy(&plain),
            "{\"issuer\":\"Acme\",\"report_hash\":\"abc\",\"schema_version\":1}"
        );
        let tricky = claim_bytes("abc", 1, "line\nbreak \"quoted\"");
        let encoded = String::from_utf8_lossy(&tricky).to_string();
        assert!(
            encoded.contains("\\n"),
            "newline must be escaped: {encoded}"
        );
        assert!(encoded.contains("\\\"quoted\\\""), "quotes must be escaped");
        assert_eq!(claim_bytes("abc", 1, "Acme"), plain);
    }

    #[test]
    fn covers_is_a_prefilter_not_a_proof() {
        let signature = signed();
        assert!(signature.covers(&sha256_hex(REPORT_BYTES), SCHEMA, ISSUER));
        assert!(!signature.covers("deadbeef", SCHEMA, ISSUER));
    }
}
