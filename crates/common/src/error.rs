//! A fixed, documented error taxonomy.
//!
//! Every diagnostic failure is mapped to one of these codes so that reports,
//! logs and the UI agree on what happened. A code never claims more than the
//! evidence supports: in particular [`ErrorCode::UnsupportedFeature`] and
//! [`ErrorCode::PermissionDenied`] are not hardware faults.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Severity of a condition, independent of the device verdict.
///
/// Severity describes how urgently an operator should look at a condition. It
/// is deliberately separate from [`crate::TestStatus`]: an unsupported sensor
/// is low severity, a failed disk is high severity, and neither is a verdict
/// about the whole device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Severity {
    /// Informational; no action needed for the current run.
    Low,
    /// Warrants a follow-up check before the device is trusted.
    Medium,
    /// Blocks a positive verdict until resolved.
    High,
}

/// Stable error codes. The string form (`DL-E-*`) is part of the public
/// contract and must not change between minor releases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    HardwareUnavailable,
    UnsupportedFeature,
    PermissionDenied,
    DriverUnavailable,
    ThermalLimitExceeded,
    TestTimeout,
    DeviceDisconnected,
    DataReadFailure,
    InvalidMeasurement,
    StorageFailure,
    UserCancelled,
    PluginSignatureInvalid,
    PluginIncompatible,
}

impl ErrorCode {
    /// Every code, used by documentation tests and the report generator.
    pub const ALL: [Self; 13] = [
        Self::HardwareUnavailable,
        Self::UnsupportedFeature,
        Self::PermissionDenied,
        Self::DriverUnavailable,
        Self::ThermalLimitExceeded,
        Self::TestTimeout,
        Self::DeviceDisconnected,
        Self::DataReadFailure,
        Self::InvalidMeasurement,
        Self::StorageFailure,
        Self::UserCancelled,
        Self::PluginSignatureInvalid,
        Self::PluginIncompatible,
    ];

    /// Stable machine readable identifier.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::HardwareUnavailable => "DL-E-HW-001",
            Self::UnsupportedFeature => "DL-E-HW-002",
            Self::PermissionDenied => "DL-E-PERM-001",
            Self::DriverUnavailable => "DL-E-DRV-001",
            Self::ThermalLimitExceeded => "DL-E-THERM-001",
            Self::TestTimeout => "DL-E-TEST-001",
            Self::DeviceDisconnected => "DL-E-HW-003",
            Self::DataReadFailure => "DL-E-DATA-001",
            Self::InvalidMeasurement => "DL-E-DATA-002",
            Self::StorageFailure => "DL-E-STORE-001",
            Self::UserCancelled => "DL-E-TEST-002",
            Self::PluginSignatureInvalid => "DL-E-PLUG-001",
            Self::PluginIncompatible => "DL-E-PLUG-002",
        }
    }

    /// Short English description.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::HardwareUnavailable => "The requested hardware was not found",
            Self::UnsupportedFeature => "The feature is not supported on this platform or device",
            Self::PermissionDenied => "The operating system denied access",
            Self::DriverUnavailable => "The required driver or interface is missing",
            Self::ThermalLimitExceeded => "A thermal safety limit was reached",
            Self::TestTimeout => "The test did not finish within its time budget",
            Self::DeviceDisconnected => "The device disappeared during the test",
            Self::DataReadFailure => "A hardware data source could not be read",
            Self::InvalidMeasurement => "A measurement was outside plausible bounds",
            Self::StorageFailure => "Writing or reading diagnostic storage failed",
            Self::UserCancelled => "The user cancelled the operation",
            Self::PluginSignatureInvalid => "A plugin signature or hash did not verify",
            Self::PluginIncompatible => "A plugin targets an incompatible API version",
        }
    }

    /// Most likely cause, phrased as a hypothesis rather than a verdict.
    #[must_use]
    pub const fn probable_cause(self) -> &'static str {
        match self {
            Self::HardwareUnavailable => "Device not present, disabled in firmware, or not exposed",
            Self::UnsupportedFeature => "Platform API or device class lacks the capability",
            Self::PermissionDenied => "Missing privilege or sandbox restriction",
            Self::DriverUnavailable => "Driver not installed or interface not exposed",
            Self::ThermalLimitExceeded => "Sustained load, blocked airflow or failing cooling",
            Self::TestTimeout => "Test budget too small or the device stalled",
            Self::DeviceDisconnected => "Physical disconnect or bus reset",
            Self::DataReadFailure => "Transient read error or malformed virtual file",
            Self::InvalidMeasurement => "Sensor glitch or uncalibrated source",
            Self::StorageFailure => "Disk full, read-only target or permission problem",
            Self::UserCancelled => "Operator stopped the run",
            Self::PluginSignatureInvalid => "Tampered manifest, wrong key or corrupted file",
            Self::PluginIncompatible => "Plugin built for a different API major version",
        }
    }

    /// Operational guidance for the operator.
    #[must_use]
    pub const fn mitigation(self) -> &'static str {
        match self {
            Self::HardwareUnavailable => {
                "Confirm the component is installed and enabled, then retest"
            }
            Self::UnsupportedFeature => "Record as NOT_AVAILABLE; do not treat it as a failure",
            Self::PermissionDenied => "Rerun with the minimum required privilege or change policy",
            Self::DriverUnavailable => "Install the vendor driver or use the boot environment",
            Self::ThermalLimitExceeded => {
                "Let the device cool, inspect fans and vents, then retest"
            }
            Self::TestTimeout => "Increase the per-test budget or investigate the stall",
            Self::DeviceDisconnected => "Reseat the device and rerun the test",
            Self::DataReadFailure => "Retry; if persistent, capture the raw source as evidence",
            Self::InvalidMeasurement => "Re-read the sensor and cross-check a second source",
            Self::StorageFailure => {
                "Check free space and write permissions for the report directory"
            }
            Self::UserCancelled => "No action required",
            Self::PluginSignatureInvalid => {
                "Reject the plugin; obtain a signed build from the publisher"
            }
            Self::PluginIncompatible => "Update the plugin or DeviceLab to a matching API version",
        }
    }

    /// Severity of the condition itself, not of the device.
    #[must_use]
    pub const fn severity(self) -> Severity {
        match self {
            Self::ThermalLimitExceeded | Self::StorageFailure => Severity::High,
            Self::HardwareUnavailable
            | Self::DeviceDisconnected
            | Self::InvalidMeasurement
            | Self::PluginSignatureInvalid => Severity::Medium,
            Self::UnsupportedFeature
            | Self::PermissionDenied
            | Self::DriverUnavailable
            | Self::TestTimeout
            | Self::DataReadFailure
            | Self::UserCancelled
            | Self::PluginIncompatible => Severity::Low,
        }
    }

    /// Whether retrying the same operation may succeed without intervention.
    #[must_use]
    pub const fn retryable(self) -> bool {
        matches!(
            self,
            Self::DataReadFailure
                | Self::TestTimeout
                | Self::DeviceDisconnected
                | Self::InvalidMeasurement
        )
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.code(), self.description())
    }
}

/// A diagnostic error with a stable code and a human readable message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestError {
    pub code: ErrorCode,
    pub message: String,
}

impl TestError {
    #[must_use]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for TestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.code(), self.message)
    }
}

impl std::error::Error for TestError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_stable() {
        let mut seen = std::collections::BTreeSet::new();
        for code in ErrorCode::ALL {
            assert!(seen.insert(code.code()), "duplicate code {}", code.code());
            assert!(code.code().starts_with("DL-E-"));
            assert!(!code.description().is_empty());
            assert!(!code.mitigation().is_empty());
            assert!(!code.probable_cause().is_empty());
        }
        assert_eq!(seen.len(), ErrorCode::ALL.len());
    }

    #[test]
    fn unsupported_is_not_high_severity() {
        assert_eq!(ErrorCode::UnsupportedFeature.severity(), Severity::Low);
        assert_eq!(ErrorCode::ThermalLimitExceeded.severity(), Severity::High);
    }
}
