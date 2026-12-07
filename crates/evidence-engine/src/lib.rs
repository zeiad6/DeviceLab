//! Tamper-evident evidence log.
//!
//! Every piece of [`Evidence`] produced during a run is appended to a chain.
//! Each record stores the hash of the previous record, so removing, reordering
//! or editing any entry breaks the chain and is reported with the sequence
//! number where the break was detected.
//!
//! This does not make evidence unforgeable — an attacker who rewrites the whole
//! chain can recompute every hash. It makes silent local edits detectable,
//! which is the property the report fingerprint relies on.

use std::fmt;

use devicelab_common::sha256_hex;
use devicelab_common::{Evidence, EvidenceKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Previous-hash value of the first record.
pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// One link in the evidence chain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceRecord {
    /// Zero-based position in the chain.
    pub seq: u64,
    /// Hash of the previous record, or [`GENESIS_HASH`] for the first.
    pub prev_hash: String,
    pub evidence: Evidence,
    /// SHA-256 over the canonical record fields including `prev_hash`.
    pub entry_hash: String,
}

/// Result of verifying a chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainVerification {
    pub valid: bool,
    pub checked: usize,
    /// Sequence number of the first broken link.
    pub broken_at: Option<u64>,
    pub detail: Option<String>,
}

impl ChainVerification {
    fn ok(checked: usize) -> Self {
        Self {
            valid: true,
            checked,
            broken_at: None,
            detail: None,
        }
    }

    fn broken(checked: usize, seq: u64, detail: impl Into<String>) -> Self {
        Self {
            valid: false,
            checked,
            broken_at: Some(seq),
            detail: Some(detail.into()),
        }
    }
}

/// A hash chain over evidence records.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EvidenceChain {
    records: Vec<EvidenceRecord>,
}

impl EvidenceChain {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    #[must_use]
    pub fn records(&self) -> &[EvidenceRecord] {
        &self.records
    }

    /// Append evidence and return its sequence number.
    pub fn append(&mut self, evidence: Evidence) -> u64 {
        let seq = self.records.len() as u64;
        let prev_hash = self.records.last().map_or_else(
            || GENESIS_HASH.to_owned(),
            |record| record.entry_hash.clone(),
        );
        let mut record = EvidenceRecord {
            seq,
            prev_hash,
            evidence,
            entry_hash: String::new(),
        };
        record.entry_hash = record_hash(&record);
        self.records.push(record);
        seq
    }

    /// Append many items in order.
    pub fn extend<I: IntoIterator<Item = Evidence>>(&mut self, items: I) {
        for evidence in items {
            self.append(evidence);
        }
    }

    /// Recompute every hash and check the linkage.
    #[must_use]
    pub fn verify(&self) -> ChainVerification {
        let mut expected_prev = GENESIS_HASH.to_owned();
        for (index, record) in self.records.iter().enumerate() {
            if record.seq != index as u64 {
                return ChainVerification::broken(
                    index,
                    record.seq,
                    format!("record {index} carries sequence number {}", record.seq),
                );
            }
            if record.prev_hash != expected_prev {
                return ChainVerification::broken(
                    index,
                    record.seq,
                    "previous-hash link does not match the preceding record",
                );
            }
            if let Some(payload) = record.evidence.payload.as_deref() {
                let payload_hash = sha256_hex(payload.as_bytes());
                if payload_hash != record.evidence.sha256 {
                    return ChainVerification::broken(
                        index,
                        record.seq,
                        "evidence payload no longer matches its recorded SHA-256",
                    );
                }
            }
            let recomputed = record_hash(record);
            if recomputed != record.entry_hash {
                return ChainVerification::broken(
                    index,
                    record.seq,
                    "record hash does not match its contents",
                );
            }
            expected_prev.clone_from(&record.entry_hash);
        }
        ChainVerification::ok(self.records.len())
    }

    /// Hash over every record hash, identifying the whole evidence set.
    #[must_use]
    pub fn manifest_hash(&self) -> String {
        let mut hasher = Sha256::new();
        for record in &self.records {
            hasher.update(record.entry_hash.as_bytes());
            hasher.update(b"\n");
        }
        let digest = hasher.finalize();
        let mut out = String::with_capacity(64);
        for byte in digest {
            use std::fmt::Write;
            let _ = write!(out, "{byte:02x}");
        }
        out
    }
}

#[derive(Serialize)]
struct HashInput<'a> {
    seq: u64,
    prev_hash: &'a str,
    evidence: &'a Evidence,
}

fn record_hash(record: &EvidenceRecord) -> String {
    let input = HashInput {
        seq: record.seq,
        prev_hash: &record.prev_hash,
        evidence: &record.evidence,
    };
    match devicelab_common::canonical_json(&input) {
        Ok(json) => sha256_hex(json.as_bytes()),
        Err(err) => {
            // Serialisation of the domain types cannot fail in practice. If it
            // ever does, return a value that cannot match a stored hash so the
            // chain fails closed instead of open.
            sha256_hex(format!("serialization-error:{err}").as_bytes())
        }
    }
}

/// Error returned when an evidence file cannot be hashed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvidenceError {
    Io(String),
}

impl fmt::Display for EvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message) => write!(f, "evidence IO error: {message}"),
        }
    }
}

impl std::error::Error for EvidenceError {}

/// Create a [`File`](EvidenceKind::File) evidence record from bytes on disk.
/// The file is hashed by content; the path is stored for reference only.
pub fn evidence_from_file(
    description: impl Into<String>,
    path: impl AsRef<std::path::Path>,
) -> Result<Evidence, EvidenceError> {
    let path = path.as_ref();
    let bytes = std::fs::read(path).map_err(|err| EvidenceError::Io(err.to_string()))?;
    Ok(Evidence {
        id: uuid::Uuid::new_v4(),
        kind: EvidenceKind::File,
        description: description.into(),
        sha256: sha256_hex(&bytes),
        bytes_len: bytes.len(),
        captured_at: chrono::Utc::now(),
        payload: None,
        path: Some(path.to_string_lossy().into_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use devicelab_common::EvidenceKind;

    fn evidence(label: &str) -> Evidence {
        devicelab_common::evidence_from(EvidenceKind::RawValue, label, label)
    }

    #[test]
    fn append_links_hashes() {
        let mut chain = EvidenceChain::new();
        assert_eq!(chain.append(evidence("a")), 0);
        assert_eq!(chain.append(evidence("b")), 1);
        assert_eq!(chain.records()[0].prev_hash, GENESIS_HASH);
        assert_eq!(chain.records()[1].prev_hash, chain.records()[0].entry_hash);
        assert!(chain.verify().valid);
    }

    #[test]
    fn empty_chain_is_valid() {
        let verification = EvidenceChain::new().verify();
        assert!(verification.valid);
        assert_eq!(verification.checked, 0);
    }

    #[test]
    fn editing_a_payload_is_detected() {
        let mut chain = EvidenceChain::new();
        chain.append(evidence("a"));
        chain.append(evidence("b"));
        chain.records[0].evidence.payload = Some("tampered".into());
        let verification = chain.verify();
        assert!(!verification.valid);
        assert_eq!(verification.broken_at, Some(0));
    }

    #[test]
    fn editing_a_record_hash_is_detected() {
        let mut chain = EvidenceChain::new();
        chain.append(evidence("a"));
        chain.records[0].entry_hash = "f".repeat(64);
        let verification = chain.verify();
        assert!(!verification.valid);
        assert_eq!(verification.broken_at, Some(0));
    }

    #[test]
    fn removing_a_record_is_detected() {
        let mut chain = EvidenceChain::new();
        for label in ["a", "b", "c"] {
            chain.append(evidence(label));
        }
        chain.records.remove(1);
        chain.records[1].seq = 1;
        let verification = chain.verify();
        assert!(!verification.valid);
        assert_eq!(verification.broken_at, Some(1));
    }

    #[test]
    fn reordering_records_is_detected() {
        let mut chain = EvidenceChain::new();
        chain.append(evidence("a"));
        chain.append(evidence("b"));
        chain.records.swap(0, 1);
        assert!(!chain.verify().valid);
    }

    #[test]
    fn manifest_hash_changes_with_content() {
        // `evidence()` mints a fresh id and timestamp, so the *same* evidence
        // value must be reused to compare two chains.
        let shared = evidence("a");
        let mut first = EvidenceChain::new();
        first.append(shared.clone());
        let mut second = EvidenceChain::new();
        second.append(shared);
        assert_eq!(first.manifest_hash(), second.manifest_hash());
        second.append(evidence("b"));
        assert_ne!(first.manifest_hash(), second.manifest_hash());
    }

    #[test]
    fn hash_input_serialisation_is_stable() {
        let mut chain = EvidenceChain::new();
        chain.append(evidence("a"));
        let record = &chain.records()[0];
        assert_eq!(record_hash(record), record.entry_hash);
    }
}
