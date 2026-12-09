//! Hardware Abstraction Layer.
//!
//! Platform adapters implement [`HardwareProvider`]. The diagnostic tests are
//! written against this trait only, so the same CPU test runs against a real
//! Linux machine and against the deterministic simulator.

pub mod exec;
pub mod json;
pub mod mock;
pub mod model;

pub use exec::{CommandOutput, CommandRunner, CommandSpec, FixtureRunner, SystemRunner};
pub use model::*;

/// Failure of a hardware data source. A provider error is never by itself
/// proof of a hardware fault; callers map it to the documented error taxonomy.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HalError {
    pub code: devicelab_common::ErrorCode,
    pub message: String,
}

impl HalError {
    #[must_use]
    pub fn new(code: devicelab_common::ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    #[must_use]
    pub fn unsupported(what: &str) -> Self {
        Self::new(
            devicelab_common::ErrorCode::UnsupportedFeature,
            format!("{what} is not exposed by this platform adapter"),
        )
    }

    #[must_use]
    pub fn unavailable(what: &str) -> Self {
        Self::new(
            devicelab_common::ErrorCode::HardwareUnavailable,
            format!("{what} was not found"),
        )
    }

    #[must_use]
    pub fn read_failed(what: &str, err: &dyn std::fmt::Display) -> Self {
        Self::new(
            devicelab_common::ErrorCode::DataReadFailure,
            format!("failed to read {what}: {err}"),
        )
    }

    #[must_use]
    pub fn denied(what: &str) -> Self {
        Self::new(
            devicelab_common::ErrorCode::PermissionDenied,
            format!("access to {what} was denied"),
        )
    }
}

impl std::fmt::Display for HalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code.code(), self.message)
    }
}

impl std::error::Error for HalError {}

/// The single interface every platform adapter implements.
///
/// Methods have conservative defaults: anything an adapter cannot observe
/// reports an explicit error or `None` instead of guessing.
pub trait HardwareProvider: Send + Sync {
    fn platform(&self) -> devicelab_common::Platform;

    fn system(&self) -> Result<SystemInfo, HalError>;

    fn cpu(&self) -> Result<CpuInfo, HalError>;

    fn memory(&self) -> Result<MemoryInfo, HalError>;

    fn storage(&self) -> Result<Vec<StorageInfo>, HalError> {
        Err(HalError::unsupported("storage enumeration"))
    }

    /// `Ok(None)` means the device genuinely has no battery (e.g. a desktop).
    fn battery(&self) -> Result<Option<BatteryInfo>, HalError> {
        Err(HalError::unsupported("battery information"))
    }

    fn gpu(&self) -> Result<Vec<GpuInfo>, HalError> {
        Err(HalError::unsupported("GPU enumeration"))
    }

    fn display(&self) -> Result<Option<DisplayInfo>, HalError> {
        Err(HalError::unsupported("display information"))
    }

    fn thermal(&self) -> Result<Vec<ThermalReading>, HalError> {
        Err(HalError::unsupported("thermal sensors"))
    }

    /// Live core clocks. Read-only; implementations must not change the
    /// governor or any tunable.
    fn cpu_frequency(&self) -> Result<CpuFrequencyInfo, HalError> {
        Err(HalError::unsupported("CPU frequency scaling"))
    }

    /// ECC memory error counters. Platforms without EDAC return an error, and
    /// callers must report NOT_AVAILABLE rather than "0 errors".
    fn memory_errors(&self) -> Result<MemoryErrorCounts, HalError> {
        Err(HalError::unsupported("memory error counters"))
    }

    /// SMART/NVMe health per storage device. Adapters may use a bounded,
    /// read-only external helper; failure is reported, never treated as health.
    fn storage_smart(&self) -> Result<Vec<StorageSmart>, HalError> {
        Err(HalError::unsupported("SMART health data"))
    }

    /// Fan rotation speeds, when the platform exposes them. A fanless device
    /// returns an error or an empty list; a stopped fan is reported, never
    /// inferred from temperature.
    fn fans(&self) -> Result<Vec<FanReading>, HalError> {
        Err(HalError::unsupported("fan sensors"))
    }

    fn network(&self) -> Result<Vec<NetworkInterface>, HalError> {
        Err(HalError::unsupported("network interfaces"))
    }

    fn audio(&self) -> Result<Vec<AudioDevice>, HalError> {
        Err(HalError::unsupported("audio devices"))
    }
}
