//! macOS hardware provider.
//!
//! Sources are the documented system tools: `system_profiler -json` for
//! identity, memory modules, storage, displays and audio endpoints; `sysctl`
//! for core counts, clocks and the machine architecture; `ioreg` for the
//! battery; `networksetup` and `ifconfig` for the physical interfaces. Every
//! probe is an argv list executed through [`CommandRunner`], so no shell and no
//! interpolated value is involved.
//!
//! Several values have no unprivileged, documented source. Apple Silicon
//! thermal sensors and live per-core clocks live behind privileged SMC or
//! `powermetrics` access, ECC counters do not exist in the PC sense, and HDR
//! state is not published by `SPDisplaysDataType`. Those methods return an
//! explicit error or `false` with a stated reason; nothing is estimated.
//!
//! Parsers are verified against captured output under `tests/fixtures`. This
//! crate is `IMPLEMENTED_NOT_VERIFIED` until a recorded run on real Mac
//! hardware exists.

use std::collections::BTreeSet;
use std::sync::Arc;

use devicelab_common::{DeviceClass, ErrorCode, Platform};
use devicelab_hal::json::{self, byte_size};
use devicelab_hal::{
    AudioDevice, BatteryInfo, BatteryStatus, CommandOutput, CommandRunner, CommandSpec,
    CpuFrequencyInfo, CpuInfo, DisplayInfo, GpuInfo, HalError, HardwareProvider, LinkKind,
    MemoryErrorCounts, MemoryInfo, MemoryModule, NetworkInterface, SmartData, StorageInfo,
    StorageKind, StorageSmart, SystemInfo, SystemRunner, ThermalReading,
};
use serde_json::Value;

const SYSTEM_PROFILER: &str = "/usr/sbin/system_profiler";
const SYSCTL: &str = "/usr/sbin/sysctl";
const IOREG: &str = "/usr/sbin/ioreg";
const NETWORKSETUP: &str = "/usr/sbin/networksetup";
const IFCONFIG: &str = "/sbin/ifconfig";
const UNAME: &str = "/usr/bin/uname";

/// Values a VM or a refurbished board may report instead of an identity.
const PLACEHOLDERS: [&str; 8] = [
    "",
    "0",
    "none",
    "n/a",
    "not available",
    "not applicable",
    "default string",
    "unknown",
];

/// macOS provider. The runner is injectable so the parsers run on any build
/// host with captured output.
#[derive(Clone)]
pub struct MacOsProvider {
    runner: Arc<dyn CommandRunner>,
}

impl Default for MacOsProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl MacOsProvider {
    #[must_use]
    pub fn new() -> Self {
        Self::with_runner(Arc::new(SystemRunner::new()))
    }

    #[must_use]
    pub fn with_runner(runner: Arc<dyn CommandRunner>) -> Self {
        Self { runner }
    }

    fn run(
        &self,
        name: &'static str,
        program: &'static str,
        args: &[&str],
    ) -> Result<CommandOutput, HalError> {
        self.runner
            .run(&CommandSpec::new(name, program, args.iter().copied()))
    }

    fn run_text(
        &self,
        name: &'static str,
        program: &'static str,
        args: &[&str],
    ) -> Result<String, HalError> {
        let output = self.run(name, program, args)?;
        if output.timed_out {
            return Err(HalError::new(
                ErrorCode::TestTimeout,
                format!("probe '{name}' exceeded its timeout"),
            ));
        }
        if !output.success() {
            let detail = output.stderr.lines().next().unwrap_or("").trim();
            let code = if detail
                .to_ascii_lowercase()
                .contains("operation not permitted")
            {
                ErrorCode::PermissionDenied
            } else {
                ErrorCode::DataReadFailure
            };
            return Err(HalError::new(
                code,
                if detail.is_empty() {
                    format!("probe '{name}' failed with exit code {:?}", output.code)
                } else {
                    format!("probe '{name}' failed: {detail}")
                },
            ));
        }
        Ok(output.stdout.trim().to_owned())
    }

    fn run_json(
        &self,
        name: &'static str,
        program: &'static str,
        args: &[&str],
    ) -> Result<Value, HalError> {
        let text = self.run_text(name, program, args)?;
        if text.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text).map_err(|err| {
            HalError::new(
                ErrorCode::DataReadFailure,
                format!("probe '{name}' returned invalid JSON: {err}"),
            )
        })
    }

    /// `sysctl -n hw.optional.arm64` only exists on Apple Silicon; on Intel the
    /// probe fails and `uname -m` is authoritative. Under Rosetta the sysctl
    /// still answers 1, so an emulated x86_64 binary reports the real machine.
    fn architecture(&self) -> String {
        if let Ok(text) = self.run_text("arch", SYSCTL, &["-n", "hw.optional.arm64"])
            && text.trim() == "1"
        {
            return "arm64".to_owned();
        }
        if let Ok(text) = self.run_text("uname", UNAME, &["-m"]) {
            let text = text.trim();
            if !text.is_empty() {
                return text.to_owned();
            }
        }
        std::env::consts::ARCH.to_owned()
    }

    /// Apple Silicon has no `machdep.cpu.brand_string`; the chip name is
    /// published by `SPHardwareDataType` instead.
    fn chip_name(&self) -> Result<Option<String>, HalError> {
        let value = self.run_json(
            "system",
            SYSTEM_PROFILER,
            &["SPHardwareDataType", "SPSoftwareDataType", "-json"],
        )?;
        Ok(json::array(&value, "SPHardwareDataType")
            .first()
            .and_then(|hardware| {
                json::text(hardware, "chip_type").or_else(|| json::text(hardware, "processor_name"))
            }))
    }

    fn memory_modules(&self) -> Vec<MemoryModule> {
        let Ok(value) = self.run_json(
            "memorymodules",
            SYSTEM_PROFILER,
            &["SPMemoryDataType", "-json"],
        ) else {
            return Vec::new();
        };
        let mut modules = Vec::new();
        for entry in json::array(&value, "SPMemoryDataType") {
            // system_profiler emits slots flat on some versions and grouped
            // under `items` on others; both shapes are accepted.
            let items = json::array(entry, "items");
            let candidates: Vec<&Value> = if items.is_empty() { vec![entry] } else { items };
            for item in candidates {
                let Some(size_bytes) = json::text(item, "dimm_size").as_deref().and_then(byte_size)
                else {
                    continue;
                };
                if size_bytes == 0 {
                    continue;
                }
                modules.push(MemoryModule {
                    size_bytes,
                    speed_mt_s: json::text(item, "dimm_speed")
                        .as_deref()
                        .and_then(leading_u32),
                    slot: json::text(item, "_name"),
                    kind: json::text(item, "dimm_type"),
                    // SPMemoryDataType publishes no manufacturer, part number,
                    // bank locator, configured clock or voltage for the current
                    // probe, and no ECC state on Apple silicon. Left unstated.
                    manufacturer: None,
                    part_number: None,
                    bank_locator: None,
                    configured_mt_s: None,
                    voltage_mv: None,
                    ecc: None,
                });
            }
        }
        modules
    }
}

impl HardwareProvider for MacOsProvider {
    fn platform(&self) -> Platform {
        Platform::MacOs
    }

    fn system(&self) -> Result<SystemInfo, HalError> {
        let value = self.run_json(
            "system",
            SYSTEM_PROFILER,
            &["SPHardwareDataType", "SPSoftwareDataType", "-json"],
        )?;
        let hardware = json::array(&value, "SPHardwareDataType")
            .first()
            .copied()
            .ok_or_else(|| HalError::unavailable("SPHardwareDataType"))?;
        let software = json::array(&value, "SPSoftwareDataType").first().copied();
        let machine_name = json::text(hardware, "machine_name");
        let identifier = json::text(hardware, "model_identifier")
            .or_else(|| json::text(hardware, "machine_model"));
        let model = match (&machine_name, &identifier) {
            (Some(name), Some(id)) if name != id => Some(format!("{name} ({id})")),
            (Some(name), _) => Some(name.clone()),
            (None, Some(id)) => Some(id.clone()),
            (None, None) => None,
        };
        let os = software
            .and_then(|entry| json::text(entry, "os_version"))
            .unwrap_or_else(|| "macOS (version not reported)".to_owned());
        let kernel = software
            .and_then(|entry| json::text(entry, "kernel_version"))
            .map(|text| {
                text.split(':')
                    .next()
                    .unwrap_or(text.as_str())
                    .trim()
                    .to_owned()
            });
        Ok(SystemInfo {
            // macOS publishes no OEM field; Apple is not assumed, because the
            // OS can run in a virtual machine.
            manufacturer: None,
            model,
            serial: json::text(hardware, "serial_number")
                .filter(|serial| !PLACEHOLDERS.contains(&serial.to_ascii_lowercase().as_str())),
            firmware: json::text(hardware, "boot_rom_version")
                .or_else(|| json::text(hardware, "os_loader_version")),
            os,
            kernel,
            platform: Platform::MacOs,
            device_class: device_class(machine_name.as_deref()),
        })
    }

    fn cpu(&self) -> Result<CpuInfo, HalError> {
        let topology = self.run_text("cpu", SYSCTL, &["-n", "hw.physicalcpu", "hw.logicalcpu"])?;
        let mut counts = topology
            .lines()
            .filter_map(|line| line.trim().parse::<u32>().ok());
        let physical_cores = counts
            .next()
            .ok_or_else(|| HalError::read_failed("hw.physicalcpu", &topology))?;
        let logical_cores = counts.next().unwrap_or(physical_cores);
        let brand = self
            .run_text("brand", SYSCTL, &["-n", "machdep.cpu.brand_string"])
            .ok()
            .filter(|text| !text.is_empty())
            .or_else(|| self.chip_name().ok().flatten())
            .ok_or_else(|| HalError::unavailable("processor name"))?;
        let max_mhz = self
            .run_text("freqmax", SYSCTL, &["-n", "hw.cpufrequency_max"])
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok())
            .map(|hz| (hz / 1_000_000) as u32);
        let mut features: Vec<String> = Vec::new();
        for probe in ["features", "features7"] {
            let key = if probe == "features" {
                "machdep.cpu.features"
            } else {
                "machdep.cpu.leaf7_features"
            };
            if let Ok(text) = self.run_text(probe, SYSCTL, &["-n", key]) {
                for flag in text.split_whitespace() {
                    let flag = flag.trim().to_ascii_lowercase();
                    if !flag.is_empty() && !features.contains(&flag) {
                        features.push(flag);
                    }
                }
            }
        }
        features.sort();
        Ok(CpuInfo {
            vendor: None,
            brand,
            architecture: self.architecture(),
            physical_cores: physical_cores.max(1),
            logical_cores: logical_cores.max(1),
            // Neither sysctl nor system_profiler publishes a base clock.
            base_mhz: None,
            max_mhz,
            features,
        })
    }

    fn memory(&self) -> Result<MemoryInfo, HalError> {
        let text = self.run_text("memsize", SYSCTL, &["-n", "hw.memsize"])?;
        let total_bytes: u64 = text
            .trim()
            .parse()
            .map_err(|_| HalError::read_failed("hw.memsize", &text))?;
        if total_bytes == 0 {
            return Err(HalError::new(
                ErrorCode::DataReadFailure,
                "hw.memsize reported zero bytes",
            ));
        }
        Ok(MemoryInfo {
            total_bytes,
            modules: self.memory_modules(),
            // DIMM channel count is not published on either architecture.
            channels: None,
            // No memory-array structure is read on macOS, so slot totals, ECC
            // state and the module source stay unstated.
            error_correction: None,
            slots_total: None,
            slots_populated: None,
            modules_source: None,
        })
    }

    fn storage(&self) -> Result<Vec<StorageInfo>, HalError> {
        let value = self.run_json(
            "storage",
            SYSTEM_PROFILER,
            &[
                "SPStorageDataType",
                "SPNVMeDataType",
                "SPSerialATADataType",
                "-json",
            ],
        )?;
        let drives = storage_drives(&value);
        if drives.is_empty() {
            return Err(HalError::unavailable("storage devices"));
        }
        Ok(drives)
    }

    fn battery(&self) -> Result<Option<BatteryInfo>, HalError> {
        let text = self.run_text(
            "battery",
            IOREG,
            &["-r", "-c", "AppleSmartBattery", "-w", "0"],
        )?;
        Ok(parse_battery(&text))
    }

    fn gpu(&self) -> Result<Vec<GpuInfo>, HalError> {
        let value = self.run_json("gpu", SYSTEM_PROFILER, &["SPDisplaysDataType", "-json"])?;
        let entries = json::array(&value, "SPDisplaysDataType");
        if entries.is_empty() {
            return Err(HalError::unavailable("displays"));
        }
        Ok(entries
            .iter()
            .filter_map(|entry| {
                let model =
                    json::text(entry, "sppci_model").or_else(|| json::text(entry, "_name"))?;
                Some(GpuInfo {
                    vendor: json::text(entry, "sppci_vendor"),
                    model: Some(model),
                    vram_bytes: json::text(entry, "spdisplays_vram")
                        .or_else(|| json::text(entry, "spdisplays_vram_shared"))
                        .as_deref()
                        .and_then(byte_size),
                    // No driver identifier is published for Apple GPUs.
                    driver: None,
                    // Metal devices expose no PCI vendor:device pair.
                    pci_id: None,
                })
            })
            .collect())
    }

    fn display(&self) -> Result<Option<DisplayInfo>, HalError> {
        let value = self.run_json("gpu", SYSTEM_PROFILER, &["SPDisplaysDataType", "-json"])?;
        for entry in json::array(&value, "SPDisplaysDataType") {
            for monitor in json::array(entry, "spdisplays_ndrvs") {
                let resolution = json::text(monitor, "_spdisplays_resolution")
                    .or_else(|| json::text(monitor, "spdisplays_pixels"));
                let Some((width, height)) = resolution.as_deref().and_then(parse_resolution) else {
                    continue;
                };
                return Ok(Some(DisplayInfo {
                    width,
                    height,
                    refresh_hz: json::text(monitor, "spdisplays_refresh_rate")
                        .as_deref()
                        .and_then(leading_f32),
                    // SPDisplaysDataType publishes no HDR flag; it is not
                    // claimed.
                    hdr: false,
                    // SPDisplaysDataType publishes no EDID descriptor blocks on
                    // either architecture, so the declared refresh range, panel
                    // size, colour depth and panel year stay unstated.
                    refresh_min_hz: None,
                    refresh_max_hz: None,
                    preferred_refresh_hz: None,
                    color_depth_bpc: None,
                    physical_width_mm: None,
                    physical_height_mm: None,
                    panel_manufactured_year: None,
                    name: json::text(monitor, "_name"),
                }));
            }
        }
        Ok(None)
    }

    fn thermal(&self) -> Result<Vec<ThermalReading>, HalError> {
        Err(HalError::unsupported(
            "thermal sensors on macOS (SMC access is privileged)",
        ))
    }

    fn cpu_frequency(&self) -> Result<CpuFrequencyInfo, HalError> {
        Err(HalError::unsupported(
            "live per-core CPU frequency counters on macOS",
        ))
    }

    fn memory_errors(&self) -> Result<MemoryErrorCounts, HalError> {
        Err(HalError::unsupported("ECC memory error counters on macOS"))
    }

    fn storage_smart(&self) -> Result<Vec<StorageSmart>, HalError> {
        let value = self.run_json(
            "storage",
            SYSTEM_PROFILER,
            &[
                "SPStorageDataType",
                "SPNVMeDataType",
                "SPSerialATADataType",
                "-json",
            ],
        )?;
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for entry in json::array(&value, "SPStorageDataType") {
            let Some(drive) = physical_drive(entry) else {
                continue;
            };
            let Some(device) = device_name(drive, entry) else {
                continue;
            };
            let Some(health) = json::text(drive, "smart_status") else {
                continue;
            };
            if !seen.insert(device.clone()) {
                continue;
            }
            out.push(StorageSmart {
                device,
                // Neither system_profiler nor an unprivileged ioreg call
                // exposes the drive temperature.
                temperature_c: None,
                smart: SmartData {
                    health: Some(health),
                    power_on_hours: None,
                    unsafe_shutdowns: None,
                    media_errors: None,
                    wear_percent_used: None,
                    reallocated_sectors: None,
                    // system_profiler exposes none of the NVMe health-log
                    // fields, so they are not claimed.
                    error_log_entries: None,
                    available_spare_percent: None,
                    critical_warning_raw: None,
                    data_units_written: None,
                    data_units_read: None,
                    source: "system_profiler SPStorageDataType (SMART status)".to_owned(),
                },
            });
        }
        if out.is_empty() {
            return Err(HalError::unsupported(
                "SMART status on this Mac (system_profiler reported none)",
            ));
        }
        Ok(out)
    }

    fn network(&self) -> Result<Vec<NetworkInterface>, HalError> {
        let ports_text = self.run_text("ports", NETWORKSETUP, &["-listallhardwareports"])?;
        let ifconfig_text = self.run_text("ifconfig", IFCONFIG, &["-a"])?;
        let ports = parse_hardware_ports(&ports_text);
        if ports.is_empty() {
            return Err(HalError::unavailable("hardware ports"));
        }
        let interfaces = parse_ifconfig(&ifconfig_text);
        let mut out: Vec<NetworkInterface> = ports
            .into_iter()
            .map(|(port, device)| {
                let interface = interfaces.iter().find(|entry| entry.name == device);
                NetworkInterface {
                    name: device,
                    kind: link_kind(&port),
                    state: interface
                        .map_or_else(|| "unknown".to_owned(), |entry| entry.state.clone()),
                    speed_mbps: interface.and_then(|entry| entry.speed_mbps),
                    // MAC addresses are personal data and are never collected.
                    mac_redacted: true,
                }
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }

    fn audio(&self) -> Result<Vec<AudioDevice>, HalError> {
        let value = self.run_json("audio", SYSTEM_PROFILER, &["SPAudioDataType", "-json"])?;
        let devices = parse_audio(&value);
        if devices.is_empty() {
            return Err(HalError::unavailable("audio devices"));
        }
        Ok(devices)
    }
}

// ---------------------------------------------------------------- storage

/// Only volumes backed by a physical drive are storage devices; a network
/// share has no `physical_drive` object and is not one.
fn physical_drive(entry: &Value) -> Option<&Value> {
    entry.get("physical_drive").filter(|drive| !drive.is_null())
}

fn device_name(drive: &Value, entry: &Value) -> Option<String> {
    json::text(drive, "device_name")
        .or_else(|| json::text(drive, "media_name"))
        .or_else(|| json::text(entry, "_name"))
}

/// Physical drives, deduplicated by device name; a volume group repeats the
/// same drive for every volume it hosts.
fn storage_drives(value: &Value) -> Vec<StorageInfo> {
    let identities = drive_identities(value);
    let mut seen = BTreeSet::new();
    let mut drives = Vec::new();
    for entry in json::array(value, "SPStorageDataType") {
        let Some(physical) = physical_drive(entry) else {
            continue;
        };
        let Some(device) = device_name(physical, entry) else {
            continue;
        };
        if !seen.insert(device.clone()) {
            continue;
        }
        let lower_name = device.to_ascii_lowercase();
        let medium = json::text(physical, "medium_type").unwrap_or_default();
        let protocol = json::text(physical, "protocol").unwrap_or_default();
        let lower_medium = medium.to_ascii_lowercase();
        let lower_protocol = protocol.to_ascii_lowercase();
        let kind = if lower_protocol.contains("disk image")
            || lower_medium.contains("disk image")
            || lower_name.contains("disk image")
        {
            StorageKind::Virtual
        } else if lower_protocol.contains("nvme") || lower_name.contains("nvme") {
            StorageKind::Nvme
        } else if lower_medium.contains("solid state") {
            StorageKind::Ssd
        } else if lower_medium.contains("rotational") {
            StorageKind::Hdd
        } else {
            StorageKind::Unknown
        };
        let identity = identities.iter().find(|identity| {
            identity.model == device
                || device.contains(identity.model.as_str())
                || identity.model.contains(device.as_str())
        });
        drives.push(StorageInfo {
            device,
            model: Some(device_model(physical, entry)),
            serial: identity.and_then(|identity| identity.serial.clone()),
            firmware: identity.and_then(|identity| identity.firmware.clone()),
            capacity_bytes: json::unsigned(physical, "size_in_bytes")
                .or_else(|| json::unsigned(entry, "size_in_bytes"))
                .unwrap_or(0),
            kind,
            temperature_c: None,
            smart: None,
        });
    }
    drives
}

#[derive(Debug, Clone)]
struct DriveIdentity {
    model: String,
    serial: Option<String>,
    firmware: Option<String>,
}

fn drive_identities(value: &Value) -> Vec<DriveIdentity> {
    let mut identities = Vec::new();
    for (data_type, devices_key) in [
        ("SPNVMeDataType", "nvme_devices"),
        ("SPSerialATADataType", "sata_devices"),
    ] {
        for controller in json::array(value, data_type) {
            for device in json::array(controller, devices_key) {
                let Some(model) = json::text(device, "device_model") else {
                    continue;
                };
                identities.push(DriveIdentity {
                    model,
                    serial: json::text(device, "device_serial"),
                    firmware: json::text(device, "device_revision"),
                });
            }
        }
    }
    identities
}

fn device_model(drive: &Value, entry: &Value) -> String {
    json::text(drive, "device_name")
        .or_else(|| json::text(drive, "media_name"))
        .or_else(|| json::text(entry, "_name"))
        .unwrap_or_else(|| "storage device".to_owned())
}

// ---------------------------------------------------------------- battery

/// `ioreg -r -c AppleSmartBattery -w 0` prints one property per line as
/// `"Key" = value`. Values are numbers, `Yes`/`No`, or quoted strings.
fn ioreg_property<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    for line in text.lines() {
        let line = line.trim();
        let Some((left, right)) = line.split_once(" = ") else {
            continue;
        };
        if left.trim().trim_matches('"') == key {
            return Some(right.trim().trim_end_matches(',').trim().trim_matches('"'));
        }
    }
    None
}

fn ioreg_bool(text: &str, key: &str) -> Option<bool> {
    match ioreg_property(text, key)?.to_ascii_lowercase().as_str() {
        "yes" | "true" | "1" => Some(true),
        "no" | "false" | "0" => Some(false),
        _ => None,
    }
}

fn ioreg_u64(text: &str, key: &str) -> Option<u64> {
    let value = ioreg_property(text, key)?;
    value.parse::<u64>().ok().or_else(|| {
        // ioreg sometimes pads values with spaces; parse the first token.
        value.split_whitespace().next()?.parse().ok()
    })
}

fn parse_battery(text: &str) -> Option<BatteryInfo> {
    if !text.contains("AppleSmartBattery") {
        return None;
    }
    if ioreg_bool(text, "BatteryInstalled") != Some(true) {
        return None;
    }
    let voltage_mv = ioreg_u64(text, "Voltage").map(|value| value as f64);
    // AppleSmartBattery reports capacities in mAh; the model stores mWh.
    let to_mwh = |mah: Option<u64>| match (mah, voltage_mv) {
        (Some(mah), Some(mv)) if mah > 0 && mv > 0.0 => Some(mah as f64 * mv / 1000.0),
        _ => None,
    };
    let design_capacity_mwh = to_mwh(ioreg_u64(text, "DesignCapacity"));
    let full_charge_capacity_mwh = to_mwh(ioreg_u64(text, "AppleRawMaxCapacity"));
    let status = match (
        ioreg_bool(text, "ExternalConnected"),
        ioreg_bool(text, "IsCharging"),
        ioreg_bool(text, "FullyCharged"),
    ) {
        (_, Some(true), _) => BatteryStatus::Charging,
        (Some(false), _, _) => BatteryStatus::Discharging,
        (Some(true), _, Some(true)) => BatteryStatus::Full,
        (Some(true), Some(false), Some(false)) => BatteryStatus::NotCharging,
        _ => BatteryStatus::Unknown,
    };
    let temperature_c = ioreg_property(text, "Temperature")
        .and_then(|value| value.parse::<f64>().ok())
        .map(|tenths_kelvin| tenths_kelvin / 10.0 - 273.15)
        .filter(|value| (-40.0..=150.0).contains(value));
    Some(BatteryInfo {
        device: ioreg_property(text, "DeviceName")
            .unwrap_or("AppleSmartBattery")
            .to_owned(),
        design_capacity_mwh,
        full_charge_capacity_mwh,
        charge_cycles: ioreg_u64(text, "CycleCount").map(|value| value as u32),
        voltage_mv,
        temperature_c,
        current_ma: ioreg_property(text, "InstantAmperage")
            .and_then(|value| value.trim().parse::<i64>().ok())
            .map(|value| value as f64),
        status,
        source: "ioreg AppleSmartBattery; capacities converted from mAh at the reported voltage"
            .to_owned(),
    })
}

// ---------------------------------------------------------------- network

/// Parse `networksetup -listallhardwareports` into (port name, BSD device).
fn parse_hardware_ports(text: &str) -> Vec<(String, String)> {
    let mut port: Option<String> = None;
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("Hardware Port: ") {
            port = Some(name.trim().to_owned());
        } else if let Some(device) = line.strip_prefix("Device: ") {
            let device = device.trim();
            if let Some(name) = port.take()
                && !device.is_empty()
            {
                out.push((name, device.to_owned()));
            }
        }
    }
    out
}

#[derive(Debug, Clone)]
struct Interface {
    name: String,
    state: String,
    speed_mbps: Option<u64>,
}

/// Parse the block format of `ifconfig -a`. Only the first `status:` and
/// `media:` lines of a block are used; `lo0` and bridges are not physical
/// ports and are filtered out by the caller's port list.
fn parse_ifconfig(text: &str) -> Vec<Interface> {
    let mut out = Vec::new();
    let mut current: Option<Interface> = None;
    for line in text.lines() {
        if !line.starts_with([' ', '\t']) {
            if let Some(interface) = current.take() {
                out.push(interface);
            }
            let Some((name, _)) = line.split_once(':') else {
                continue;
            };
            if name.is_empty() || name.contains(char::is_whitespace) {
                continue;
            }
            current = Some(Interface {
                name: name.to_owned(),
                state: "unknown".to_owned(),
                speed_mbps: None,
            });
            continue;
        }
        let Some(interface) = current.as_mut() else {
            continue;
        };
        let trimmed = line.trim();
        if let Some(status) = trimmed.strip_prefix("status: ") {
            interface.state = if status.trim() == "active" {
                "up".to_owned()
            } else {
                "down".to_owned()
            };
        } else if let Some(media) = trimmed.strip_prefix("media: ") {
            interface.speed_mbps = media_speed(media);
        }
    }
    if let Some(interface) = current {
        out.push(interface);
    }
    out
}

fn media_speed(media: &str) -> Option<u64> {
    let lower = media.to_ascii_lowercase();
    [
        ("10gbase", 10_000),
        ("5gbase", 5_000),
        ("2500base", 2_500),
        ("1000base", 1_000),
        ("100base", 100),
        ("10base", 10),
    ]
    .iter()
    .find_map(|(needle, mbps)| lower.contains(needle).then_some(*mbps))
}

fn link_kind(port: &str) -> LinkKind {
    let lower = port.to_ascii_lowercase();
    if ["wi-fi", "wifi", "airport", "wireless"]
        .iter()
        .any(|needle| lower.contains(needle))
    {
        return LinkKind::Wifi;
    }
    if ["ethernet", "lan", "thunderbolt"]
        .iter()
        .any(|needle| lower.contains(needle))
    {
        return LinkKind::Ethernet;
    }
    if [
        "bridge", "vlan", "bond", "vpn", "ppp", "modem", "iphone", "ipad",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
    {
        return LinkKind::Virtual;
    }
    LinkKind::Unknown
}

// ---------------------------------------------------------------- audio

fn parse_audio(value: &Value) -> Vec<AudioDevice> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for root in json::array(value, "SPAudioDataType") {
        let items = json::array(root, "_items");
        let candidates: Vec<&Value> = if items.is_empty() { vec![root] } else { items };
        for item in candidates {
            let Some(name) = json::text(item, "_name") else {
                continue;
            };
            if name == "Devices" {
                continue;
            }
            let output = json::unsigned(item, "coreaudio_device_output").unwrap_or(0) > 0
                || json::text(item, "coreaudio_default_audio_output_device").as_deref()
                    == Some("spaudio_yes");
            let input = json::unsigned(item, "coreaudio_device_input").unwrap_or(0) > 0
                || json::text(item, "coreaudio_default_audio_input_device").as_deref()
                    == Some("spaudio_yes");
            let direction = match (output, input) {
                (true, true) => "playback/capture",
                (true, false) => "playback",
                (false, true) => "capture",
                (false, false) => "unknown",
            };
            if seen.insert((name.clone(), direction.to_owned())) {
                out.push(AudioDevice {
                    name,
                    direction: direction.to_owned(),
                });
            }
        }
    }
    out
}

// ---------------------------------------------------------------- helpers

fn leading_f32(text: &str) -> Option<f32> {
    let token = text.split_whitespace().next()?;
    token
        .trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.')
        .parse::<f32>()
        .ok()
}

fn leading_u32(text: &str) -> Option<u32> {
    let token = text.split_whitespace().next()?;
    let digits: String = token.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

fn parse_resolution(text: &str) -> Option<(u32, u32)> {
    let cleaned = text.replace(['×', 'X'], "x");
    let mut parts = cleaned.split('x');
    let width = leading_u32(parts.next()?)?;
    let height = leading_u32(parts.next()?)?;
    if width == 0 || height == 0 {
        return None;
    }
    Some((width, height))
}

/// Device class from the product family name. Anything else, including a
/// virtual machine, stays unknown rather than being guessed.
fn device_class(machine_name: Option<&str>) -> DeviceClass {
    let Some(name) = machine_name else {
        return DeviceClass::Unknown;
    };
    let lower = name.to_ascii_lowercase();
    if lower.contains("macbook") {
        DeviceClass::Laptop
    } else if lower.contains("imac")
        || lower.contains("mac mini")
        || lower.contains("mac studio")
        || lower.contains("mac pro")
    {
        DeviceClass::Desktop
    } else {
        DeviceClass::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(scenario: &str) -> MacOsProvider {
        MacOsProvider::with_runner(Arc::new(devicelab_hal::FixtureRunner::new(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(scenario),
        )))
    }

    #[test]
    fn system_identifies_a_macbook_pro() {
        let system = provider("apple-silicon").system().unwrap();
        assert_eq!(system.platform, Platform::MacOs);
        assert_eq!(system.device_class, DeviceClass::Laptop);
        assert_eq!(system.model.as_deref(), Some("MacBook Pro (Mac15,6)"));
        assert_eq!(system.serial.as_deref(), Some("C02X1234ABCD"));
        assert_eq!(system.firmware.as_deref(), Some("iBoot-10151.1.1"));
        assert_eq!(system.os, "macOS 14.5 (23F79)");
        assert_eq!(
            system.kernel.as_deref(),
            Some("Darwin Kernel Version 23.5.0")
        );
        assert_eq!(system.manufacturer, None, "no OEM field exists to report");
    }

    #[test]
    fn apple_silicon_cpu_falls_back_to_the_chip_name() {
        let cpu = provider("apple-silicon").cpu().unwrap();
        assert_eq!(cpu.brand, "Apple M3 Pro");
        assert_eq!(cpu.architecture, "arm64");
        assert_eq!(cpu.physical_cores, 12);
        assert_eq!(cpu.logical_cores, 12);
        assert_eq!(cpu.max_mhz, None, "ARM Macs expose no cpufrequency sysctl");
        assert!(cpu.features.is_empty());
    }

    #[test]
    fn intel_cpu_reads_brand_clock_and_features() {
        let cpu = provider("intel").cpu().unwrap();
        assert_eq!(cpu.brand, "Intel(R) Core(TM) i7-9750H CPU @ 2.60GHz");
        assert_eq!(cpu.architecture, "x86_64");
        assert_eq!(cpu.physical_cores, 6);
        assert_eq!(cpu.logical_cores, 12);
        assert_eq!(cpu.max_mhz, Some(4500));
        assert!(cpu.features.contains(&"avx2".to_owned()));
        assert!(cpu.features.contains(&"sse2".to_owned()));
        assert!(cpu.features.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn memory_uses_sysctl_total_when_modules_are_not_published() {
        let memory = provider("apple-silicon").memory().unwrap();
        assert_eq!(memory.total_bytes, 34_359_738_368);
        assert!(memory.modules.is_empty());
        assert_eq!(memory.channels, None);
    }

    #[test]
    fn intel_memory_parses_dimm_modules() {
        let memory = provider("intel").memory().unwrap();
        assert_eq!(memory.total_bytes, 17_179_869_184);
        assert_eq!(memory.modules.len(), 2);
        assert_eq!(memory.modules[0].size_bytes, 8_589_934_592);
        assert_eq!(memory.modules[0].speed_mt_s, Some(2667));
        assert_eq!(memory.modules[0].kind.as_deref(), Some("DDR4"));
        assert_eq!(memory.modules[0].slot.as_deref(), Some("BANK 0/DIMM0"));
    }

    #[test]
    fn storage_reports_the_apple_ssd_and_its_identity() {
        let disks = provider("apple-silicon").storage().unwrap();
        assert_eq!(disks.len(), 1);
        assert_eq!(disks[0].device, "APPLE SSD AP0512Z");
        assert_eq!(disks[0].model.as_deref(), Some("APPLE SSD AP0512Z"));
        assert_eq!(disks[0].kind, StorageKind::Ssd);
        assert_eq!(disks[0].capacity_bytes, 500_277_790_720);
        assert_eq!(disks[0].serial.as_deref(), Some("C02812345678"));
        assert_eq!(disks[0].firmware.as_deref(), Some("1216.100"));
    }

    #[test]
    fn storage_smart_reports_verified_health() {
        let smart = provider("apple-silicon").storage_smart().unwrap();
        assert_eq!(smart.len(), 1);
        assert_eq!(smart[0].device, "APPLE SSD AP0512Z");
        assert_eq!(smart[0].smart.health.as_deref(), Some("Verified"));
        assert_eq!(smart[0].smart.power_on_hours, None);
    }

    #[test]
    fn battery_converts_mah_to_mwh_at_the_reported_voltage() {
        let battery = provider("apple-silicon").battery().unwrap().unwrap();
        assert_eq!(battery.device, "bq20z451");
        assert_eq!(battery.design_capacity_mwh, Some(74_400.0));
        assert_eq!(battery.full_charge_capacity_mwh, Some(66_960.0));
        assert_eq!(battery.charge_cycles, Some(212));
        assert_eq!(battery.voltage_mv, Some(12_400.0));
        assert_eq!(battery.current_ma, Some(-650.0));
        assert_eq!(battery.status, BatteryStatus::Discharging);
        assert!((battery.temperature_c.unwrap() - 29.85).abs() < 0.01);
        assert!((battery.health_ratio().unwrap() - 0.9).abs() < 1e-9);
    }

    #[test]
    fn a_mac_mini_reports_no_battery() {
        assert!(provider("desktop").battery().unwrap().is_none());
    }

    #[test]
    fn gpu_and_display_come_from_system_profiler() {
        let gpus = provider("apple-silicon").gpu().unwrap();
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].model.as_deref(), Some("Apple M3 Pro"));
        assert_eq!(gpus[0].vendor.as_deref(), Some("Apple"));
        assert_eq!(gpus[0].vram_bytes, Some(19_327_352_832));
        let display = provider("apple-silicon").display().unwrap().unwrap();
        assert_eq!(display.width, 3024);
        assert_eq!(display.height, 1964);
        assert_eq!(display.refresh_hz, Some(120.0));
        assert_eq!(display.name.as_deref(), Some("Color LCD"));
        assert!(!display.hdr, "HDR is never claimed without a source");
    }

    #[test]
    fn network_joins_hardware_ports_with_interface_state() {
        let interfaces = provider("apple-silicon").network().unwrap();
        assert_eq!(interfaces.len(), 2);
        let wifi = interfaces.iter().find(|entry| entry.name == "en0").unwrap();
        assert_eq!(wifi.kind, LinkKind::Wifi);
        assert_eq!(wifi.state, "up");
        assert_eq!(wifi.speed_mbps, None, "Wi-Fi media is autoselect");
        let ethernet = interfaces.iter().find(|entry| entry.name == "en6").unwrap();
        assert_eq!(ethernet.kind, LinkKind::Ethernet);
        assert_eq!(ethernet.speed_mbps, Some(1000));
        assert!(ethernet.mac_redacted);
    }

    #[test]
    fn audio_endpoints_report_their_direction() {
        let devices = provider("apple-silicon").audio().unwrap();
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].name, "MacBook Pro Speakers");
        assert_eq!(devices[0].direction, "playback");
        assert_eq!(devices[1].direction, "capture");
        assert_eq!(devices[2].direction, "playback/capture");
    }

    #[test]
    fn device_class_never_guesses() {
        assert_eq!(device_class(Some("MacBook Pro")), DeviceClass::Laptop);
        assert_eq!(device_class(Some("MacBook Air")), DeviceClass::Laptop);
        assert_eq!(device_class(Some("iMac")), DeviceClass::Desktop);
        assert_eq!(device_class(Some("Mac mini")), DeviceClass::Desktop);
        assert_eq!(device_class(Some("Mac Studio")), DeviceClass::Desktop);
        assert_eq!(device_class(Some("Mac Pro")), DeviceClass::Desktop);
        assert_eq!(device_class(Some("VMware7,1")), DeviceClass::Unknown);
        assert_eq!(device_class(None), DeviceClass::Unknown);
    }

    #[test]
    fn resolution_and_media_speed_parsers_are_exact() {
        assert_eq!(parse_resolution("3024 x 1964"), Some((3024, 1964)));
        assert_eq!(parse_resolution("1512 x 982 Retina"), Some((1512, 982)));
        assert_eq!(parse_resolution("autoselect"), None);
        assert_eq!(
            media_speed("autoselect (1000baseT <full-duplex>)"),
            Some(1000)
        );
        assert_eq!(media_speed("10Gbase-T <full-duplex>"), Some(10_000));
        assert_eq!(media_speed("2500Base-T"), Some(2500));
        assert_eq!(media_speed("autoselect"), None);
    }

    #[test]
    fn a_stub_battery_without_any_properties_is_not_reported() {
        assert!(parse_battery("+-o AppleSmartBattery <class AppleSmartBattery>").is_none());
        assert!(parse_battery("\"BatteryInstalled\" = No\n\"DesignCapacity\" = 0").is_none());
    }
}
