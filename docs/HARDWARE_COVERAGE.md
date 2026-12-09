# Hardware coverage

What DeviceLab actually reads, from which interface, on which platform, and what
the permission reality is on the one host where it has been run.

This file is the evidence companion to
[COMPATIBILITY.md](COMPATIBILITY.md). COMPATIBILITY says what is *supported*;
this file says what is *read, from where, and with what caveat*. The two are
meant to disagree in the honest direction: this file has more gaps.

**Host reality, verified 2026-12-08/09** on aarch64 Ubuntu 26.04 in a PRoot
container. Every `DENIED` below is an actual `Permission denied (os error 13)`
observed at runtime, not a prediction; every `ABSENT` is a real missing path.

| Path | State on the validation host |
|---|---|
| `/proc/cpuinfo`, `/proc/meminfo`, `/sys/kernel/osrelease` | **readable** |
| `/sys/class/thermal/thermal_zone*/temp` | **readable** (e.g. `51000` = 51.0 °C) |
| `/sys/devices/system/cpu/cpu0/cpufreq` | **readable** (per-core `scaling_cur_freq`) |
| `/sys/class/dmi/id/`, `/sys/firmware/dmi/tables/DMI` | **absent** — no SMBIOS on this kernel build, so per-slot memory is not decodable here |
| `/sys/block`, `/sys/class/drm`, `/sys/class/hwmon`, `/sys/devices/system/edac`, `/sys/class/power_supply`, `/proc/asound`, `/sys/class/net` | **denied** (PRoot sandbox, `os error 13`) |
| `smartctl` binary | present at `/usr/sbin/smartctl`, but `/dev/*` nodes are unreachable |

That is one container, not a validation matrix. A normal Linux install with root
or with the right group memberships will expose most of what is denied here —
which is exactly why `NOT_AVAILABLE` with a recorded reason is the only honest
verdict in this environment.

## Linux — field by field

| Field | Interface | Verification level | Caveat |
|---|---|---|---|
| Manufacturer, model, product, firmware | `/sys/devices/virtual/dmi/id/` with SMBIOS-table fallback | `IMPLEMENTED_AND_TESTED` for the parsing; `IMPLEMENTED_NOT_VERIFIED` on this host (DMI absent) | Serial number is not exposed by DMI on this host and is redacted on database write. |
| CPU architecture, brand, cores, threads | `/proc/cpuinfo` (incl. ARM MIDR part names) | `IMPLEMENTED_AND_TESTED` | `base_mhz` is `NOT_AVAILABLE` when the kernel does not publish it — never guessed. |
| Per-core frequency, governor, policy ceiling | `/sys/devices/system/cpu/cpu*/cpufreq/scaling_cur_freq` | `IMPLEMENTED_AND_TESTED` | A policy cap is reported as a cap, not as a fault (`cpu.frequency` passed with one). |
| Memory total | `/proc/meminfo` `MemTotal` | `IMPLEMENTED_AND_TESTED` | |
| Per-module memory (size, speed, configured clock, voltage, manufacturer, part number, bank locator, ECC) | SMBIOS Type 17 via `/sys/firmware/dmi/tables/` | `IMPLEMENTED_AND_TESTED` for the decoder (synthetic-table tests); `IMPLEMENTED_NOT_VERIFIED` on this host | When DMI is absent the module list is left empty and `modules_source` says so. **The pre-0.4 behaviour merged everything into one synthetic module; that was removed** because it invented a layout the device never reported. |
| Memory error counters (CE/UE) | `/sys/devices/system/edac/mc` | `IMPLEMENTED_NOT_VERIFIED` (denied here) | Absence is reported as `NOT_AVAILABLE`, never as "0 errors". |
| Storage enumeration (type, capacity) | `/sys/block/*`, `/sys/block/*/device/model`, `size`, `rotational` | `IMPLEMENTED_NOT_VERIFIED` (denied here) | SMART requires both the helper and a reachable device node; neither holds here. |
| NVMe health (spare, media errors, unsafe shutdowns, wear, critical-warning bits, data units, error-log entries) | `smartctl --json`, read-only, bounded | `IMPLEMENTED_AND_TESTED` for the parser; path `IMPLEMENTED_NOT_VERIFIED` | Vendor-specific attributes and full NVMe error-log decoding are not interpreted — stated, not implied. |
| GPU identity, VRAM | `/sys/class/drm/card*`, amdgpu `mem_info_*` | `IMPLEMENTED_NOT_VERIFIED` (denied here) | **VRAM and refresh rate remain partial on Linux**; they are `None`, not measured. |
| Display resolution, declared refresh range, preferred refresh, colour depth, physical size, panel year | DRM mode list + raw EDID | `IMPLEMENTED_AND_TESTED` for the parser (synthetic mode + 128-byte EDID); `IMPLEMENTED_NOT_VERIFIED` on this host | A declared refresh *range* is a capability statement, not a measurement of the active mode — the report says so. |
| Battery design/full-charge capacity, cycles, status, temperature | `/sys/class/power_supply/*` | `IMPLEMENTED_NOT_VERIFIED` (denied here) | No discharge test: health is computed from reported capacities only. |
| Thermal sensors | `/sys/class/thermal/thermal_zone*/type`,`temp` | `IMPLEMENTED_AND_TESTED` | Millidegree and whole-degree forms both handled; an uncalibrated sentinel (`−273 °C`) is ignored rather than reported as a reading. |
| Fan channels | `/sys/class/hwmon/hwmon*/fan*_input` | `IMPLEMENTED_AND_TESTED` for the parser; `IMPLEMENTED_NOT_VERIFIED` on this host (hwmon denied) | A low or zero RPM is **not** treated as a fan fault: a fan can be deliberately idle at low temperature. |
| Network interfaces, link speed, kind | `/sys/class/net/*` | `IMPLEMENTED_NOT_VERIFIED` (denied here) | MAC addresses are never collected by this adapter. |
| Audio devices | `/proc/asound/cards` | `IMPLEMENTED_NOT_VERIFIED` (denied here) | |
| Kernel / OS release | `/sys/kernel/osrelease`, `/etc/os-release` | `IMPLEMENTED_AND_TESTED` | |

### Explicitly not read on Linux

VRAM, HDR state, per-slot SPD beyond SMBIOS Type 17, NVMe vendor attributes and
full error-log decode, fan curves, camera, GNSS, cellular, ports, touch,
microphone loopback, and anything requiring privileged or vendor tooling. These
are recorded as gaps in [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md), not
silently omitted.

## Windows and macOS

| Area | State |
|---|---|
| Windows 10/11 hardware | `IMPLEMENTED_NOT_VERIFIED`. Providers parse documented CIM/PowerShell and reliability-counter output through the shared `exec`/`json` HAL; 18 fixture tests. **Never run on real Windows hardware.** |
| macOS (Intel and Apple Silicon separately) | `IMPLEMENTED_NOT_VERIFIED`. Providers parse `system_profiler`, `sysctl`, `pmset`, `ioreg`, `networksetup` and `ifconfig`; 15 fixture tests. **Never run on real macOS hardware.** |
| Fields added in 0.4 (per-module details, EDID panel details, NVMe health log) | Filled as explicit `None` on both adapters — those interfaces are not probed today, so nothing is claimed. |
| Battery capacity conversion (macOS) | mAh → mWh using the reported millivolts; if voltage is absent the adapter reports `NOT_AVAILABLE`. |
| HDR | `false` because it is **not probed**, not because it was measured absent. |

Windows and macOS compile checks in CI are compilation evidence only. They do
not make either platform supported.

## Android, iOS, boot environments

| Target | State |
|---|---|
| Android (native) | `NOT_IMPLEMENTED`. The Linux adapter under PRoot reports `Platform::Linux` and device class `Phone`; it uses no Android API. No native adapter, app or package exists. |
| iOS | `NOT_IMPLEMENTED`. No provider, app or package. |
| Bootable USB / external inspection | `NOT_IMPLEMENTED`. No Debian Live build, no kernel packaging, no Secure Boot handling, no ISO/USB. |

## Physical inspection

Not hardware coverage in the sense above: the checklist in
`crates/diagnostic-core/src/physical.rs` is **entered by a person**. It covers
enclosure, screen, keyboard, touchpad, ports, hinges, fasteners, liquid
indicators, cooling path, battery bay and cameras. Nothing there is detected by
software, and every value carries `source = "operator-entered"`.

## Measurement validity

- Thresholds (80% battery health, 85/95 °C thermal, grade bands) are engineering
  defaults. **No reference-hardware study has been performed.**
- No repeatability study, no false-positive/false-negative measurement, and no
  accuracy targets met (99% identity, 95% seeded-fault detection, <1% false
  FAIL are untested).
- Confidence values are assigned per test, not statistically derived.
- CPU frequency is a point-in-time policy sample and does not prove sustained
  throttling.

This file is updated whenever a read path changes. When a new interface is added
to an adapter, the row for it is added here with its real permission behaviour —
and where that behaviour cannot be observed on this host, the row says
`IMPLEMENTED_NOT_VERIFIED` rather than `READABLE`.