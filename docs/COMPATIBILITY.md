# Compatibility

## Honest summary

Linux is the supported platform in 0.3.0 and was exercised on one aarch64
container. Windows and macOS providers exist and pass fixture tests; they have
never run on real hardware and are labelled `IMPLEMENTED_NOT_VERIFIED`. Android,
iOS/iPadOS and the boot environment are **not implemented**.

"Compiles" and "fixture-tested" are not "supported".

Field-by-field detail — which interface each value comes from, and the real
permission behaviour on the validation host — is in
[HARDWARE_COVERAGE.md](HARDWARE_COVERAGE.md).

## Platforms

| Platform | Adapter | State |
|---|---|---|
| Linux (x86_64, aarch64) | `adapters/linux` | Implemented and run here (aarch64); procfs/sysfs/DMI |
| Windows 10/11 | `adapters/windows` | Implemented; fixed CIM/PowerShell probes; fixture-tested only |
| macOS Intel / Apple Silicon | `adapters/macos` | Implemented; system_profiler/sysctl/pmset/ioreg; fixture-tested only |
| Linux in a boot environment | reuses Linux adapter | Not built |
| Android native | — | Not implemented |
| iOS / iPadOS | — | Not implemented |

## Linux data sources

| Data | Source | If missing |
|---|---|---|
| System identity | `/sys/class/dmi/id/*`, `/etc/os-release`, `/proc/sys/kernel/osrelease` | identity unknown, report note |
| Device class | DMI `chassis_type`, battery presence | `UNKNOWN` |
| CPU | `/proc/cpuinfo`, `cpufreq` sysfs | `NOT_AVAILABLE` |
| Memory | `/proc/meminfo` | `NOT_AVAILABLE` |
| Storage | `/sys/block/*`, `queue/rotational` | `NOT_AVAILABLE` |
| Battery | `/sys/class/power_supply/*` | error if the class is absent; `None` if only mains |
| Thermal | `/sys/class/thermal/thermal_zone*/temp` | `NOT_AVAILABLE` |
| GPU | `/sys/class/drm/card*/device/{vendor,device}` | `NOT_AVAILABLE` |
| Display | `/sys/class/drm/*/status`, `modes` | `NOT_AVAILABLE` |
| Network | `/sys/class/net/*` | `NOT_AVAILABLE` |
| Audio | `/proc/asound/cards` | `NOT_AVAILABLE` |

## Windows data sources

The adapter runs fixed scripts through the shared `exec` HAL:
`powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command
<script>`, with JSON produced by `ConvertTo-Json -Compress`. It never builds a
shell string from report data, applies a timeout and caps output at 4 MiB.

| Data | Source | If missing |
|---|---|---|
| Identity | `Win32_ComputerSystem`, `Win32_BIOS`, `Win32_OperatingSystem` | identity unknown |
| CPU | `Win32_Processor` | `NOT_AVAILABLE` |
| Memory | `Win32_PhysicalMemory`, `Win32_OperatingSystem` | total only or `NOT_AVAILABLE` |
| Storage | `Win32_DiskDrive`, `MSFT_PhysicalDisk` | `NOT_AVAILABLE` |
| Battery | `Win32_Battery` (design/full charge) | `NOT_AVAILABLE`; a desktop reports none |
| GPU | `Win32_VideoController` | `NOT_AVAILABLE` |
| Thermal | `MSAcpi_ThermalZoneTemperature` (tenths-Kelvin) | `NOT_AVAILABLE` |
| Memory errors / ECC | not probed | `NOT_AVAILABLE` with an explicit note |
| HDR | not probed | `false` |

UInt64 values may arrive as JSON strings; the parser accepts both.

## macOS data sources

| Data | Source | If missing |
|---|---|---|
| Identity | `system_profiler SPHardwareDataType`, `sw_vers` | identity unknown |
| CPU | `sysctl` (`machdep.cpu.brand_string`, `hw.*`) | `NOT_AVAILABLE` |
| Memory | `sysctl hw.memsize` | `NOT_AVAILABLE` |
| Storage | `system_profiler SPStorageDataType` | `NOT_AVAILABLE` |
| Battery | `ioreg` AppleSmartBattery, capacities converted mAh→mWh at reported mV | `NOT_AVAILABLE` on a desktop |
| GPU | `system_profiler SPDisplaysDataType` | `NOT_AVAILABLE` |
| Thermal / frequency | not probed | `NOT_AVAILABLE` with an explicit note |
| ECC / memory errors | not probed | `NOT_AVAILABLE` |
| HDR | not probed | `false` |

The battery conversion is deliberate: capacity in mAh is not comparable across
voltages, so the reported millivolt value is used to produce mWh. If the
voltage is absent, the adapter reports `NOT_AVAILABLE` rather than inventing it.

## Verified environments

| Environment | What was run | Result |
|---|---|---|
| Linux aarch64 development host (Termux/Ubuntu PRoot) | `cargo test --workspace --locked`; `detect`; `run --mode standard`; `verify`; package build | Tests pass. CPU, memory and storage parsed. `power_supply`, `asound`, DRM and `net` returned `Permission denied (os error 13)` and were reported as `NOT_AVAILABLE`, never passes. |
| Windows 10/11 | fixture tests only | 18 tests; no real run |
| macOS | fixture tests only | 15 tests; no real run |

### PRoot / container limitation

`/sys/class/power_supply`, `/sys/class/drm`, `/sys/class/net` and
`/proc/asound/cards` are not readable from this development container. DeviceLab
reports the read failure as `DL-E-DATA-001` with the OS error and marks the
component `NOT_AVAILABLE`; it does not infer a fault.

## Requirements

- Rust stable with edition 2024 support; `rust-version = 1.89`.
- `gcc`/`cc` for the bundled SQLite build (`rusqlite` feature `bundled`).
- Linux: read access to procfs/sysfs. No root is required for the built-in
  read-only tests; SMART needs a readable device node and is optional.
- Windows: PowerShell available (default on supported releases).
- macOS: the listed system tools are part of the OS.
- Local AI: an operator-supplied `llama-server` binary and a verified GGUF.
- Shaped-script PDF and console captures: Chromium (optional).
