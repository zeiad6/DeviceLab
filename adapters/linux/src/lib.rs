//! Linux hardware provider.
//!
//! Every value comes from a documented kernel interface: `/proc/cpuinfo`,
//! `/proc/meminfo`, `/proc/asound/cards`, `/sys/class/thermal`,
//! `/sys/class/power_supply`, `/sys/block`, `/sys/class/net`,
//! `/sys/class/drm` and DMI. Sources that are absent return an explicit
//! [`HalError`] or `None`; nothing is guessed.
//!
//! GPU memory size and display refresh rate are not exposed by the kernel
//! interfaces used here, so they are reported as unknown. SMART is read with a
//! bounded, read-only `smartctl --json` call when the binary and device node are
//! accessible; otherwise the reason is reported and the test stays
//! NOT_AVAILABLE. Nothing is guessed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use devicelab_common::{DeviceClass, Platform};
use devicelab_hal::{
    AudioDevice, BatteryInfo, BatteryStatus, CoreFrequency, CpuFrequencyInfo, CpuInfo, DisplayInfo,
    GpuInfo, HalError, HardwareProvider, LinkKind, MemoryErrorCounts, MemoryInfo, MemoryModule,
    NetworkInterface, SmartData, StorageInfo, StorageKind, StorageSmart, SystemInfo,
    ThermalReading,
};

/// Provider rooted at a filesystem prefix. Use [`LinuxProvider::new`] for the
/// live system and [`LinuxProvider::with_root`] for fixture tests.
///
/// External helpers are only used for the live system: a fixture root never
/// executes host binaries, so tests stay deterministic and cannot touch real
/// block devices.
#[derive(Debug, Clone)]
pub struct LinuxProvider {
    root: PathBuf,
    external_tools: bool,
}

impl Default for LinuxProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxProvider {
    #[must_use]
    pub fn new() -> Self {
        Self {
            root: PathBuf::from("/"),
            external_tools: true,
        }
    }

    #[must_use]
    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            external_tools: false,
        }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn read(&self, relative: &str, what: &str) -> Result<String, HalError> {
        std::fs::read_to_string(self.path(relative))
            .map_err(|err| HalError::read_failed(what, &err))
    }

    fn read_optional(&self, relative: &str) -> Option<String> {
        std::fs::read_to_string(self.path(relative))
            .ok()
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
    }

    fn read_trimmed(&self, relative: &str) -> Option<String> {
        self.read_optional(relative)
    }

    fn has_battery(&self) -> bool {
        let Ok(entries) = std::fs::read_dir(self.path("sys/class/power_supply")) else {
            return false;
        };
        for entry in entries.flatten() {
            let kind = std::fs::read_to_string(entry.path().join("type")).unwrap_or_default();
            if kind.trim().eq_ignore_ascii_case("battery") {
                return true;
            }
        }
        false
    }

    fn detect_device_class(&self) -> DeviceClass {
        if cfg!(target_os = "android") {
            return DeviceClass::Phone;
        }
        if let Some(chassis) = self
            .read_trimmed("sys/class/dmi/id/chassis_type")
            .and_then(|value| value.parse::<u32>().ok())
        {
            return match chassis {
                8 | 9 | 10 | 14 | 30 | 31 | 32 => DeviceClass::Laptop,
                3 | 4 | 5 | 6 | 7 | 15 | 16 | 17 | 23 => DeviceClass::Desktop,
                _ => DeviceClass::Unknown,
            };
        }
        if self.has_battery() {
            DeviceClass::Laptop
        } else {
            DeviceClass::Desktop
        }
    }
}

impl HardwareProvider for LinuxProvider {
    fn platform(&self) -> Platform {
        Platform::Linux
    }

    fn system(&self) -> Result<SystemInfo, HalError> {
        let os = self
            .read_optional("etc/os-release")
            .map(|text| parse_os_release(&text))
            .unwrap_or_else(|| "Linux (unknown distribution)".to_owned());
        Ok(SystemInfo {
            manufacturer: self.read_trimmed("sys/class/dmi/id/sys_vendor"),
            model: self.read_trimmed("sys/class/dmi/id/product_name"),
            serial: self.read_trimmed("sys/class/dmi/id/product_serial"),
            firmware: self
                .read_trimmed("sys/class/dmi/id/bios_version")
                .map(|version| {
                    self.read_trimmed("sys/class/dmi/id/bios_date")
                        .map_or(version.clone(), |date| format!("{version} ({date})"))
                }),
            os,
            kernel: self.read_trimmed("proc/sys/kernel/osrelease"),
            platform: Platform::Linux,
            device_class: self.detect_device_class(),
        })
    }

    fn cpu(&self) -> Result<CpuInfo, HalError> {
        let text = self.read("proc/cpuinfo", "proc/cpuinfo")?;
        let mut cpu = parse_cpuinfo(&text);
        if let Some(max_khz) = self
            .read_trimmed("sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq")
            .and_then(|value| value.parse::<u32>().ok())
        {
            cpu.max_mhz = Some(max_khz / 1000);
        }
        if let Some(base_khz) = self
            .read_trimmed("sys/devices/system/cpu/cpu0/cpufreq/base_frequency")
            .and_then(|value| value.parse::<u32>().ok())
        {
            cpu.base_mhz = Some(base_khz / 1000);
        }
        Ok(cpu)
    }

    fn memory(&self) -> Result<MemoryInfo, HalError> {
        let text = self.read("proc/meminfo", "proc/meminfo")?;
        Ok(parse_meminfo(&text))
    }

    fn storage(&self) -> Result<Vec<StorageInfo>, HalError> {
        let block_dir = self.path("sys/block");
        let entries = std::fs::read_dir(&block_dir)
            .map_err(|err| HalError::read_failed("sys/block", &err))?;
        let mut devices = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("loop") || name.starts_with("ram") || name.starts_with("zram") {
                continue;
            }
            let base = format!("sys/block/{name}");
            let sectors = self
                .read_trimmed(&format!("{base}/size"))
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
            let rotational = self
                .read_trimmed(&format!("{base}/queue/rotational"))
                .and_then(|value| value.parse::<u8>().ok())
                .unwrap_or(1);
            let kind = storage_kind(&name, rotational);
            devices.push(StorageInfo {
                device: name.clone(),
                model: self.read_trimmed(&format!("{base}/device/model")),
                serial: self.read_trimmed(&format!("{base}/device/serial")),
                firmware: self.read_trimmed(&format!("{base}/device/firmware_rev")),
                capacity_bytes: sectors.saturating_mul(512),
                kind,
                temperature_c: None,
                // SMART requires a privileged ioctl or smartctl; not claimed here.
                smart: None,
            });
        }
        devices.sort_by(|a, b| a.device.cmp(&b.device));
        Ok(devices)
    }

    fn battery(&self) -> Result<Option<BatteryInfo>, HalError> {
        let supply_dir = self.path("sys/class/power_supply");
        let entries = std::fs::read_dir(&supply_dir)
            .map_err(|err| HalError::read_failed("sys/class/power_supply", &err))?;
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let mut fields = BTreeMap::new();
            let Ok(files) = std::fs::read_dir(entry.path()) else {
                continue;
            };
            for file in files.flatten() {
                if let Ok(value) = std::fs::read_to_string(file.path()) {
                    fields.insert(
                        file.file_name().to_string_lossy().into_owned(),
                        value.trim().to_owned(),
                    );
                }
            }
            if fields
                .get("type")
                .is_some_and(|kind| kind.eq_ignore_ascii_case("battery"))
            {
                found.push(battery_from_values(
                    &name,
                    "sysfs /sys/class/power_supply",
                    &fields,
                ));
            }
        }
        Ok(found.into_iter().next())
    }

    fn gpu(&self) -> Result<Vec<GpuInfo>, HalError> {
        let drm_dir = self.path("sys/class/drm");
        let entries = std::fs::read_dir(&drm_dir)
            .map_err(|err| HalError::read_failed("sys/class/drm", &err))?;
        let mut gpus = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("card") || name.contains('-') {
                continue;
            }
            let base = format!("sys/class/drm/{name}/device");
            let vendor_id = self
                .read_trimmed(&format!("{base}/vendor"))
                .map(|value| value.trim_start_matches("0x").to_ascii_lowercase());
            let device_id = self
                .read_trimmed(&format!("{base}/device"))
                .map(|value| value.trim_start_matches("0x").to_ascii_lowercase());
            let vendor = vendor_id.as_deref().and_then(gpu_vendor_name);
            let model = match (&vendor, &device_id) {
                (Some(vendor), Some(id)) => Some(format!("{vendor} GPU ({id})")),
                (Some(vendor), None) => Some(format!("{vendor} GPU")),
                _ => None,
            };
            gpus.push(GpuInfo {
                vendor: vendor.map(str::to_owned),
                model,
                vram_bytes: None,
                driver: self.read_trimmed(&format!("{base}/driver/module/version")),
                pci_id: match (&vendor_id, &device_id) {
                    (Some(vendor), Some(device)) => Some(format!("{vendor}:{device}")),
                    _ => None,
                },
            });
        }
        gpus.sort_by(|a, b| a.pci_id.cmp(&b.pci_id));
        Ok(gpus)
    }

    fn display(&self) -> Result<Option<DisplayInfo>, HalError> {
        let drm_dir = self.path("sys/class/drm");
        let entries = std::fs::read_dir(&drm_dir)
            .map_err(|err| HalError::read_failed("sys/class/drm", &err))?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.contains('-') {
                continue;
            }
            let status = self.read_trimmed(&format!("sys/class/drm/{name}/status"));
            if status.as_deref() != Some("connected") {
                continue;
            }
            let Some(mode) = self
                .read_trimmed(&format!("sys/class/drm/{name}/modes"))
                .and_then(|text| text.lines().next().map(str::to_owned))
            else {
                continue;
            };
            if let Some((width, height)) = parse_drm_mode(&mode) {
                return Ok(Some(DisplayInfo {
                    width,
                    height,
                    refresh_hz: None,
                    hdr: false,
                    name: Some(name),
                }));
            }
        }
        Ok(None)
    }

    fn thermal(&self) -> Result<Vec<ThermalReading>, HalError> {
        let thermal_dir = self.path("sys/class/thermal");
        let entries = std::fs::read_dir(&thermal_dir)
            .map_err(|err| HalError::read_failed("sys/class/thermal", &err))?;
        let mut readings = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("thermal_zone") {
                continue;
            }
            let Some(raw) = self.read_trimmed(&format!("sys/class/thermal/{name}/temp")) else {
                continue;
            };
            let Some(temp_c) = parse_thermal_value(&raw) else {
                continue;
            };
            // Some Android zones expose sentinels such as -273 C for a sensor
            // that is not calibrated. Reporting those as temperatures would
            // pollute the evidence, so they are ignored.
            if !(-40.0..=150.0).contains(&temp_c) {
                continue;
            }
            let sensor = self
                .read_trimmed(&format!("sys/class/thermal/{name}/type"))
                .unwrap_or(name);
            readings.push(ThermalReading { sensor, temp_c });
        }
        readings.sort_by(|a, b| a.sensor.cmp(&b.sensor));
        Ok(readings)
    }

    fn cpu_frequency(&self) -> Result<CpuFrequencyInfo, HalError> {
        let online = self
            .read_optional("sys/devices/system/cpu/online")
            .ok_or_else(|| HalError::unavailable("CPU frequency scaling (no online CPU list)"))?;
        let cpus = parse_cpu_list(&online)
            .ok_or_else(|| HalError::read_failed("sys/devices/system/cpu/online", &online))?;
        let mut cores = Vec::new();
        for cpu in cpus {
            let base = format!("sys/devices/system/cpu/cpu{cpu}/cpufreq");
            let Some(current_khz) = self
                .read_trimmed(&format!("{base}/scaling_cur_freq"))
                .and_then(|value| value.parse::<u64>().ok())
            else {
                continue;
            };
            cores.push(CoreFrequency {
                cpu,
                current_mhz: mhz(current_khz),
                min_mhz: self
                    .read_trimmed(&format!("{base}/scaling_min_freq"))
                    .and_then(|value| value.parse::<u64>().ok())
                    .map(mhz),
                max_mhz: self
                    .read_trimmed(&format!("{base}/scaling_max_freq"))
                    .and_then(|value| value.parse::<u64>().ok())
                    .map(mhz),
                rated_max_mhz: self
                    .read_trimmed(&format!("{base}/cpuinfo_max_freq"))
                    .and_then(|value| value.parse::<u64>().ok())
                    .map(mhz),
            });
        }
        if cores.is_empty() {
            return Err(HalError::unsupported("CPU frequency scaling (cpufreq)"));
        }
        let first = format!("sys/devices/system/cpu/cpu{}/cpufreq", cores[0].cpu);
        Ok(CpuFrequencyInfo {
            governor: self.read_trimmed(&format!("{first}/scaling_governor")),
            driver: self.read_trimmed(&format!("{first}/scaling_driver")),
            cores,
            source: "sysfs cpufreq".into(),
        })
    }

    fn memory_errors(&self) -> Result<MemoryErrorCounts, HalError> {
        let edac_dir = self.path("sys/devices/system/edac/mc");
        let entries = std::fs::read_dir(&edac_dir)
            .map_err(|err| HalError::read_failed("sys/devices/system/edac/mc", &err))?;
        let mut controllers = 0u32;
        let mut correctable = 0u64;
        let mut uncorrectable = 0u64;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("mc") || name == "mc" {
                continue;
            }
            if name[2..].parse::<u32>().is_err() {
                continue;
            }
            controllers += 1;
            for file in ["ce_count", "ce_noinfo_count"] {
                correctable += self
                    .read_trimmed(&format!("sys/devices/system/edac/mc/{name}/{file}"))
                    .and_then(|value| value.parse::<u64>().ok())
                    .unwrap_or(0);
            }
            for file in ["ue_count", "ue_noinfo_count"] {
                uncorrectable += self
                    .read_trimmed(&format!("sys/devices/system/edac/mc/{name}/{file}"))
                    .and_then(|value| value.parse::<u64>().ok())
                    .unwrap_or(0);
            }
        }
        if controllers == 0 {
            return Err(HalError::unavailable("EDAC memory controllers"));
        }
        Ok(MemoryErrorCounts {
            correctable,
            uncorrectable,
            controllers,
            source: "sysfs EDAC".into(),
        })
    }

    fn storage_smart(&self) -> Result<Vec<StorageSmart>, HalError> {
        if !self.external_tools {
            return Err(HalError::unsupported(
                "SMART health data (fixture mode does not run external tools)",
            ));
        }
        let block_dir = self.path("sys/block");
        let entries = std::fs::read_dir(&block_dir)
            .map_err(|err| HalError::read_failed("sys/block", &err))?;
        let mut reports = Vec::new();
        let mut last_error = None;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("loop") || name.starts_with("ram") || name.starts_with("zram") {
                continue;
            }
            let device = self.path(&format!("dev/{name}"));
            match smartctl_report(&device) {
                Ok((temperature_c, smart)) => reports.push(StorageSmart {
                    device: name,
                    temperature_c,
                    smart,
                }),
                Err(reason) => last_error = Some(reason),
            }
        }
        if reports.is_empty() {
            return Err(HalError::new(
                devicelab_common::ErrorCode::HardwareUnavailable,
                last_error.unwrap_or_else(|| {
                    "SMART health data was not returned for any block device".into()
                }),
            ));
        }
        reports.sort_by(|a, b| a.device.cmp(&b.device));
        Ok(reports)
    }

    fn network(&self) -> Result<Vec<NetworkInterface>, HalError> {
        let net_dir = self.path("sys/class/net");
        let entries = std::fs::read_dir(&net_dir)
            .map_err(|err| HalError::read_failed("sys/class/net", &err))?;
        let mut interfaces = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let base = format!("sys/class/net/{name}");
            let link_type = self
                .read_trimmed(&format!("{base}/type"))
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(0);
            let kind = if self.path(&format!("{base}/wireless")).exists() {
                LinkKind::Wifi
            } else {
                match link_type {
                    1 => LinkKind::Ethernet,
                    772 => LinkKind::Loopback,
                    _ => LinkKind::Unknown,
                }
            };
            interfaces.push(NetworkInterface {
                name,
                kind,
                state: self
                    .read_trimmed(&format!("{base}/operstate"))
                    .unwrap_or_else(|| "unknown".to_owned()),
                speed_mbps: self
                    .read_trimmed(&format!("{base}/speed"))
                    .and_then(|value| value.parse::<u64>().ok()),
                // MAC addresses are personal data and are never collected here.
                mac_redacted: true,
            });
        }
        interfaces.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(interfaces)
    }

    fn audio(&self) -> Result<Vec<AudioDevice>, HalError> {
        let text = self.read("proc/asound/cards", "proc/asound/cards")?;
        Ok(parse_asound_cards(&text))
    }
}

/// Parse the first `PRETTY_NAME` from `/etc/os-release`.
#[must_use]
pub fn parse_os_release(text: &str) -> String {
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("PRETTY_NAME=") {
            return rest.trim().trim_matches('"').to_owned();
        }
    }
    "Linux (unknown distribution)".to_owned()
}

/// Parse `/proc/cpuinfo`.
#[must_use]
/// Implementer codes from the ARM `CPU implementer` field. Only codes that are
/// publicly documented and unambiguous are mapped; an unknown code is reported
/// as its hex value rather than guessed.
fn arm_implementer(code: &str) -> Option<&'static str> {
    match code.trim().to_ascii_lowercase().as_str() {
        "0x41" => Some("ARM"),
        "0x42" => Some("Broadcom"),
        "0x43" => Some("Cavium"),
        "0x44" => Some("DEC"),
        "0x48" => Some("HiSilicon"),
        "0x49" => Some("Infineon"),
        "0x4d" => Some("Motorola"),
        "0x4e" => Some("NVIDIA"),
        "0x50" => Some("APM"),
        "0x51" => Some("Qualcomm"),
        "0x53" => Some("Samsung"),
        "0x56" => Some("Marvell"),
        "0x61" => Some("Apple"),
        "0x69" => Some("Intel"),
        "0xc0" => Some("Ampere"),
        _ => None,
    }
}

/// ARM `CPU part` numbers from the published MIDR register tables. Only parts
/// with a documented public name are listed; an unknown part is reported as
/// its hex value instead of being guessed. Values are the low 12 bits of MIDR.
fn arm_part_name(part: &str) -> Option<&'static str> {
    match part.trim().to_ascii_lowercase().as_str() {
        "0xc05" => Some("Cortex-A5"),
        "0xc07" => Some("Cortex-A7"),
        "0xc08" => Some("Cortex-A8"),
        "0xc09" => Some("Cortex-A9"),
        "0xc0d" => Some("Cortex-A12"),
        "0xc0e" => Some("Cortex-A17"),
        "0xc0f" => Some("Cortex-A15"),
        "0xd01" => Some("Cortex-A32"),
        "0xd02" => Some("Cortex-A34"),
        "0xd03" => Some("Cortex-A53"),
        "0xd04" => Some("Cortex-A35"),
        "0xd05" => Some("Cortex-A55"),
        "0xd06" => Some("Cortex-A65"),
        "0xd07" => Some("Cortex-A57"),
        "0xd08" => Some("Cortex-A72"),
        "0xd09" => Some("Cortex-A73"),
        "0xd0a" => Some("Cortex-A75"),
        "0xd0b" => Some("Cortex-A76"),
        "0xd0c" => Some("Neoverse-N1"),
        "0xd0d" => Some("Cortex-A77"),
        "0xd0e" => Some("Cortex-A76AE"),
        "0xd41" => Some("Cortex-A78"),
        "0xd42" => Some("Cortex-A78AE"),
        "0xd44" => Some("Cortex-X1"),
        "0xd46" => Some("Cortex-A510"),
        "0xd47" => Some("Cortex-A710"),
        "0xd48" => Some("Cortex-X2"),
        "0xd4d" => Some("Cortex-A715"),
        "0xd4e" => Some("Cortex-X3"),
        "0xd80" => Some("Cortex-A520"),
        "0xd81" => Some("Cortex-A720"),
        "0xd82" => Some("Cortex-X4"),
        _ => None,
    }
}

pub fn parse_cpuinfo(text: &str) -> CpuInfo {
    let mut vendor = None;
    let mut brand = None;
    // `/proc/cpuinfo` on ARM exposes "CPU architecture: 8", which is the ARM
    // ISA version, not the machine architecture. Reporting it as the
    // architecture would be wrong, so the build target is used instead.
    let architecture = std::env::consts::ARCH.to_owned();
    let mut logical_cores = 0_u32;
    let mut declared_cores: Option<u32> = None;
    let mut arm_parts: Vec<String> = Vec::new();
    let mut base_mhz = None;
    let mut max_mhz: Option<u32> = None;
    let mut features: Vec<String> = Vec::new();
    let mut seen_features = std::collections::BTreeSet::new();

    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "processor" => logical_cores += 1,
            "vendor_id" => {
                if vendor.is_none() {
                    vendor = Some(value.to_owned());
                }
            }
            "CPU implementer" => {
                if vendor.is_none() {
                    vendor = Some(
                        arm_implementer(value)
                            .map_or_else(|| value.to_owned(), std::string::ToString::to_string),
                    );
                }
            }
            "model name" | "Processor" | "Hardware" => {
                if brand.is_none() {
                    brand = Some(value.to_owned());
                }
            }
            "CPU part" => {
                // A heterogeneous ARM SoC lists one part per core cluster.
                // Keep every distinct part so a big.LITTLE device is not
                // presented as a single core model.
                if !arm_parts.iter().any(|part| part == value) {
                    arm_parts.push(value.to_owned());
                }
            }
            "cpu cores" => {
                if declared_cores.is_none() {
                    declared_cores = value.parse::<u32>().ok();
                }
            }
            "cpu MHz" => {
                if let Ok(mhz) = value.parse::<f64>() {
                    let rounded = mhz.round() as u32;
                    if base_mhz.is_none() {
                        base_mhz = Some(rounded);
                    }
                    max_mhz = Some(max_mhz.map_or(rounded, |current| current.max(rounded)));
                }
            }
            "flags" | "Features" => {
                for feature in value.split_whitespace() {
                    if seen_features.insert(feature.to_owned()) {
                        features.push(feature.to_owned());
                    }
                }
            }
            _ => {}
        }
    }

    let brand = brand.unwrap_or_else(|| {
        if arm_parts.is_empty() {
            return "unknown CPU".to_owned();
        }
        let owner = vendor.as_deref().unwrap_or("unknown");
        let names: Vec<String> = arm_parts
            .iter()
            .map(|part| {
                arm_part_name(part)
                    .map_or_else(|| format!("part {part}"), std::string::ToString::to_string)
            })
            .collect();
        format!("{owner} {}", names.join(" + "))
    });
    let physical_cores = declared_cores.unwrap_or_else(|| logical_cores.max(1));
    CpuInfo {
        vendor,
        brand,
        architecture,
        physical_cores,
        logical_cores,
        base_mhz,
        max_mhz,
        features,
    }
}

/// Parse `/proc/meminfo`; only `MemTotal` is turned into a capacity.
#[must_use]
pub fn parse_meminfo(text: &str) -> MemoryInfo {
    let mut total_kib = 0_u64;
    let mut modules = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kib = rest
                .split_whitespace()
                .next()
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0);
        }
    }
    if total_kib > 0 {
        modules.push(MemoryModule {
            size_bytes: total_kib.saturating_mul(1024),
            speed_mt_s: None,
            slot: None,
            kind: None,
        });
    }
    MemoryInfo {
        total_bytes: total_kib.saturating_mul(1024),
        modules,
        channels: None,
    }
}

/// Convert a thermal-zone reading to Celsius. The kernel uses millidegrees,
/// but a few drivers expose whole degrees; both are handled.
#[must_use]
pub fn parse_thermal_value(raw: &str) -> Option<f64> {
    let value: f64 = raw.trim().parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    if value.abs() >= 1_000.0 {
        Some(value / 1_000.0)
    } else {
        Some(value)
    }
}

/// Kilohertz to whole megahertz, saturating instead of wrapping.
fn mhz(khz: u64) -> u32 {
    u32::try_from(khz / 1_000).unwrap_or(u32::MAX)
}

/// Parse a kernel CPU list such as `0-3,5-7` into individual CPU numbers.
#[must_use]
pub fn parse_cpu_list(raw: &str) -> Option<Vec<u32>> {
    let mut cpus = Vec::new();
    for part in raw.trim().split(',') {
        let part = part.trim();
        if part.is_empty() {
            return None;
        }
        match part.split_once('-') {
            Some((start, end)) => {
                let start: u32 = start.trim().parse().ok()?;
                let end: u32 = end.trim().parse().ok()?;
                if end < start || end - start > 4_096 {
                    return None;
                }
                cpus.extend(start..=end);
            }
            None => cpus.push(part.parse().ok()?),
        }
    }
    if cpus.is_empty() { None } else { Some(cpus) }
}

/// Locate `smartctl` without relying on the caller's PATH.
fn find_smartctl() -> Option<PathBuf> {
    for candidate in [
        "/usr/sbin/smartctl",
        "/sbin/smartctl",
        "/usr/bin/smartctl",
        "/bin/smartctl",
    ] {
        let path = Path::new(candidate);
        if path.is_file() {
            return Some(path.to_path_buf());
        }
    }
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|directory| directory.join("smartctl"))
            .find(|candidate| candidate.is_file())
    })
}

/// Run the read-only `smartctl --json` query with a hard time bound. Failure
/// is returned as a human-readable reason; it is never converted into health.
fn smartctl_report(device: &Path) -> Result<(Option<f64>, SmartData), String> {
    let binary = find_smartctl().ok_or_else(|| "smartctl is not installed".to_owned())?;
    let mut child = Command::new(binary)
        .args([
            "--json",
            "--info",
            "--health",
            "--attributes",
            "--nocheck=standby",
        ])
        .arg(device)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("failed to start smartctl: {err}"))?;

    let deadline = Instant::now() + Duration::from_millis(1_500);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("smartctl did not answer within 1500 ms".to_owned());
            }
            Err(err) => return Err(format!("failed to wait for smartctl: {err}")),
        }
    }

    let output = child
        .wait_with_output()
        .map_err(|err| format!("failed to read smartctl output: {err}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    parse_smartctl_json(&text).ok_or_else(|| {
        smartctl_message(&text).unwrap_or_else(|| {
            format!(
                "smartctl produced no parsable health data (exit {:?})",
                output.status.code()
            )
        })
    })
}

/// First error message smartctl reported, when present.
fn smartctl_message(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    value
        .pointer("/smartctl/messages")
        .and_then(|messages| messages.as_array())
        .and_then(|messages| messages.first())
        .and_then(|message| message.get("string"))
        .and_then(|message| message.as_str())
        .map(|message| format!("smartctl: {message}"))
}

/// Parse the subset of `smartctl --json` this adapter understands. Returns
/// `None` unless the drive itself reported a health verdict, so an unparsable
/// or unavailable report can never become a pass.
#[must_use]
pub fn parse_smartctl_json(text: &str) -> Option<(Option<f64>, SmartData)> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let passed = value
        .pointer("/smart_status/passed")
        .and_then(serde_json::Value::as_bool)?;

    let attributes = value
        .pointer("/ata_smart_attributes/table")
        .and_then(serde_json::Value::as_array);
    let attribute_raw = |id: u64| {
        attributes?
            .iter()
            .find(|attribute| attribute.get("id").and_then(serde_json::Value::as_u64) == Some(id))
            .and_then(|attribute| attribute.pointer("/raw/value"))
            .and_then(serde_json::Value::as_u64)
    };

    let nvme = value.get("nvme_smart_health_information_log");
    let nvme_u64 = |key: &str| nvme?.get(key).and_then(serde_json::Value::as_u64);
    let nvme_f64 = |key: &str| nvme?.get(key).and_then(serde_json::Value::as_f64);

    let power_on_hours = value
        .pointer("/power_on_time/hours")
        .and_then(serde_json::Value::as_u64)
        .or_else(|| attribute_raw(9));
    let temperature_c = value
        .pointer("/temperature/current")
        .and_then(serde_json::Value::as_f64)
        .or_else(|| attribute_raw(194).map(|value| value as f64));
    let wear_percent_used = nvme_f64("percentage_used");
    let media_errors = nvme_u64("media_errors");
    let unsafe_shutdowns = nvme_u64("unsafe_shutdowns");
    let reallocated_sectors = attribute_raw(5);

    Some((
        temperature_c,
        SmartData {
            health: Some(if passed { "PASSED" } else { "FAILED" }.to_owned()),
            power_on_hours,
            unsafe_shutdowns,
            media_errors,
            wear_percent_used,
            reallocated_sectors,
            source: "smartctl --json".into(),
        },
    ))
}

/// Parse `/proc/asound/cards` into device entries.
#[must_use]
pub fn parse_asound_cards(text: &str) -> Vec<AudioDevice> {
    let mut devices = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(' ') && !trimmed.contains('[') {
            continue;
        }
        let Some(close) = trimmed.find(']') else {
            continue;
        };
        if !trimmed.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let after = trimmed[close + 1..].trim();
        let name = after
            .split_once(" - ")
            .map_or(after, |(_, description)| description)
            .trim();
        if name.is_empty() {
            continue;
        }
        devices.push(AudioDevice {
            name: name.to_owned(),
            direction: "playback/capture".to_owned(),
        });
    }
    devices
}

/// Parse a DRM mode line such as `1920x1080`.
#[must_use]
pub fn parse_drm_mode(mode: &str) -> Option<(u32, u32)> {
    let (width, height) = mode.trim().split_once('x')?;
    Some((width.parse().ok()?, height.parse().ok()?))
}

/// Map a PCI vendor id to a display-name vendor.
#[must_use]
pub fn gpu_vendor_name(vendor_id: &str) -> Option<&'static str> {
    match vendor_id
        .trim_start_matches("0x")
        .to_ascii_lowercase()
        .as_str()
    {
        "10de" => Some("NVIDIA"),
        "1002" | "1022" => Some("AMD"),
        "8086" => Some("Intel"),
        "13b5" => Some("ARM"),
        "5143" => Some("Qualcomm"),
        _ => None,
    }
}

fn storage_kind(name: &str, rotational: u8) -> StorageKind {
    if name.starts_with("nvme") {
        StorageKind::Nvme
    } else if name.starts_with("mmcblk") {
        StorageKind::SdMmc
    } else if name.starts_with("vd") || name.starts_with("xvd") {
        StorageKind::Virtual
    } else if rotational == 0 {
        StorageKind::Ssd
    } else if name.starts_with("sd") || name.starts_with("hd") {
        StorageKind::Hdd
    } else {
        StorageKind::Unknown
    }
}

/// Build a [`BatteryInfo`] from sysfs `power_supply` fields.
#[must_use]
pub fn battery_from_values(
    device: &str,
    source: &str,
    fields: &BTreeMap<String, String>,
) -> BatteryInfo {
    let number = |key: &str| fields.get(key).and_then(|value| value.parse::<f64>().ok());
    let design_mwh = number("energy_full_design")
        .map(|value| value / 1_000.0)
        .or_else(
            || match (number("charge_full_design"), number("voltage_now")) {
                (Some(charge_uah), Some(voltage_uv)) => {
                    Some(charge_uah * (voltage_uv / 1_000_000.0) / 1_000.0)
                }
                _ => None,
            },
        );
    let full_mwh = number("energy_full")
        .map(|value| value / 1_000.0)
        .or_else(|| match (number("charge_full"), number("voltage_now")) {
            (Some(charge_uah), Some(voltage_uv)) => {
                Some(charge_uah * (voltage_uv / 1_000_000.0) / 1_000.0)
            }
            _ => None,
        });
    let status = match fields.get("status").map(|value| value.to_ascii_lowercase()) {
        Some(value) if value == "charging" => BatteryStatus::Charging,
        Some(value) if value == "discharging" => BatteryStatus::Discharging,
        Some(value) if value == "full" => BatteryStatus::Full,
        Some(value) if value == "not charging" => BatteryStatus::NotCharging,
        _ => BatteryStatus::Unknown,
    };
    BatteryInfo {
        device: device.to_owned(),
        design_capacity_mwh: design_mwh,
        full_charge_capacity_mwh: full_mwh,
        charge_cycles: fields
            .get("cycle_count")
            .and_then(|value| value.parse::<u32>().ok()),
        voltage_mv: number("voltage_now").map(|value| value / 1_000.0),
        temperature_c: number("temp").map(|value| value / 10.0),
        current_ma: number("current_now").map(|value| value / 1_000.0),
        status,
        source: source.to_owned(),
    }
}

/// Read a DMI attribute directly. Exposed for the CLI identity summary.
#[must_use]
pub fn read_dmi(root: &Path, attribute: &str) -> Option<String> {
    std::fs::read_to_string(root.join("sys/class/dmi/id").join(attribute))
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(root: &Path, relative: &str, contents: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    #[test]
    fn cpuinfo_parses_topology_and_features() {
        let text = "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: Example CPU\ncpu MHz\t\t: 2400.000\ncpu cores\t: 2\nflags\t\t: sse4_2 avx2 sse4_2\n\nprocessor\t: 1\nvendor_id\t: GenuineIntel\nmodel name\t: Example CPU\ncpu MHz\t\t: 2600.000\ncpu cores\t: 2\nflags\t\t: sse4_2 avx2\n";
        let cpu = parse_cpuinfo(text);
        assert_eq!(cpu.vendor.as_deref(), Some("GenuineIntel"));
        assert_eq!(cpu.brand, "Example CPU");
        assert_eq!(cpu.logical_cores, 2);
        assert_eq!(cpu.physical_cores, 2);
        assert_eq!(cpu.base_mhz, Some(2400));
        assert_eq!(cpu.max_mhz, Some(2600));
        assert_eq!(cpu.features, vec!["sse4_2", "avx2"]);
    }

    #[test]
    fn arm_parts_are_named_and_heterogeneous_clusters_are_kept() {
        let text = "processor\t: 0\nCPU implementer\t: 0x41\nCPU part\t: 0xd46\nCPU architecture\t: 8\n\nprocessor\t: 1\nCPU implementer\t: 0x41\nCPU part\t: 0xd46\n\nprocessor\t: 2\nCPU implementer\t: 0x41\nCPU part\t: 0xd81\n\nprocessor\t: 3\nCPU implementer\t: 0x41\nCPU part\t: 0xd82\n";
        let cpu = parse_cpuinfo(text);
        assert_eq!(cpu.vendor.as_deref(), Some("ARM"));
        // "CPU architecture: 8" is the ARM ISA version, not the machine arch.
        assert_eq!(cpu.architecture, std::env::consts::ARCH);
        assert_eq!(cpu.brand, "ARM Cortex-A510 + Cortex-A720 + Cortex-X4");
        assert_eq!(cpu.logical_cores, 4);
    }

    #[test]
    fn unknown_arm_part_is_reported_verbatim() {
        let cpu = parse_cpuinfo("processor : 0\nCPU implementer : 0x99\nCPU part : 0x123\n");
        assert_eq!(cpu.vendor.as_deref(), Some("0x99"));
        assert_eq!(cpu.brand, "0x99 part 0x123");
    }

    #[test]
    fn meminfo_reads_total() {
        let memory = parse_meminfo("MemTotal:       16384000 kB\nMemFree: 1 kB\n");
        assert_eq!(memory.total_bytes, 16_384_000 * 1024);
        assert_eq!(memory.modules.len(), 1);
    }

    #[test]
    fn thermal_handles_milli_and_whole_degrees() {
        assert_eq!(parse_thermal_value("45000\n"), Some(45.0));
        assert_eq!(parse_thermal_value("45.5"), Some(45.5));
        assert_eq!(parse_thermal_value("not-a-number"), None);
    }

    #[test]
    fn cpu_list_parses_ranges_and_singles() {
        assert_eq!(parse_cpu_list("0-3,5,7-8"), Some(vec![0, 1, 2, 3, 5, 7, 8]));
        assert_eq!(parse_cpu_list("0"), Some(vec![0]));
        assert_eq!(parse_cpu_list(""), None);
        assert_eq!(parse_cpu_list("3-1"), None);
        assert_eq!(parse_cpu_list("0-99999"), None);
        assert_eq!(parse_cpu_list("x"), None);
    }

    #[test]
    fn cpufreq_is_read_per_core_from_sysfs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "sys/devices/system/cpu/online", "0-1\n");
        write(
            root,
            "sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq",
            "800000\n",
        );
        write(
            root,
            "sys/devices/system/cpu/cpu0/cpufreq/scaling_min_freq",
            "400000\n",
        );
        write(
            root,
            "sys/devices/system/cpu/cpu0/cpufreq/scaling_max_freq",
            "3000000\n",
        );
        write(
            root,
            "sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq",
            "4000000\n",
        );
        write(
            root,
            "sys/devices/system/cpu/cpu0/cpufreq/scaling_governor",
            "schedutil\n",
        );
        write(
            root,
            "sys/devices/system/cpu/cpu0/cpufreq/scaling_driver",
            "intel_pstate\n",
        );
        write(
            root,
            "sys/devices/system/cpu/cpu1/cpufreq/scaling_cur_freq",
            "1200000\n",
        );

        let provider = LinuxProvider::with_root(root);
        let info = provider.cpu_frequency().unwrap();
        assert_eq!(info.cores.len(), 2);
        assert_eq!(info.cores[0].cpu, 0);
        assert_eq!(info.cores[0].current_mhz, 800);
        assert_eq!(info.cores[0].min_mhz, Some(400));
        assert_eq!(info.cores[0].max_mhz, Some(3_000));
        assert_eq!(info.cores[0].rated_max_mhz, Some(4_000));
        assert_eq!(info.governor.as_deref(), Some("schedutil"));
        assert_eq!(info.driver.as_deref(), Some("intel_pstate"));
    }

    #[test]
    fn edac_counters_are_summed_across_controllers() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "sys/devices/system/edac/mc/mc0/ce_count", "4\n");
        write(root, "sys/devices/system/edac/mc/mc0/ue_count", "0\n");
        write(
            root,
            "sys/devices/system/edac/mc/mc0/ce_noinfo_count",
            "1\n",
        );
        write(root, "sys/devices/system/edac/mc/mc1/ce_count", "2\n");
        write(root, "sys/devices/system/edac/mc/mc1/ue_count", "1\n");
        write(
            root,
            "sys/devices/system/edac/mc/mc1/ue_noinfo_count",
            "1\n",
        );

        let provider = LinuxProvider::with_root(root);
        let counts = provider.memory_errors().unwrap();
        assert_eq!(counts.controllers, 2);
        assert_eq!(counts.correctable, 7);
        assert_eq!(counts.uncorrectable, 2);
    }

    #[test]
    fn smartctl_nvme_json_is_parsed_without_guessing() {
        let text = r#"{
            "smart_status": {"passed": true},
            "power_on_time": {"hours": 4321},
            "temperature": {"current": 41},
            "nvme_smart_health_information_log": {
                "percentage_used": 7,
                "media_errors": 2,
                "unsafe_shutdowns": 11
            }
        }"#;
        let (temperature, smart) = parse_smartctl_json(text).unwrap();
        assert_eq!(temperature, Some(41.0));
        assert_eq!(smart.health.as_deref(), Some("PASSED"));
        assert_eq!(smart.power_on_hours, Some(4_321));
        assert_eq!(smart.wear_percent_used, Some(7.0));
        assert_eq!(smart.media_errors, Some(2));
        assert_eq!(smart.unsafe_shutdowns, Some(11));
        assert_eq!(smart.reallocated_sectors, None);
    }

    #[test]
    fn smartctl_ata_json_uses_documented_attribute_ids() {
        let text = r#"{
            "smart_status": {"passed": false},
            "power_on_time": {"hours": 900},
            "temperature": {"current": 45},
            "ata_smart_attributes": {"table": [
                {"id": 5, "raw": {"value": 8}},
                {"id": 9, "raw": {"value": 900}},
                {"id": 194, "raw": {"value": 45}}
            ]}
        }"#;
        let (temperature, smart) = parse_smartctl_json(text).unwrap();
        assert_eq!(temperature, Some(45.0));
        assert_eq!(smart.health.as_deref(), Some("FAILED"));
        assert_eq!(smart.reallocated_sectors, Some(8));
        assert_eq!(smart.power_on_hours, Some(900));
    }

    #[test]
    fn smartctl_without_a_health_verdict_is_not_a_pass() {
        assert!(parse_smartctl_json(r#"{"device": {"name": "/dev/sda"}}"#).is_none());
    }

    #[test]
    fn fixture_roots_never_run_smartctl() {
        let dir = tempfile::tempdir().unwrap();
        let provider = LinuxProvider::with_root(dir.path());
        assert!(provider.storage_smart().is_err());
    }

    #[test]
    fn thermal_skips_sentinel_temperatures() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "sys/class/thermal/thermal_zone0/temp", "48000\n");
        write(
            root,
            "sys/class/thermal/thermal_zone0/type",
            "x86_pkg_temp\n",
        );
        write(root, "sys/class/thermal/thermal_zone1/temp", "-273000\n");
        write(root, "sys/class/thermal/thermal_zone1/type", "bcl_warn\n");
        write(root, "sys/class/thermal/thermal_zone2/temp", "999000\n");
        write(root, "sys/class/thermal/thermal_zone2/type", "broken\n");
        let provider = LinuxProvider::with_root(root);
        let readings = provider.thermal().unwrap();
        assert_eq!(readings.len(), 1);
        assert_eq!(readings[0].sensor, "x86_pkg_temp");
    }

    #[test]
    fn asound_cards_are_parsed() {
        let text = " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n                      HDA Intel PCH at 0xf7f00000 irq 30\n 1 [HDMI           ]: HDA-Intel - HDA HDMI\n";
        let devices = parse_asound_cards(text);
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].name, "HDA Intel PCH");
        assert_eq!(devices[1].name, "HDA HDMI");
    }

    #[test]
    fn drm_mode_parses() {
        assert_eq!(parse_drm_mode("1920x1080"), Some((1920, 1080)));
        assert_eq!(parse_drm_mode("bad"), None);
    }

    #[test]
    fn gpu_vendors_are_mapped() {
        assert_eq!(gpu_vendor_name("0x10de"), Some("NVIDIA"));
        assert_eq!(gpu_vendor_name("1002"), Some("AMD"));
        assert_eq!(gpu_vendor_name("8086"), Some("Intel"));
        assert_eq!(gpu_vendor_name("ffff"), None);
    }

    #[test]
    fn os_release_prefers_pretty_name() {
        let text = "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 26.04 LTS\"\nID=ubuntu\n";
        assert_eq!(parse_os_release(text), "Ubuntu 26.04 LTS");
    }

    #[test]
    fn battery_values_are_converted_from_micro_units() {
        let mut fields = BTreeMap::new();
        fields.insert("type".into(), "Battery".into());
        fields.insert("energy_full_design".into(), "50000000".into());
        fields.insert("energy_full".into(), "40000000".into());
        fields.insert("cycle_count".into(), "320".into());
        fields.insert("voltage_now".into(), "12000000".into());
        fields.insert("temp".into(), "305".into());
        fields.insert("status".into(), "Discharging".into());
        let battery = battery_from_values("BAT0", "test", &fields);
        assert_eq!(battery.design_capacity_mwh, Some(50_000.0));
        assert_eq!(battery.full_charge_capacity_mwh, Some(40_000.0));
        assert_eq!(battery.charge_cycles, Some(320));
        assert_eq!(battery.voltage_mv, Some(12_000.0));
        assert_eq!(battery.temperature_c, Some(30.5));
        assert_eq!(battery.status, BatteryStatus::Discharging);
        assert!((battery.health_ratio().unwrap() - 0.8).abs() < f64::EPSILON);
    }

    #[test]
    fn provider_reads_a_fixture_tree() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            root,
            "proc/cpuinfo",
            "processor : 0\nvendor_id : GenuineIntel\nmodel name : Fixture CPU\ncpu cores : 4\nflags : sse4_2\n",
        );
        write(root, "proc/meminfo", "MemTotal: 8192000 kB\n");
        write(root, "proc/sys/kernel/osrelease", "6.1.0-test\n");
        write(
            root,
            "etc/os-release",
            "PRETTY_NAME=\"DeviceLab Test Linux\"\n",
        );
        write(root, "sys/class/dmi/id/sys_vendor", "Fixture Inc.\n");
        write(root, "sys/class/dmi/id/product_name", "Fixture Book\n");
        write(root, "sys/class/dmi/id/chassis_type", "9\n");
        write(root, "sys/class/thermal/thermal_zone0/temp", "48000\n");
        write(
            root,
            "sys/class/thermal/thermal_zone0/type",
            "x86_pkg_temp\n",
        );
        write(root, "sys/class/power_supply/BAT0/type", "Battery\n");
        write(
            root,
            "sys/class/power_supply/BAT0/energy_full_design",
            "60000000\n",
        );
        write(
            root,
            "sys/class/power_supply/BAT0/energy_full",
            "45000000\n",
        );
        write(root, "sys/class/power_supply/BAT0/cycle_count", "450\n");
        write(root, "sys/class/power_supply/BAT0/status", "Charging\n");
        write(root, "sys/block/nvme0n1/size", "1000215216\n");
        write(root, "sys/block/nvme0n1/queue/rotational", "0\n");
        write(root, "sys/block/nvme0n1/device/model", "Fixture NVMe\n");
        write(root, "sys/class/net/eth0/type", "1\n");
        write(root, "sys/class/net/eth0/operstate", "up\n");
        write(root, "sys/class/net/eth0/speed", "1000\n");
        write(root, "sys/class/net/wlan0/type", "1\n");
        write(root, "sys/class/net/wlan0/operstate", "down\n");
        fs::create_dir_all(root.join("sys/class/net/wlan0/wireless")).unwrap();
        write(
            root,
            "proc/asound/cards",
            " 0 [PCH ]: HDA-Intel - Fixture Audio\n",
        );
        write(root, "sys/class/drm/card0-eDP-1/status", "connected\n");
        write(
            root,
            "sys/class/drm/card0-eDP-1/modes",
            "2560x1600\n1920x1200\n",
        );
        write(root, "sys/class/drm/card0/device/vendor", "0x8086\n");
        write(root, "sys/class/drm/card0/device/device", "0x9a49\n");

        let provider = LinuxProvider::with_root(root);
        let system = provider.system().unwrap();
        assert_eq!(system.manufacturer.as_deref(), Some("Fixture Inc."));
        assert_eq!(system.device_class, DeviceClass::Laptop);
        assert!(system.os.contains("DeviceLab Test Linux"));

        let cpu = provider.cpu().unwrap();
        assert_eq!(cpu.physical_cores, 4);
        assert_eq!(cpu.logical_cores, 1);

        assert_eq!(provider.memory().unwrap().total_bytes, 8_192_000 * 1024);

        let storage = provider.storage().unwrap();
        assert_eq!(storage.len(), 1);
        assert_eq!(storage[0].kind, StorageKind::Nvme);
        assert_eq!(storage[0].capacity_bytes, 1_000_215_216 * 512);

        let battery = provider.battery().unwrap().unwrap();
        assert_eq!(battery.charge_cycles, Some(450));
        assert!((battery.health_ratio().unwrap() - 0.75).abs() < f64::EPSILON);

        let thermal = provider.thermal().unwrap();
        assert_eq!(thermal.len(), 1);
        assert_eq!(thermal[0].sensor, "x86_pkg_temp");
        assert_eq!(thermal[0].temp_c, 48.0);

        let network = provider.network().unwrap();
        assert_eq!(network.len(), 2);
        assert_eq!(
            network
                .iter()
                .find(|item| item.name == "wlan0")
                .unwrap()
                .kind,
            LinkKind::Wifi
        );

        assert_eq!(provider.audio().unwrap()[0].name, "Fixture Audio");
        let display = provider.display().unwrap().unwrap();
        assert_eq!((display.width, display.height), (2560, 1600));
        assert_eq!(provider.gpu().unwrap()[0].vendor.as_deref(), Some("Intel"));
    }

    #[test]
    fn missing_battery_directory_is_an_explicit_error_not_a_pass() {
        let dir = tempfile::tempdir().unwrap();
        let provider = LinuxProvider::with_root(dir.path());
        assert!(provider.battery().is_err());
        assert!(provider.thermal().is_err());
    }

    #[test]
    fn desktop_without_battery_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("sys/class/power_supply/AC")).unwrap();
        fs::write(dir.path().join("sys/class/power_supply/AC/type"), "Mains\n").unwrap();
        let provider = LinuxProvider::with_root(dir.path());
        assert_eq!(provider.battery().unwrap(), None);
    }
}
