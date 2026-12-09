//! Data models exposed by every adapter. All quantities use base units:
//! bytes, hertz, degrees Celsius, milliwatt-hours, millivolts.
//!
//! Every optional field is optional for a reason: it is the interface, not the
//! value, that decides what an adapter can report. A `None` here means "the
//! platform did not expose a documented source", and a diagnostic must report
//! that as a coverage gap instead of substituting a default.
//!
//! Fields are only ever added: the report and evidence schemas are shared with
//! stored records, so removing or retyping a field would invalidate them.

use devicelab_common::{DeviceClass, Platform};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SystemInfo {
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    /// Collected for identity comparison. It is personal data: reports and
    /// public output must redact it (see `devicelab_security::redact_serial`)
    /// instead of printing the full value.
    pub serial: Option<String>,
    pub firmware: Option<String>,
    pub os: String,
    pub kernel: Option<String>,
    pub platform: Platform,
    pub device_class: DeviceClass,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuInfo {
    pub vendor: Option<String>,
    pub brand: String,
    pub architecture: String,
    pub physical_cores: u32,
    pub logical_cores: u32,
    pub base_mhz: Option<u32>,
    pub max_mhz: Option<u32>,
    pub features: Vec<String>,
}

/// SMBIOS error-correction capability of the array a module sits in. Only the
/// byte values documented in the SMBIOS specification are mapped; anything
/// else stays [`Self::Unknown`] rather than being guessed into `Ecc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MemoryErrorCorrection {
    /// SMBIOS value 3: no error correction.
    None,
    /// SMBIOS value 4: parity.
    Parity,
    /// SMBIOS value 5: single-bit ECC.
    SingleBitEcc,
    /// SMBIOS value 6: multi-bit ECC.
    MultiBitEcc,
    /// SMBIOS value 7: CRC.
    Crc,
    /// SMBIOS reported an unmapped or unknown value.
    Unknown,
    /// SMBIOS value 5-7: single-bit ECC, multi-bit ECC or CRC.
    Ecc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MemoryModule {
    pub size_bytes: u64,
    pub speed_mt_s: Option<u32>,
    pub slot: Option<String>,
    pub kind: Option<String>,
    /// SMBIOS Type 17 device manufacturer (characters 8+).
    pub manufacturer: Option<String>,
    /// SMBIOS Type 17 part number (characters 8+).
    pub part_number: Option<String>,
    /// SMBIOS Type 17 bank locator string.
    pub bank_locator: Option<String>,
    /// SMBIOS Type 17 configured clock speed: what the firmware actually
    /// trained the module at, which may be lower than `speed_mt_s`.
    pub configured_mt_s: Option<u32>,
    /// Configured module voltage in millivolts, when SMBIOS reports it.
    pub voltage_mv: Option<u32>,
    /// True only when SMBIOS reports an error-correcting array.
    pub ecc: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub modules: Vec<MemoryModule>,
    pub channels: Option<u8>,
    /// SMBIOS Physical Memory Array (Type 16) field. `None` when no array
    /// structure was decoded.
    pub error_correction: Option<MemoryErrorCorrection>,
    /// SMBIOS memory devices the firmware enumerates, empty slots included.
    pub slots_total: Option<u32>,
    /// Slots that reported a size.
    pub slots_populated: Option<u32>,
    /// Where the module list came from, so a synthetic entry is distinguishable
    /// from a decoded one.
    pub modules_source: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StorageKind {
    Nvme,
    Ssd,
    Hdd,
    SdMmc,
    Virtual,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SmartData {
    pub health: Option<String>,
    pub power_on_hours: Option<u64>,
    pub unsafe_shutdowns: Option<u64>,
    pub media_errors: Option<u64>,
    pub wear_percent_used: Option<f64>,
    pub reallocated_sectors: Option<u64>,
    /// NVMe `num_err_log_entries`: entries persisted in the error log.
    pub error_log_entries: Option<u64>,
    /// NVMe available spare, percent. Drives report a spare threshold
    /// separately, so this value alone is not a failure.
    pub available_spare_percent: Option<f64>,
    /// NVMe `critical_warning` bit field, raw. Bits are defined by NVMe 1.3+.
    pub critical_warning_raw: Option<u8>,
    /// NVMe data units written (1000 × 512-byte units). Absolute wear volume,
    /// unlike `wear_percent_used`.
    pub data_units_written: Option<u64>,
    /// NVMe data units read.
    pub data_units_read: Option<u64>,
    /// Where these values came from, e.g. `smartctl --json`.
    pub source: String,
}

impl SmartData {
    /// NVMe critical warning bits, decoded. Only bits with a documented name
    /// are returned; the raw value stays available for the report.
    #[must_use]
    pub fn critical_warnings(&self) -> Vec<&'static str> {
        let Some(raw) = self.critical_warning_raw else {
            return Vec::new();
        };
        [
            (0x01, "spare space below threshold"),
            (0x02, "temperature exceeded a critical threshold"),
            (0x04, "device reliability degraded"),
            (0x08, "media placed in read-only mode"),
            (0x10, "volatile memory backup failed"),
        ]
        .iter()
        .filter(|(bit, _)| raw & bit != 0)
        .map(|(_, name)| *name)
        .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageInfo {
    pub device: String,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub firmware: Option<String>,
    pub capacity_bytes: u64,
    pub kind: StorageKind,
    pub temperature_c: Option<f64>,
    pub smart: Option<SmartData>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BatteryStatus {
    Charging,
    Discharging,
    Full,
    NotCharging,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatteryInfo {
    pub device: String,
    pub design_capacity_mwh: Option<f64>,
    pub full_charge_capacity_mwh: Option<f64>,
    pub charge_cycles: Option<u32>,
    pub voltage_mv: Option<f64>,
    pub temperature_c: Option<f64>,
    pub current_ma: Option<f64>,
    pub status: BatteryStatus,
    /// Optional source note so the report can state where the numbers came from.
    pub source: String,
}

impl BatteryInfo {
    /// Health ratio between 0 and 1, only when both capacities are known.
    #[must_use]
    pub fn health_ratio(&self) -> Option<f64> {
        match (self.full_charge_capacity_mwh, self.design_capacity_mwh) {
            (Some(full), Some(design)) if design > 0.0 => Some((full / design).clamp(0.0, 1.5)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuInfo {
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub vram_bytes: Option<u64>,
    pub driver: Option<String>,
    /// PCI vendor:device identifiers when available, e.g. `10de:2489`.
    pub pci_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplayInfo {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: Option<f32>,
    pub hdr: bool,
    pub name: Option<String>,
    /// EDID descriptor range limits: the panel's declared refresh range. A
    /// range is a capability statement, not a measurement of the active mode.
    pub refresh_min_hz: Option<f32>,
    pub refresh_max_hz: Option<f32>,
    /// Preferred timing from EDID, when the connector exposes one.
    pub preferred_refresh_hz: Option<f32>,
    /// Connector signal depth from the DRM `bpc` attribute, when readable.
    pub color_depth_bpc: Option<u32>,
    /// Declared physical size in millimetres, from the EDID descriptor block.
    pub physical_width_mm: Option<u32>,
    pub physical_height_mm: Option<u32>,
    /// Panel manufacturing year from the EDID descriptor, when declared. A
    /// panel date is a *panel* date and says nothing about the rest of the
    /// device, so it is reported separately from the device serial.
    pub panel_manufactured_year: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThermalReading {
    pub sensor: String,
    pub temp_c: f64,
}

/// One fan channel. Rotation speed is an observation about the cooling path,
/// not a temperature; callers must not treat a low reading as a hardware fault
/// because a fan can be deliberately idle at low temperature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FanReading {
    /// Sensor label as the kernel reports it, e.g. `cpu_fan` or `fan1`.
    pub sensor: String,
    pub rpm: u32,
}

/// One live frequency sample for a logical CPU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreFrequency {
    pub cpu: u32,
    /// Current clock, MHz, as reported by the kernel.
    pub current_mhz: u32,
    /// Lowest clock the policy allows, MHz.
    pub min_mhz: Option<u32>,
    /// Policy ceiling (`scaling_max_freq`), MHz.
    pub max_mhz: Option<u32>,
    /// Hardware ceiling (`cpuinfo_max_freq`), MHz. May be higher than
    /// `max_mhz` when firmware or a thermal policy caps the core.
    pub rated_max_mhz: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuFrequencyInfo {
    pub governor: Option<String>,
    pub driver: Option<String>,
    pub cores: Vec<CoreFrequency>,
    /// Where the values came from, e.g. `sysfs cpufreq`.
    pub source: String,
}

/// ECC memory error counters. Only platforms with an EDAC driver expose them;
/// absence is a coverage gap and never evidence that memory is healthy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryErrorCounts {
    pub correctable: u64,
    pub uncorrectable: u64,
    pub controllers: u32,
    pub source: String,
}

/// SMART health for one storage device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageSmart {
    pub device: String,
    pub temperature_c: Option<f64>,
    pub smart: SmartData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LinkKind {
    Ethernet,
    Wifi,
    Loopback,
    Virtual,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkInterface {
    pub name: String,
    pub kind: LinkKind,
    pub state: String,
    pub speed_mbps: Option<u64>,
    /// MAC addresses are personal data; adapters may leave this empty.
    pub mac_redacted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDevice {
    pub name: String,
    pub direction: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_health_requires_both_capacities() {
        let mut info = BatteryInfo {
            device: "BAT0".into(),
            design_capacity_mwh: None,
            full_charge_capacity_mwh: Some(40_000.0),
            charge_cycles: None,
            voltage_mv: None,
            temperature_c: None,
            current_ma: None,
            status: BatteryStatus::Unknown,
            source: "test".into(),
        };
        assert_eq!(info.health_ratio(), None);
        info.design_capacity_mwh = Some(50_000.0);
        assert!((info.health_ratio().unwrap() - 0.8).abs() < f64::EPSILON);
    }

    #[test]
    fn battery_health_is_zero_safe() {
        let info = BatteryInfo {
            device: "BAT0".into(),
            design_capacity_mwh: Some(0.0),
            full_charge_capacity_mwh: Some(10.0),
            charge_cycles: None,
            voltage_mv: None,
            temperature_c: None,
            current_ma: None,
            status: BatteryStatus::Unknown,
            source: "test".into(),
        };
        assert_eq!(info.health_ratio(), None);
    }
}
