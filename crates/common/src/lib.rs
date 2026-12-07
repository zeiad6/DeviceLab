//! Domain types shared by every DeviceLab component.
//!
//! The types in this crate deliberately encode the project's core honesty
//! rule: a test that did not run, or that the hardware cannot support, is
//! never represented as a pass. Every verdict carries evidence, a confidence
//! value and a capture timestamp.

pub mod canonical;
pub mod error;
pub mod types;

pub use canonical::canonical_json;
pub use error::{ErrorCode, Severity, TestError};
pub use types::{
    Component, DeviceClass, Evidence, EvidenceKind, InspectionMode, Measurement, Platform,
    RiskLevel, TestOutcome, TestStatus, confidence, evidence_from, sha256_hex,
};

/// Version of the DeviceLab diagnostic contract (test ids, report schema).
pub const CONTRACT_VERSION: u32 = 1;

/// Human readable tool version taken from the crate version.
pub fn tool_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
