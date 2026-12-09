//! Windows hardware provider.
//!
//! Every value comes from a documented, read-only source: the CIM/WMI classes
//! `Win32_*`, the storage reliability counters, the performance-counter class
//! `Win32_PerfFormattedData_Counters_ProcessorInformation`, the audio endpoint
//! registry hive and `powercfg /getactivescheme`. Each probe is a fixed
//! PowerShell script executed through [`CommandRunner`]: no shell is involved,
//! the argument list is constant, and no value read from the machine is ever
//! concatenated into a command.
//!
//! Not every field has a trustworthy source. CPU feature flags, ECC error
//! counters and per-battery temperature are not exposed by a documented
//! interface, so they are reported as unknown instead of guessed. A failed
//! probe is an explicit [`HalError`]; it is never interpreted as a hardware
//! fault.
//!
//! The parsers are exercised on captured output under `tests/fixtures`, so the
//! crate is verified on every platform that can compile it. Values produced on
//! real Windows hardware are `IMPLEMENTED_NOT_VERIFIED` until a run on that
//! hardware is recorded.

use std::sync::Arc;

use devicelab_common::{DeviceClass, ErrorCode, Platform};
use devicelab_hal::json::{
    array as array_field, boolean as boolean_field, integer as integer_field,
    integers as integers_field, number as number_field, text, unsigned as unsigned_field,
};
use devicelab_hal::{
    AudioDevice, BatteryInfo, BatteryStatus, CommandOutput, CommandRunner, CommandSpec,
    CoreFrequency, CpuFrequencyInfo, CpuInfo, DisplayInfo, GpuInfo, HalError, HardwareProvider,
    LinkKind, MemoryInfo, MemoryModule, NetworkInterface, SmartData, StorageInfo, StorageKind,
    StorageSmart, SystemInfo, SystemRunner, ThermalReading,
};
use serde_json::Value;

const POWERSHELL: &str = "powershell.exe";

/// Placeholder strings that firmware writes into SMBIOS when the field was
/// never programmed. They are not identities and must not be reported.
const PLACEHOLDERS: [&str; 12] = [
    "",
    "0",
    "none",
    "n/a",
    "not applicable",
    "not specified",
    "default string",
    "system serial number",
    "to be filled by o.e.m.",
    "to be filled by oem",
    "base board serial number",
    "unknown",
];

const SYSTEM_PROBE: &str = r#"$ErrorActionPreference = 'Stop'
$cs = Get-CimInstance -ClassName Win32_ComputerSystem
$bios = Get-CimInstance -ClassName Win32_BIOS
$os = Get-CimInstance -ClassName Win32_OperatingSystem
$enclosure = Get-CimInstance -ClassName Win32_SystemEnclosure
[pscustomobject]@{
  manufacturer = $cs.Manufacturer
  model = $cs.Model
  system_type = $cs.PCSystemType
  serial = $bios.SerialNumber
  firmware = $bios.SMBIOSBIOSVersion
  os = $os.Caption
  version = $os.Version
  build = $os.BuildNumber
  chassis = @($enclosure.ChassisTypes)
} | ConvertTo-Json -Compress -Depth 4"#;

const CPU_PROBE: &str = r#"$ErrorActionPreference = 'Stop'
$processors = Get-CimInstance -ClassName Win32_Processor
[pscustomobject]@{
  processors = @($processors | Select-Object Manufacturer, Name, NumberOfCores, NumberOfLogicalProcessors, MaxClockSpeed, CurrentClockSpeed, Architecture)
} | ConvertTo-Json -Compress -Depth 5"#;

const MEMORY_PROBE: &str = r#"$ErrorActionPreference = 'Stop'
$cs = Get-CimInstance -ClassName Win32_ComputerSystem
$modules = Get-CimInstance -ClassName Win32_PhysicalMemory
[pscustomobject]@{
  total = $cs.TotalPhysicalMemory
  modules = @($modules | Select-Object Capacity, Speed, ConfiguredClockSpeed, DeviceLocator, SMBIOSMemoryType)
} | ConvertTo-Json -Compress -Depth 5"#;

const STORAGE_PROBE: &str = r#"$ErrorActionPreference = 'SilentlyContinue'
$disks = @()
if (Get-Command Get-PhysicalDisk -ErrorAction SilentlyContinue) {
  foreach ($disk in @(Get-PhysicalDisk -ErrorAction SilentlyContinue)) {
    $disks += [pscustomobject]@{
      device = [string]$disk.DeviceId
      model = [string]$disk.FriendlyName
      serial = [string]$disk.SerialNumber
      firmware = [string]$disk.FirmwareVersion
      size = $disk.Size
      media = [int]$disk.MediaType
      bus = [int]$disk.BusType
      health = [string]$disk.HealthStatus
    }
  }
}
if ($disks.Count -eq 0) {
  foreach ($disk in @(Get-CimInstance -ClassName Win32_DiskDrive -ErrorAction SilentlyContinue)) {
    $disks += [pscustomobject]@{
      device = [string]$disk.Index
      model = [string]$disk.Model
      serial = [string]$disk.SerialNumber
      firmware = [string]$disk.FirmwareRevision
      size = $disk.Size
      media = $null
      bus = $null
      health = $null
    }
  }
}
[pscustomobject]@{ disks = $disks } | ConvertTo-Json -Compress -Depth 5"#;

const BATTERY_PROBE: &str = r#"$ErrorActionPreference = 'SilentlyContinue'
$static = @(Get-CimInstance -Namespace root/wmi -ClassName BatteryStaticData -ErrorAction SilentlyContinue)
$full = @(Get-CimInstance -Namespace root/wmi -ClassName BatteryFullChargedCapacity -ErrorAction SilentlyContinue)
$status = @(Get-CimInstance -Namespace root/wmi -ClassName BatteryStatus -ErrorAction SilentlyContinue)
[pscustomobject]@{
  static = @($static | Select-Object DeviceName, DesignedCapacity, CycleCount)
  full = @($full | Select-Object FullChargedCapacity, InstanceName)
  status = @($status | Select-Object Voltage, ChargeRate, DischargeRate, RemainingCapacity, PowerOnline, Charging, Discharging)
} | ConvertTo-Json -Compress -Depth 4"#;

const GPU_PROBE: &str = r#"$ErrorActionPreference = 'Stop'
$adapters = Get-CimInstance -ClassName Win32_VideoController
[pscustomobject]@{
  adapters = @($adapters | Select-Object Name, AdapterCompatibility, AdapterRAM, DriverVersion, PNPDeviceID)
} | ConvertTo-Json -Compress -Depth 4"#;

const DISPLAY_PROBE: &str = r#"$ErrorActionPreference = 'SilentlyContinue'
$monitors = @()
try { $monitors = @(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorID -ErrorAction Stop) } catch { $monitors = @() }
$controllers = @(Get-CimInstance -ClassName Win32_VideoController -ErrorAction SilentlyContinue)
[pscustomobject]@{
  monitors = @($monitors | ForEach-Object {
    [pscustomobject]@{
      manufacturer = @($_.ManufacturerName)
      name = @($_.UserFriendlyName)
      active = $_.Active
    }
  })
  controllers = @($controllers | Select-Object Name, CurrentHorizontalResolution, CurrentVerticalResolution, CurrentRefreshRate)
} | ConvertTo-Json -Compress -Depth 5"#;

const THERMAL_PROBE: &str = r#"$ErrorActionPreference = 'SilentlyContinue'
$zones = @(Get-CimInstance -Namespace root/wmi -ClassName MSAcpi_ThermalZoneTemperature -ErrorAction SilentlyContinue)
[pscustomobject]@{
  zones = @($zones | Select-Object InstanceName, CurrentTemperature)
} | ConvertTo-Json -Compress -Depth 3"#;

const NETWORK_PROBE: &str = r#"$ErrorActionPreference = 'SilentlyContinue'
$out = @()
foreach ($adapter in @(Get-NetAdapter -ErrorAction SilentlyContinue)) {
  $out += [pscustomobject]@{
    name = [string]$adapter.Name
    description = [string]$adapter.InterfaceDescription
    status = [string]$adapter.Status
    speed = $adapter.LinkSpeed
    media = [int]$adapter.MediaType
    physical = [int]$adapter.PhysicalMediaType
    virtual = [bool]$adapter.Virtual
  }
}
if ($out.Count -eq 0) {
  foreach ($adapter in @(Get-CimInstance -ClassName Win32_NetworkAdapter -ErrorAction SilentlyContinue | Where-Object { $null -ne $_.NetConnectionStatus })) {
    $out += [pscustomobject]@{
      name = [string]$adapter.NetConnectionID
      description = [string]$adapter.Name
      status = [string]$adapter.NetConnectionStatus
      speed = $adapter.Speed
      media = $null
      physical = $null
      virtual = $null
    }
  }
}
[pscustomobject]@{ adapters = $out } | ConvertTo-Json -Compress -Depth 4"#;

const AUDIO_PROBE: &str = r#"$ErrorActionPreference = 'SilentlyContinue'
$out = @()
$root = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio'
foreach ($direction in @('Render', 'Capture')) {
  $base = Join-Path $root $direction
  if (-not (Test-Path $base)) { continue }
  foreach ($endpoint in @(Get-ChildItem $base -ErrorAction SilentlyContinue)) {
    $state = (Get-ItemProperty $endpoint.PSPath -ErrorAction SilentlyContinue).DeviceState
    if ($state -ne 1) { continue }
    $propsPath = Join-Path $endpoint.PSPath 'Properties'
    if (-not (Test-Path $propsPath)) { continue }
    $props = Get-ItemProperty $propsPath -ErrorAction SilentlyContinue
    $name = $props.'{a45c254e-df1c-4efd-8020-67d146a850e0},2'
    $device = $props.'{b3f8fa53-0004-438e-9003-51a46e139bfc},6'
    if (-not $name) { continue }
    $role = if ($direction -eq 'Render') { 'playback' } else { 'capture' }
    $out += [pscustomobject]@{ name = [string]$name; device = [string]$device; direction = $role }
  }
}
if ($out.Count -eq 0) {
  foreach ($sound in @(Get-CimInstance -ClassName Win32_SoundDevice -ErrorAction SilentlyContinue)) {
    $out += [pscustomobject]@{ name = [string]$sound.Name; device = $null; direction = 'playback/capture' }
  }
}
[pscustomobject]@{ endpoints = $out } | ConvertTo-Json -Compress -Depth 4"#;

const SMART_PROBE: &str = r#"$ErrorActionPreference = 'SilentlyContinue'
$out = @()
foreach ($disk in @(Get-PhysicalDisk -ErrorAction SilentlyContinue)) {
  $counter = $null
  try { $counter = $disk | Get-StorageReliabilityCounter -ErrorAction Stop } catch { $counter = $null }
  $out += [pscustomobject]@{
    device = [string]$disk.DeviceId
    health = [string]$disk.HealthStatus
    temperature = if ($counter) { $counter.Temperature } else { $null }
    wear = if ($counter) { $counter.Wear } else { $null }
    power_on_hours = if ($counter) { $counter.PowerOnHours } else { $null }
    read_errors_uncorrected = if ($counter) { $counter.ReadErrorsUncorrected } else { $null }
    write_errors_uncorrected = if ($counter) { $counter.WriteErrorsUncorrected } else { $null }
  }
}
[pscustomobject]@{ counters = $out } | ConvertTo-Json -Compress -Depth 4"#;

const FREQUENCY_PROBE: &str = r#"$ErrorActionPreference = 'SilentlyContinue'
$cores = @()
foreach ($sample in @(Get-CimInstance -ClassName Win32_PerfFormattedData_Counters_ProcessorInformation -ErrorAction SilentlyContinue)) {
  if ($sample.Name -eq '_Total') { continue }
  $cores += [pscustomobject]@{
    instance = [string]$sample.Name
    frequency = $sample.ProcessorFrequency
    percent = $sample.PercentProcessorPerformance
  }
}
$scheme = ''
try { $scheme = (powercfg /getactivescheme) -join ' ' } catch { $scheme = '' }
$plan = $null
if ($scheme -match '\(([^)]+)\)') { $plan = $Matches[1] }
[pscustomobject]@{ cores = $cores; power_plan = $plan } | ConvertTo-Json -Compress -Depth 4"#;

/// Windows provider. The runner is injectable so the parsers can be verified
/// with captured probe output on any build host.
#[derive(Clone)]
pub struct WindowsProvider {
    runner: Arc<dyn CommandRunner>,
}

impl Default for WindowsProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsProvider {
    #[must_use]
    pub fn new() -> Self {
        Self::with_runner(Arc::new(SystemRunner::new()))
    }

    #[must_use]
    pub fn with_runner(runner: Arc<dyn CommandRunner>) -> Self {
        Self { runner }
    }

    fn probe(&self, name: &'static str, script: &'static str) -> Result<CommandOutput, HalError> {
        let spec = CommandSpec::new(
            name,
            POWERSHELL,
            [
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script,
            ],
        );
        self.runner.run(&spec)
    }

    fn json(&self, name: &'static str, script: &'static str) -> Result<Value, HalError> {
        let output = self.probe(name, script)?;
        if output.timed_out {
            return Err(HalError::new(
                ErrorCode::TestTimeout,
                format!("PowerShell probe '{name}' exceeded its timeout"),
            ));
        }
        if !output.success() {
            let detail = output.stderr.lines().next().unwrap_or("").trim();
            let message = if detail.is_empty() {
                format!(
                    "PowerShell probe '{name}' failed with exit code {:?}",
                    output.code
                )
            } else {
                format!("PowerShell probe '{name}' failed: {detail}")
            };
            let code = if detail.to_ascii_lowercase().contains("access is denied") {
                ErrorCode::PermissionDenied
            } else {
                ErrorCode::DataReadFailure
            };
            return Err(HalError::new(code, message));
        }
        let trimmed = output.stdout.trim();
        if trimmed.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(trimmed).map_err(|err| {
            HalError::new(
                ErrorCode::DataReadFailure,
                format!("PowerShell probe '{name}' returned invalid JSON: {err}"),
            )
        })
    }
}

impl HardwareProvider for WindowsProvider {
    fn platform(&self) -> Platform {
        Platform::Windows
    }

    fn system(&self) -> Result<SystemInfo, HalError> {
        let value = self.json("system", SYSTEM_PROBE)?;
        let manufacturer = identity(&value, "manufacturer");
        let model = identity(&value, "model");
        let serial = identity(&value, "serial");
        let chassis = integers_field(&value, "chassis");
        let system_type = integer_field(&value, "system_type");
        let caption = text(&value, "os");
        let build = text(&value, "build");
        let os = match (&caption, &build) {
            (Some(caption), Some(build)) => format!("{caption} (build {build})"),
            (Some(caption), None) => caption.clone(),
            _ => "Windows (version not reported)".to_owned(),
        };
        Ok(SystemInfo {
            manufacturer,
            model,
            serial,
            firmware: identity(&value, "firmware"),
            os,
            kernel: text(&value, "version"),
            platform: Platform::Windows,
            device_class: device_class(system_type, &chassis),
        })
    }

    fn cpu(&self) -> Result<CpuInfo, HalError> {
        let value = self.json("cpu", CPU_PROBE)?;
        let processors = array_field(&value, "processors");
        if processors.is_empty() {
            return Err(HalError::unavailable("Win32_Processor"));
        }
        let mut physical_cores = 0_u32;
        let mut logical_cores = 0_u32;
        let mut brand: Option<String> = None;
        let mut vendor: Option<String> = None;
        let mut max_mhz: Option<u32> = None;
        let mut architecture = None;
        for processor in &processors {
            if brand.is_none() {
                brand = text(processor, "Name");
            }
            if vendor.is_none() {
                vendor = text(processor, "Manufacturer");
            }
            if architecture.is_none() {
                architecture = integer_field(processor, "Architecture").map(cpu_architecture);
            }
            physical_cores = physical_cores
                .saturating_add(unsigned_field(processor, "NumberOfCores").unwrap_or(0) as u32);
            logical_cores = logical_cores.saturating_add(
                unsigned_field(processor, "NumberOfLogicalProcessors").unwrap_or(0) as u32,
            );
            if let Some(speed) = unsigned_field(processor, "MaxClockSpeed") {
                let speed = speed as u32;
                max_mhz = Some(max_mhz.map_or(speed, |current| current.max(speed)));
            }
        }
        let Some(brand) = brand else {
            return Err(HalError::new(
                ErrorCode::DataReadFailure,
                "Win32_Processor reported no processor name",
            ));
        };
        if logical_cores == 0 {
            // A zero core count would make the CPU test divide by it.
            return Err(HalError::new(
                ErrorCode::DataReadFailure,
                "Win32_Processor reported zero logical processors",
            ));
        }
        Ok(CpuInfo {
            vendor,
            brand,
            architecture: architecture.unwrap_or_else(|| std::env::consts::ARCH.to_owned()),
            physical_cores: physical_cores.max(1),
            logical_cores,
            // Windows does not publish a base clock; `MaxClockSpeed` is the
            // firmware ceiling and `CurrentClockSpeed` is only a snapshot.
            base_mhz: None,
            max_mhz,
            // CPU feature flags have no documented CIM property.
            features: Vec::new(),
        })
    }

    fn memory(&self) -> Result<MemoryInfo, HalError> {
        let value = self.json("memory", MEMORY_PROBE)?;
        let modules: Vec<MemoryModule> = array_field(&value, "modules")
            .iter()
            .filter_map(|module| {
                let size_bytes = unsigned_field(module, "Capacity").unwrap_or(0);
                if size_bytes == 0 {
                    return None;
                }
                Some(MemoryModule {
                    size_bytes,
                    speed_mt_s: unsigned_field(module, "ConfiguredClockSpeed")
                        .or_else(|| unsigned_field(module, "Speed"))
                        .map(|speed| speed as u32),
                    slot: text(module, "DeviceLocator"),
                    kind: memory_kind(integer_field(module, "SMBIOSMemoryType")),
                    // Bank locator, part number, manufacturer and configured
                    // clock need Win32_PhysicalMemory fields this probe does not
                    // currently request. They stay `None` rather than guessed.
                    manufacturer: None,
                    part_number: None,
                    bank_locator: None,
                    configured_mt_s: None,
                    voltage_mv: None,
                    ecc: None,
                })
            })
            .collect();
        let total_bytes = unsigned_field(&value, "total")
            .filter(|total| *total > 0)
            .unwrap_or_else(|| modules.iter().map(|module| module.size_bytes).sum());
        if total_bytes == 0 {
            return Err(HalError::new(
                ErrorCode::DataReadFailure,
                "Win32_ComputerSystem reported no physical memory",
            ));
        }
        Ok(MemoryInfo {
            total_bytes,
            modules,
            // Channel count is not published by any documented class.
            channels: None,
            // No array structure is read, so per-slot totals and ECC state are
            // left unstated instead of inferred.
            error_correction: None,
            slots_total: None,
            slots_populated: None,
            modules_source: None,
        })
    }

    fn storage(&self) -> Result<Vec<StorageInfo>, HalError> {
        let value = self.json("storage", STORAGE_PROBE)?;
        let disks = array_field(&value, "disks");
        if disks.is_empty() {
            return Err(HalError::unavailable("physical disks"));
        }
        Ok(disks
            .iter()
            .filter_map(|disk| {
                let device = text(disk, "device")?;
                let model = identity(disk, "model");
                Some(StorageInfo {
                    device,
                    model,
                    serial: identity(disk, "serial"),
                    firmware: identity(disk, "firmware"),
                    capacity_bytes: unsigned_field(disk, "size").unwrap_or(0),
                    kind: storage_kind(integer_field(disk, "bus"), integer_field(disk, "media")),
                    // Win32_DiskDrive and Get-PhysicalDisk do not report a
                    // temperature; the SMART probe does, when permitted.
                    temperature_c: None,
                    smart: None,
                })
            })
            .collect())
    }

    fn battery(&self) -> Result<Option<BatteryInfo>, HalError> {
        let value = self.json("battery", BATTERY_PROBE)?;
        let static_data = array_field(&value, "static");
        if static_data.is_empty() {
            return Ok(None);
        }
        let first = static_data[0];
        let full = array_field(&value, "full");
        let status = array_field(&value, "status");
        let full_capacity = full.first().and_then(|entry| {
            unsigned_field(entry, "FullChargedCapacity").map(|value| value as f64)
        });
        let status_entry = status.first();
        let voltage_mv = status_entry.and_then(|entry| number_field(entry, "Voltage"));
        let remaining = status_entry.and_then(|entry| number_field(entry, "RemainingCapacity"));
        let charging = status_entry.and_then(|entry| boolean_field(entry, "Charging"));
        let discharging = status_entry.and_then(|entry| boolean_field(entry, "Discharging"));
        let online = status_entry.and_then(|entry| boolean_field(entry, "PowerOnline"));
        let is_full = matches!(online, Some(true))
            && matches!((remaining, full_capacity), (Some(remaining), Some(full)) if remaining > 0.0 && remaining + 1.0 >= full);
        let status = match (charging, discharging) {
            (Some(true), _) => BatteryStatus::Charging,
            (_, Some(true)) => BatteryStatus::Discharging,
            _ if is_full => BatteryStatus::Full,
            (Some(false), Some(false)) if online == Some(true) => BatteryStatus::NotCharging,
            (Some(false), Some(false)) => BatteryStatus::Unknown,
            _ => BatteryStatus::Unknown,
        };
        Ok(Some(BatteryInfo {
            device: text(first, "DeviceName").unwrap_or_else(|| "Battery".to_owned()),
            design_capacity_mwh: unsigned_field(first, "DesignedCapacity")
                .filter(|value| *value > 0)
                .map(|value| value as f64),
            full_charge_capacity_mwh: full_capacity.filter(|value| *value > 0.0),
            charge_cycles: unsigned_field(first, "CycleCount").map(|value| value as u32),
            voltage_mv,
            // The battery WMI classes do not expose a temperature.
            temperature_c: None,
            current_ma: None,
            status,
            source: "root/wmi BatteryStaticData, BatteryFullChargedCapacity, BatteryStatus"
                .to_owned(),
        }))
    }

    fn gpu(&self) -> Result<Vec<GpuInfo>, HalError> {
        let value = self.json("gpu", GPU_PROBE)?;
        let adapters = array_field(&value, "adapters");
        Ok(adapters
            .iter()
            .filter_map(|adapter| {
                let model = text(adapter, "Name")?;
                // WMI truncates AdapterRAM to 32 bits; a capped value would be
                // reported as 4 GiB, so it is treated as unknown instead.
                let vram_bytes = unsigned_field(adapter, "AdapterRAM")
                    .filter(|&bytes| bytes != 0 && bytes < u64::from(u32::MAX));
                Some(GpuInfo {
                    vendor: text(adapter, "AdapterCompatibility"),
                    model: Some(model),
                    vram_bytes,
                    driver: text(adapter, "DriverVersion"),
                    pci_id: text(adapter, "PNPDeviceID")
                        .as_deref()
                        .and_then(pci_id_from_pnp),
                })
            })
            .collect())
    }

    fn display(&self) -> Result<Option<DisplayInfo>, HalError> {
        let value = self.json("display", DISPLAY_PROBE)?;
        let monitors = array_field(&value, "monitors");
        let controllers = array_field(&value, "controllers");
        let name = monitors
            .iter()
            .find(|monitor| monitor_active(monitor))
            .and_then(|monitor| {
                utf16_field(monitor, "name").or_else(|| utf16_field(monitor, "manufacturer"))
            })
            .or_else(|| {
                controllers
                    .first()
                    .and_then(|controller| text(controller, "Name"))
            });
        let mode = controllers.iter().find_map(|controller| {
            let width = unsigned_field(controller, "CurrentHorizontalResolution")?;
            let height = unsigned_field(controller, "CurrentVerticalResolution")?;
            if width == 0 || height == 0 {
                return None;
            }
            Some((
                width as u32,
                height as u32,
                number_field(controller, "CurrentRefreshRate"),
            ))
        });
        let Some((width, height, refresh_hz)) = mode else {
            return Ok(None);
        };
        Ok(Some(DisplayInfo {
            width,
            height,
            refresh_hz: refresh_hz.map(|hz| hz as f32),
            // HDR state has no documented CIM property; it is not claimed.
            hdr: false,
            // EDID descriptor blocks are not exposed through CIM, so the
            // declared refresh range, panel size, colour depth and panel year
            // stay unstated rather than derived from the current mode.
            refresh_min_hz: None,
            refresh_max_hz: None,
            preferred_refresh_hz: None,
            color_depth_bpc: None,
            physical_width_mm: None,
            physical_height_mm: None,
            panel_manufactured_year: None,
            name: name.or_else(|| Some(format!("{width}x{height}"))),
        }))
    }

    fn thermal(&self) -> Result<Vec<ThermalReading>, HalError> {
        let value = self.json("thermal", THERMAL_PROBE)?;
        let zones = array_field(&value, "zones");
        let readings: Vec<ThermalReading> = zones
            .iter()
            .filter_map(|zone| {
                // MSAcpi reports tenths of a kelvin.
                let raw = number_field(zone, "CurrentTemperature")?;
                let temp_c = raw / 10.0 - 273.15;
                if !(-40.0..=150.0).contains(&temp_c) {
                    return None;
                }
                Some(ThermalReading {
                    sensor: text(zone, "InstanceName")
                        .unwrap_or_else(|| "ACPI thermal zone".to_owned()),
                    temp_c,
                })
            })
            .collect();
        Ok(readings)
    }

    fn cpu_frequency(&self) -> Result<CpuFrequencyInfo, HalError> {
        let value = self.json("cpufreq", FREQUENCY_PROBE)?;
        let mut cores: Vec<CoreFrequency> = array_field(&value, "cores")
            .iter()
            .filter_map(|sample| {
                let current_mhz = unsigned_field(sample, "frequency")? as u32;
                if current_mhz == 0 {
                    return None;
                }
                let instance = text(sample, "instance")?;
                let cpu = instance
                    .rsplit(',')
                    .next()
                    .and_then(|index| index.trim().parse::<u32>().ok())?;
                Some(CoreFrequency {
                    cpu,
                    current_mhz,
                    // Windows exposes neither a per-core policy floor nor a
                    // policy ceiling through this counter class.
                    min_mhz: None,
                    max_mhz: None,
                    rated_max_mhz: None,
                })
            })
            .collect();
        if cores.is_empty() {
            return Err(HalError::unavailable(
                "live CPU frequency counters (Processor Information)",
            ));
        }
        cores.sort_by_key(|core| core.cpu);
        cores.dedup_by_key(|core| core.cpu);
        Ok(CpuFrequencyInfo {
            governor: text(&value, "power_plan"),
            // A single counter class backs every core; there is no driver name.
            driver: None,
            cores,
            source: "Windows performance counters (Processor Information); active power scheme \
                     reported as the governor"
                .to_owned(),
        })
    }

    fn memory_errors(&self) -> Result<devicelab_hal::MemoryErrorCounts, HalError> {
        // Correctable and uncorrectable WHEA events are only published as
        // event-log records whose classification differs per vendor; reading
        // them would not produce a comparable counter. Reporting "0 errors"
        // without EDAC would be a false clean bill of health.
        Err(HalError::unsupported(
            "ECC memory error counters on Windows",
        ))
    }

    fn storage_smart(&self) -> Result<Vec<StorageSmart>, HalError> {
        let value = self.json("disksmart", SMART_PROBE)?;
        let counters = array_field(&value, "counters");
        if counters.is_empty() {
            return Err(HalError::unavailable(
                "storage reliability counters (Get-StorageReliabilityCounter)",
            ));
        }
        Ok(counters
            .iter()
            .filter_map(|counter| {
                let device = text(counter, "device")?;
                let temperature_c = number_field(counter, "temperature")
                    .filter(|value| (-40.0..=150.0).contains(value));
                Some(StorageSmart {
                    device,
                    temperature_c,
                    smart: SmartData {
                        health: text(counter, "health"),
                        power_on_hours: unsigned_field(counter, "power_on_hours"),
                        // Neither unsafe shutdowns nor reallocated sectors are
                        // exposed by the reliability counter class.
                        unsafe_shutdowns: None,
                        media_errors: unsigned_field(counter, "read_errors_uncorrected")
                            .max(unsigned_field(counter, "write_errors_uncorrected")),
                        wear_percent_used: number_field(counter, "wear"),
                        reallocated_sectors: None,
                        // Storage Reliability Counters expose none of the NVMe
                        // log fields, so they are not claimed.
                        error_log_entries: None,
                        available_spare_percent: None,
                        critical_warning_raw: None,
                        data_units_written: None,
                        data_units_read: None,
                        source: "Get-StorageReliabilityCounter".to_owned(),
                    },
                })
            })
            .collect())
    }

    fn network(&self) -> Result<Vec<NetworkInterface>, HalError> {
        let value = self.json("network", NETWORK_PROBE)?;
        let adapters = array_field(&value, "adapters");
        if adapters.is_empty() {
            return Err(HalError::unavailable("network adapters"));
        }
        let mut interfaces: Vec<NetworkInterface> = adapters
            .iter()
            .filter_map(|adapter| {
                let name = text(adapter, "name")
                    .or_else(|| text(adapter, "description"))
                    .or_else(|| Some(format!("adapter {}", adapter)))?;
                Some(NetworkInterface {
                    name,
                    kind: link_kind(adapter),
                    state: link_state(adapter),
                    speed_mbps: parse_link_speed(adapter.get("speed")),
                    // MAC addresses are personal data and are never collected.
                    mac_redacted: true,
                })
            })
            .collect();
        interfaces.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(interfaces)
    }

    fn audio(&self) -> Result<Vec<AudioDevice>, HalError> {
        let value = self.json("audio", AUDIO_PROBE)?;
        let endpoints = array_field(&value, "endpoints");
        if endpoints.is_empty() {
            return Err(HalError::unavailable("audio endpoints"));
        }
        Ok(endpoints
            .iter()
            .filter_map(|endpoint| {
                Some(AudioDevice {
                    name: text(endpoint, "name")?,
                    direction: text(endpoint, "direction")
                        .unwrap_or_else(|| "playback/capture".to_owned()),
                })
            })
            .collect())
    }
}

// ---------------------------------------------------------------- helpers

fn identity(value: &Value, key: &str) -> Option<String> {
    let text = text(value, key)?;
    let lowered = text.to_ascii_lowercase();
    (!PLACEHOLDERS.contains(&lowered.as_str())).then_some(text)
}

fn utf16_field(value: &Value, key: &str) -> Option<String> {
    let units: Vec<u16> = match value.get(key)? {
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_u64)
            .map_while(|unit| u16::try_from(unit).ok())
            .collect(),
        Value::String(text) => text
            .trim()
            .trim_end_matches('\0')
            .chars()
            .map(u32::from)
            .filter_map(|c| u16::try_from(c).ok())
            .collect(),
        _ => return None,
    };
    if units.is_empty() {
        return None;
    }
    let decoded: String = String::from_utf16_lossy(&units);
    let trimmed = decoded.trim_matches('\0').trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn monitor_active(monitor: &Value) -> bool {
    boolean_field(monitor, "active").unwrap_or(true)
}

fn cpu_architecture(code: i64) -> String {
    match code {
        0 => "x86".to_owned(),
        1 => "mips".to_owned(),
        2 => "alpha".to_owned(),
        3 => "powerpc".to_owned(),
        5 => "arm".to_owned(),
        6 => "ia64".to_owned(),
        9 => "x86_64".to_owned(),
        12 => "arm64".to_owned(),
        other => format!("unknown ({other})"),
    }
}

fn memory_kind(smbios: Option<i64>) -> Option<String> {
    let name = match smbios? {
        20 => "DDR",
        21 => "DDR2",
        22 => "DDR2 FB-DIMM",
        24 => "DDR3",
        26 => "DDR4",
        27 => "LPDDR",
        28 => "LPDDR2",
        29 => "LPDDR3",
        30 => "LPDDR4",
        34 => "DDR5",
        35 => "LPDDR5",
        _ => return None,
    };
    Some(name.to_owned())
}

fn storage_kind(bus: Option<i64>, media: Option<i64>) -> StorageKind {
    match bus {
        // STORAGE_BUS_TYPE: 13 = MMC/SD, 14..=16 = virtual, 17 = NVMe.
        Some(17) => StorageKind::Nvme,
        Some(13) => StorageKind::SdMmc,
        Some(14..=16) => StorageKind::Virtual,
        _ => match media {
            // STORAGE_MEDIA_TYPE: 3 = HDD, 4 = SSD, 5 = SCM.
            Some(3) => StorageKind::Hdd,
            Some(4 | 5) => StorageKind::Ssd,
            _ => StorageKind::Unknown,
        },
    }
}

fn pci_id_from_pnp(pnp: &str) -> Option<String> {
    let upper = pnp.to_ascii_uppercase();
    let vendor = upper.split("VEN_").nth(1)?.get(..4)?;
    let device = upper.split("DEV_").nth(1)?.get(..4)?;
    if !vendor.chars().all(|c| c.is_ascii_hexdigit())
        || !device.chars().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    Some(format!(
        "{}:{}",
        vendor.to_ascii_lowercase(),
        device.to_ascii_lowercase()
    ))
}

fn link_kind(adapter: &Value) -> LinkKind {
    let description = text(adapter, "description")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let name = text(adapter, "name")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let physical = integer_field(adapter, "physical");
    let media = integer_field(adapter, "media");
    if description.contains("loopback") || name.contains("loopback") {
        return LinkKind::Loopback;
    }
    if boolean_field(adapter, "virtual") == Some(true) {
        return LinkKind::Virtual;
    }
    if matches!(physical, Some(1 | 9))
        || media == Some(9)
        || ["wi-fi", "wifi", "wireless", "wlan", "802.11"]
            .iter()
            .any(|needle| description.contains(needle) || name.contains(needle))
    {
        return LinkKind::Wifi;
    }
    // NDIS_PHYSICAL_MEDIUM: 14 = native 802.3. MediaType 0 is 802.3.
    if physical == Some(14) || media == Some(0) {
        return LinkKind::Ethernet;
    }
    LinkKind::Unknown
}

fn link_state(adapter: &Value) -> String {
    match text(adapter, "status")
        .as_deref()
        .map(str::to_ascii_lowercase)
    {
        Some(status) if status == "up" => "up".to_owned(),
        Some(status) if status == "disconnected" || status == "down" => "down".to_owned(),
        Some(status) if !status.is_empty() => status,
        _ => "unknown".to_owned(),
    }
}

fn parse_link_speed(value: Option<&Value>) -> Option<u64> {
    match value? {
        // Win32_NetworkAdapter.Speed is bits per second.
        Value::Number(number) => {
            let bits = number.as_f64()?;
            (bits > 0.0).then(|| (bits / 1_000_000.0).round() as u64)
        }
        Value::String(text) => {
            let trimmed = text.trim().replace(',', "");
            let (number, unit) = trimmed
                .split_once(char::is_whitespace)
                .map_or((trimmed.as_str(), ""), |(number, unit)| (number, unit));
            let number: f64 = number.parse().ok()?;
            let mbps = match unit.trim().to_ascii_lowercase().as_str() {
                "gbps" | "gbit/s" => number * 1000.0,
                "mbps" | "mbit/s" => number,
                "kbps" | "kbit/s" => number / 1000.0,
                "" | "bps" | "bit/s" => number / 1_000_000.0,
                _ => return None,
            };
            (mbps > 0.0).then(|| mbps.round() as u64)
        }
        _ => None,
    }
}

/// Device class from the documented `PCSystemType` and `ChassisTypes` values.
/// Anything not covered stays unknown; a battery is not used as a guess.
fn device_class(system_type: Option<i64>, chassis: &[i64]) -> DeviceClass {
    match system_type {
        // 1 = Desktop, 2 = Mobile, 3 = Workstation, 4/5/7 = server form
        // factors. A server is reported as a desktop, as the model has no
        // server class.
        Some(2) => return DeviceClass::Laptop,
        Some(1 | 3 | 4 | 5 | 6 | 7 | 8) => return DeviceClass::Desktop,
        _ => {}
    }
    for kind in chassis {
        match kind {
            // 8 Portable, 9 Laptop, 10 Notebook, 14 Sub Notebook.
            8 | 9 | 10 | 14 => return DeviceClass::Laptop,
            // 30 Tablet, 31 Convertible, 32 Detachable.
            30..=32 => return DeviceClass::Tablet,
            // 3..7 desktops, 15/16 space-saving, 17 main chassis, 23 rack,
            // 25/28/29 and 1 (Other) are desktop-class enclosures.
            1 | 3 | 4 | 5 | 6 | 7 | 15 | 16 | 17 | 23 | 25 | 28 | 29 => {
                return DeviceClass::Desktop;
            }
            _ => {}
        }
    }
    DeviceClass::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(scenario: &str) -> WindowsProvider {
        WindowsProvider::with_runner(Arc::new(devicelab_hal::FixtureRunner::new(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures")
                .join(scenario),
        )))
    }

    #[test]
    fn system_reads_identity_and_drops_placeholder_serial() {
        let system = provider("desktop").system().unwrap();
        assert_eq!(system.platform, Platform::Windows);
        assert_eq!(system.device_class, DeviceClass::Desktop);
        assert_eq!(
            system.manufacturer.as_deref(),
            Some("ASUSTeK COMPUTER INC.")
        );
        assert_eq!(system.model.as_deref(), Some("PRIME B650-PLUS"));
        assert_eq!(
            system.serial, None,
            "a placeholder serial is not an identity"
        );
        assert_eq!(system.firmware.as_deref(), Some("3602"));
        assert_eq!(system.kernel.as_deref(), Some("10.0.22631"));
        assert!(system.os.contains("build 22631"), "{}", system.os);
    }

    #[test]
    fn laptop_is_detected_from_the_system_type() {
        let system = provider("laptop").system().unwrap();
        assert_eq!(system.device_class, DeviceClass::Laptop);
    }

    #[test]
    fn device_class_never_guesses() {
        assert_eq!(device_class(Some(2), &[]), DeviceClass::Laptop);
        assert_eq!(device_class(Some(1), &[]), DeviceClass::Desktop);
        assert_eq!(device_class(None, &[32]), DeviceClass::Tablet);
        assert_eq!(device_class(None, &[9, 32]), DeviceClass::Laptop);
        assert_eq!(device_class(None, &[23]), DeviceClass::Desktop);
        assert_eq!(device_class(None, &[2]), DeviceClass::Unknown);
        assert_eq!(device_class(None, &[]), DeviceClass::Unknown);
    }

    #[test]
    fn cpu_sums_sockets_and_keeps_the_highest_clock() {
        let cpu = provider("desktop").cpu().unwrap();
        assert_eq!(cpu.brand, "AMD Ryzen 9 7900X 12-Core Processor");
        assert_eq!(cpu.vendor.as_deref(), Some("AuthenticAMD"));
        assert_eq!(cpu.architecture, "x86_64");
        assert_eq!(cpu.physical_cores, 12);
        assert_eq!(cpu.logical_cores, 24);
        assert_eq!(cpu.max_mhz, Some(4700));
        assert!(cpu.features.is_empty(), "feature flags are not guessed");
    }

    #[test]
    fn memory_accepts_numeric_and_string_capacities() {
        let memory = provider("desktop").memory().unwrap();
        assert_eq!(memory.total_bytes, 68_719_476_736);
        assert_eq!(memory.modules.len(), 2);
        assert_eq!(memory.modules[0].size_bytes, 34_359_738_368);
        assert_eq!(memory.modules[0].kind.as_deref(), Some("DDR5"));
        assert_eq!(memory.modules[0].slot.as_deref(), Some("DIMM_A1"));
        assert_eq!(memory.modules[1].size_bytes, 34_359_738_368);
        assert_eq!(memory.modules[1].speed_mt_s, Some(6000));
    }

    #[test]
    fn storage_maps_nvme_bus_type() {
        let disks = provider("desktop").storage().unwrap();
        assert_eq!(disks.len(), 1);
        assert_eq!(disks[0].device, "0");
        assert_eq!(disks[0].kind, StorageKind::Nvme);
        assert_eq!(disks[0].capacity_bytes, 1_000_204_886_016);
        assert_eq!(disks[0].model.as_deref(), Some("Samsung SSD 990 PRO 1TB"));
    }

    #[test]
    fn battery_reports_capacity_and_cycles() {
        let battery = provider("laptop").battery().unwrap().unwrap();
        assert_eq!(battery.device, "DELL XYZ123");
        assert_eq!(battery.design_capacity_mwh, Some(60_000.0));
        assert_eq!(battery.full_charge_capacity_mwh, Some(54_000.0));
        assert_eq!(battery.charge_cycles, Some(212));
        assert_eq!(battery.voltage_mv, Some(12_400.0));
        assert_eq!(battery.status, BatteryStatus::Discharging);
        assert!((battery.health_ratio().unwrap() - 0.9).abs() < 1e-9);
    }

    #[test]
    fn a_desktop_without_a_battery_reports_none() {
        assert!(provider("desktop").battery().unwrap().is_none());
    }

    #[test]
    fn gpu_extracts_the_pci_identifier_and_ignores_capped_vram() {
        let gpus = provider("desktop").gpu().unwrap();
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].pci_id.as_deref(), Some("10de:2684"));
        assert_eq!(
            gpus[0].vram_bytes, None,
            "0xFFFFFFFF is the WMI cap, not 4 GiB"
        );
        assert_eq!(gpus[0].driver.as_deref(), Some("31.0.15.5222"));
    }

    #[test]
    fn display_decodes_utf16_monitor_names() {
        let display = provider("desktop").display().unwrap().unwrap();
        assert_eq!(display.width, 2560);
        assert_eq!(display.height, 1440);
        assert_eq!(display.refresh_hz, Some(165.0));
        assert_eq!(display.name.as_deref(), Some("DELL U2723QE"));
        assert!(!display.hdr, "HDR is never claimed without a source");
    }

    #[test]
    fn thermal_converts_tenths_of_a_kelvin() {
        let readings = provider("desktop").thermal().unwrap();
        assert_eq!(readings.len(), 2);
        assert!((readings[0].temp_c - 45.0).abs() < 0.01);
        assert_eq!(readings[0].sensor, "ACPI\\ThermalZone\\TZ00");
        assert!((readings[1].temp_c - 38.5).abs() < 0.01);
    }

    #[test]
    fn frequency_maps_counter_instances_to_cores() {
        let frequency = provider("desktop").cpu_frequency().unwrap();
        assert_eq!(frequency.governor.as_deref(), Some("Balanced"));
        assert_eq!(frequency.cores.len(), 2);
        assert_eq!(frequency.cores[0].cpu, 0);
        assert_eq!(frequency.cores[0].current_mhz, 4200);
        assert_eq!(frequency.cores[1].cpu, 1);
        assert_eq!(frequency.cores[1].current_mhz, 3800);
    }

    #[test]
    fn disksmart_maps_wear_and_temperature() {
        let smart = provider("desktop").storage_smart().unwrap();
        assert_eq!(smart.len(), 1);
        assert_eq!(smart[0].device, "0");
        assert_eq!(smart[0].temperature_c, Some(38.0));
        let data = &smart[0].smart;
        assert_eq!(data.health.as_deref(), Some("Healthy"));
        assert_eq!(data.power_on_hours, Some(1234));
        assert_eq!(data.wear_percent_used, Some(3.0));
        assert_eq!(data.media_errors, Some(0));
    }

    #[test]
    fn network_parses_speed_strings_and_wireless_physical_medium() {
        let interfaces = provider("desktop").network().unwrap();
        assert_eq!(interfaces.len(), 2);
        let wifi = interfaces
            .iter()
            .find(|interface| interface.name == "Wi-Fi")
            .unwrap();
        assert_eq!(wifi.kind, LinkKind::Wifi);
        assert_eq!(wifi.speed_mbps, Some(867));
        let ethernet = interfaces
            .iter()
            .find(|interface| interface.name == "Ethernet")
            .unwrap();
        assert_eq!(ethernet.kind, LinkKind::Ethernet);
        assert_eq!(ethernet.speed_mbps, Some(1000));
        assert!(ethernet.mac_redacted);
    }

    #[test]
    fn audio_endpoints_carry_their_direction() {
        let devices = provider("desktop").audio().unwrap();
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].name, "Speakers (Realtek Audio)");
        assert_eq!(devices[0].direction, "playback");
        assert_eq!(devices[1].direction, "capture");
    }

    #[test]
    fn link_speeds_are_parsed_without_rounding_errors() {
        let cases = [
            (serde_json::json!("1 Gbps"), Some(1000)),
            (serde_json::json!("2.5 Gbps"), Some(2500)),
            (serde_json::json!("100 Mbps"), Some(100)),
            (serde_json::json!("1,000 Mbps"), Some(1000)),
            (serde_json::json!(1_000_000_000_u64), Some(1000)),
            (serde_json::json!("unknown"), None),
            (serde_json::json!(null), None),
        ];
        for (value, expected) in cases {
            assert_eq!(parse_link_speed(Some(&value)), expected, "{value}");
        }
    }

    #[test]
    fn pci_ids_are_only_reported_for_well_formed_pnp_strings() {
        assert_eq!(
            pci_id_from_pnp("PCI\\VEN_10DE&DEV_2684&SUBSYS_16C110DE&REV_A1\\6&1A2B3C4D&0&0008"),
            Some("10de:2684".to_owned())
        );
        assert_eq!(pci_id_from_pnp("USB\\VID_1234&PID_5678"), None);
        assert_eq!(pci_id_from_pnp("PCI\\VEN_ZZZZ&DEV_0000"), None);
    }

    #[test]
    fn placeholder_identities_are_rejected() {
        for placeholder in [
            "To Be Filled By O.E.M.",
            "Default string",
            "0",
            "None",
            "  ",
        ] {
            let value = serde_json::json!({ "model": placeholder });
            assert_eq!(identity(&value, "model"), None, "{placeholder}");
        }
        let value = serde_json::json!({ "model": "XPS 15 9530" });
        assert_eq!(identity(&value, "model").as_deref(), Some("XPS 15 9530"));
    }
}
