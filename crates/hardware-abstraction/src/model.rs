//! Data models exposed by every adapter. All quantities use base units:
//! bytes, hertz, degrees Celsius, milliwatt-hours, millivolts.

use devicelab_common::{DeviceClass, Platform};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SystemInfo {
    pub manufacturer: Option<String>,
    pub model: Option<String>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryModule {
    pub size_bytes: u64,
    pub speed_mt_s: Option<u32>,
    pub slot: Option<String>,
    pub kind: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub modules: Vec<MemoryModule>,
    pub channels: Option<u8>,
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
    /// Where these values came from, e.g. `smartctl --json`.
    pub source: String,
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThermalReading {
    pub sensor: String,
    pub temp_c: f64,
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
