# Compatibility

## Honest summary

Only the Linux adapter is implemented in `0.2.0`. Windows, macOS, Android,
iOS/iPadOS and console adapters are **not implemented**. The engine and report
format are platform-neutral, but no claim is made that they read hardware on
those platforms yet.

## Platforms

| Platform | Adapter | State |
|---|---|---|
| Linux (x86_64, aarch64) | `adapters/linux` | Implemented; procfs/sysfs/DMI |
| Linux in a boot environment | reuses Linux adapter | Planned; not built |
| Windows 10/11 | — | Not implemented |
| macOS Intel / Apple Silicon | — | Not implemented |
| Android | — | Not implemented (planned mobile app) |
| iOS / iPadOS | — | Not implemented |
| PlayStation / Xbox / Switch | — | Not implemented |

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

Not exposed through these interfaces and therefore reported as unknown:

- GPU VRAM size.
- Display refresh rate and HDR capability.
- SMART / NVMe wear counters, power-on hours, unsafe shutdowns (requires
  privileged ioctl or `smartctl`).
- RAM module speed, slot and channel count.
- Battery manufacture date and design voltage on some firmware.
- MAC addresses (deliberately not collected).

## Verified environments

| Environment | What was run | Result |
|---|---|---|
| Linux aarch64 development host (Termux/Ubuntu PRoot container) | `cargo test --workspace`; `devicelab detect`; `run --mode standard`; `verify` | Tests pass. CPU (aarch64, ARM MIDR part names), memory and storage parsed from procfs/sysfs. `power_supply`, `asound`, DRM and `net` returned `Permission denied (os error 13)` inside PRoot and were reported as `DL-E-DATA-001` / `NOT_AVAILABLE`, never as passes. Report verified with matching fingerprints. |

A platform is only listed as supported after a real run on that platform has
been recorded. Building successfully is not a hardware compatibility claim.

### PRoot / container limitation

`/sys/class/power_supply`, `/sys/class/drm`, `/sys/class/net` and
`/proc/asound/cards` are not readable from this development container even
though the adapter opens them read-only. DeviceLab reports the read failure as
`DL-E-DATA-001` with the OS error text and marks the component `NOT_AVAILABLE`;
it does not infer a fault in the device. A native Linux boot (or the planned
rescue environment) is required to exercise those sensors.

## Requirements

- Rust stable with edition 2024 support.
- `gcc`/`cc` for the bundled SQLite build (`rusqlite` feature `bundled`).
- Linux: read access to procfs/sysfs. No root is required for the built-in
  read-only tests; SMART and some sensors would require elevation and are not
  implemented.
