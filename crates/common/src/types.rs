//! Shared domain records.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::{ErrorCode, TestError};

/// Outcome vocabulary. Only [`TestStatus::Pass`] means the test executed and
/// the device met the criterion. `NotAvailable`, `NotTested` and
/// `Inconclusive` never count as a pass anywhere in the codebase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TestStatus {
    Pass,
    Fail,
    Warning,
    NotAvailable,
    NotTested,
    Inconclusive,
}

impl TestStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Fail => "FAIL",
            Self::Warning => "WARNING",
            Self::NotAvailable => "NOT_AVAILABLE",
            Self::NotTested => "NOT_TESTED",
            Self::Inconclusive => "INCONCLUSIVE",
        }
    }

    /// Text symbol used alongside colour so status never relies on colour alone.
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Pass => "OK",
            Self::Fail => "X",
            Self::Warning => "!",
            Self::NotAvailable => "-",
            Self::NotTested => ".",
            Self::Inconclusive => "?",
        }
    }

    /// True only when the test executed and satisfied its criterion.
    #[must_use]
    pub const fn is_pass(self) -> bool {
        matches!(self, Self::Pass)
    }

    /// True when a verdict about the device was produced.
    #[must_use]
    pub const fn has_verdict(self) -> bool {
        matches!(self, Self::Pass | Self::Fail | Self::Warning)
    }

    /// True when the test actually produced data about the device.
    #[must_use]
    pub const fn was_executed(self) -> bool {
        matches!(
            self,
            Self::Pass | Self::Fail | Self::Warning | Self::Inconclusive
        )
    }
}

/// Hardware component taxonomy used for scoring, filtering and reporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Component {
    Cpu,
    Gpu,
    Memory,
    Storage,
    Battery,
    Display,
    Audio,
    Camera,
    Network,
    Ports,
    Thermal,
    Sensors,
    System,
    Other,
}

impl Component {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Gpu => "GPU",
            Self::Memory => "RAM",
            Self::Storage => "STORAGE",
            Self::Battery => "BATTERY",
            Self::Display => "DISPLAY",
            Self::Audio => "AUDIO",
            Self::Camera => "CAMERA",
            Self::Network => "NETWORK",
            Self::Ports => "PORTS",
            Self::Thermal => "THERMAL",
            Self::Sensors => "SENSORS",
            Self::System => "SYSTEM",
            Self::Other => "OTHER",
        }
    }

    #[must_use]
    pub const fn name_ar(self) -> &'static str {
        match self {
            Self::Cpu => "المعالج",
            Self::Gpu => "كرت الرسوميات",
            Self::Memory => "الذاكرة",
            Self::Storage => "التخزين",
            Self::Battery => "البطارية",
            Self::Display => "الشاشة",
            Self::Audio => "الصوت",
            Self::Camera => "الكاميرا",
            Self::Network => "الاتصال",
            Self::Ports => "المنافذ",
            Self::Thermal => "التبريد",
            Self::Sensors => "الحساسات",
            Self::System => "النظام",
            Self::Other => "أخرى",
        }
    }
}

/// Device classes drive score weights; a desktop is never penalised for a
/// battery it cannot have.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeviceClass {
    Desktop,
    Laptop,
    Phone,
    Tablet,
    Console,
    /// No trustworthy class was detected. Never guessed from a form factor.
    #[default]
    Unknown,
}

impl DeviceClass {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Desktop => "DESKTOP",
            Self::Laptop => "LAPTOP",
            Self::Phone => "PHONE",
            Self::Tablet => "TABLET",
            Self::Console => "CONSOLE",
            Self::Unknown => "UNKNOWN",
        }
    }
}

/// Operating environment that produced the evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Platform {
    Windows,
    Linux,
    MacOs,
    Android,
    Ios,
    BootEnvironment,
    Unknown,
}

impl Default for Platform {
    /// Unknown, never a guessed platform. An adapter must state what it runs on.
    fn default() -> Self {
        Self::Unknown
    }
}

impl Platform {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "WINDOWS",
            Self::Linux => "LINUX",
            Self::MacOs => "MACOS",
            Self::Android => "ANDROID",
            Self::Ios => "IOS",
            Self::BootEnvironment => "BOOT_ENVIRONMENT",
            Self::Unknown => "UNKNOWN",
        }
    }

    /// Current build platform, used to select the default adapter.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "android") {
            Self::Android
        } else if cfg!(target_os = "ios") {
            Self::Ios
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Unknown
        }
    }
}

/// Inspection depth selected by the operator. Ordering matters: a Standard run
/// includes every Quick test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InspectionMode {
    Quick,
    Standard,
    Extended,
}

impl InspectionMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Quick => "QUICK",
            Self::Standard => "STANDARD",
            Self::Extended => "EXTENDED",
        }
    }
}

/// Risk of executing a test. High risk tests require explicit consent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RiskLevel {
    Safe,
    Low,
    Medium,
    High,
}

impl RiskLevel {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Safe => "SAFE",
            Self::Low => "LOW",
            Self::Medium => "MEDIUM",
            Self::High => "HIGH",
        }
    }
}

/// A single numeric observation with its provenance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Measurement {
    pub name: String,
    pub value: f64,
    pub unit: String,
    pub source: String,
    pub captured_at: DateTime<Utc>,
}

impl Measurement {
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        value: f64,
        unit: impl Into<String>,
        source: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            value,
            unit: unit.into(),
            source: source.into(),
            captured_at: Utc::now(),
        }
    }
}

/// Kind of evidence attached to a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EvidenceKind {
    /// Structured or textual data captured directly from the device.
    RawValue,
    /// A log excerpt produced by the diagnostic engine.
    Log,
    /// A file on disk referenced by path and hash.
    File,
    /// A user-assisted observation (photo, checklist answer).
    UserObservation,
}

impl EvidenceKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RawValue => "RAW_VALUE",
            Self::Log => "LOG",
            Self::File => "FILE",
            Self::UserObservation => "USER_OBSERVATION",
        }
    }
}

/// Tamper-evident evidence record. `sha256` is computed over the payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub id: Uuid,
    pub kind: EvidenceKind,
    pub description: String,
    pub sha256: String,
    pub bytes_len: usize,
    pub captured_at: DateTime<Utc>,
    /// Inline payload for small evidence. Large files are referenced by path.
    pub payload: Option<String>,
    pub path: Option<String>,
}

/// Create evidence from an in-memory payload and hash it with SHA-256.
#[must_use]
pub fn evidence_from(
    kind: EvidenceKind,
    description: impl Into<String>,
    payload: &str,
) -> Evidence {
    Evidence {
        id: Uuid::new_v4(),
        kind,
        description: description.into(),
        sha256: sha256_hex(payload.as_bytes()),
        bytes_len: payload.len(),
        captured_at: Utc::now(),
        payload: Some(payload.to_owned()),
        path: None,
    }
}

/// Lowercase hex SHA-256 of arbitrary bytes.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Clamp a confidence value into the documented 0.0..=1.0 range.
#[must_use]
pub fn confidence(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

/// Result of one executed test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestOutcome {
    pub test_id: String,
    /// Component the test belongs to. Stamped by the orchestrator from the
    /// test definition so scoring and reporting never need a side table.
    pub component: Component,
    pub status: TestStatus,
    /// 0.0..=1.0 confidence in the verdict, not in the hardware.
    pub confidence: f32,
    pub measurements: Vec<Measurement>,
    pub evidence: Vec<Evidence>,
    pub duration_ms: u64,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub error: Option<TestError>,
    pub notes: Vec<String>,
}

impl Default for TestOutcome {
    fn default() -> Self {
        let now = Utc::now();
        Self {
            test_id: String::new(),
            component: Component::Other,
            status: TestStatus::NotTested,
            confidence: 0.0,
            measurements: Vec::new(),
            evidence: Vec::new(),
            duration_ms: 0,
            started_at: now,
            finished_at: now,
            error: None,
            notes: Vec::new(),
        }
    }
}

impl TestOutcome {
    /// Build a finished outcome with duration derived from the timestamps.
    #[must_use]
    pub fn completed(
        test_id: impl Into<String>,
        status: TestStatus,
        confidence: f32,
        started_at: DateTime<Utc>,
    ) -> Self {
        let finished_at = Utc::now();
        let duration_ms = (finished_at - started_at).num_milliseconds().max(0) as u64;
        Self {
            test_id: test_id.into(),
            status,
            confidence: confidence_checked(confidence),
            duration_ms,
            started_at,
            finished_at,
            ..Self::default()
        }
    }

    #[must_use]
    pub const fn has_verdict(&self) -> bool {
        self.status.has_verdict()
    }

    #[must_use]
    pub fn fail_with(
        test_id: impl Into<String>,
        code: ErrorCode,
        message: impl Into<String>,
    ) -> Self {
        let started = Utc::now();
        let mut outcome = Self::completed(test_id, TestStatus::Inconclusive, 0.0, started);
        outcome.error = Some(TestError::new(code, message));
        outcome
    }
}

fn confidence_checked(value: f32) -> f32 {
    crate::types::confidence(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pass_is_a_pass() {
        for status in [
            TestStatus::Fail,
            TestStatus::Warning,
            TestStatus::NotAvailable,
            TestStatus::NotTested,
            TestStatus::Inconclusive,
        ] {
            assert!(!status.is_pass(), "{status:?} must not count as a pass");
        }
        assert!(TestStatus::Pass.is_pass());
    }

    #[test]
    fn not_tested_and_not_available_are_not_executed() {
        assert!(!TestStatus::NotTested.was_executed());
        assert!(!TestStatus::NotAvailable.was_executed());
        assert!(TestStatus::Inconclusive.was_executed());
    }

    #[test]
    fn confidence_is_clamped_and_nan_safe() {
        assert_eq!(confidence(-1.0), 0.0);
        assert_eq!(confidence(2.0), 1.0);
        assert_eq!(confidence(f32::NAN), 0.0);
        assert_eq!(confidence(0.42), 0.42);
    }

    #[test]
    fn evidence_hash_matches_payload() {
        let ev = evidence_from(EvidenceKind::RawValue, "cpu", "{\"cores\":8}");
        assert_eq!(ev.sha256, sha256_hex(b"{\"cores\":8}"));
        assert_eq!(ev.bytes_len, b"{\"cores\":8}".len());
    }

    #[test]
    fn outcome_duration_is_non_negative() {
        let outcome = TestOutcome::completed("x", TestStatus::Pass, 1.0, Utc::now());
        assert!(outcome.duration_ms < 5_000);
        assert!(outcome.finished_at >= outcome.started_at);
    }

    #[test]
    fn fail_with_is_not_a_fail_status() {
        let outcome = TestOutcome::fail_with("cpu.identify", ErrorCode::TestTimeout, "slow");
        assert_eq!(outcome.status, TestStatus::Inconclusive);
        assert_eq!(outcome.error.unwrap().code, ErrorCode::TestTimeout);
    }
}
