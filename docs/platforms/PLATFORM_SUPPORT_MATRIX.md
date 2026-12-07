# Platform support matrix

Only what was built and exercised on this host is marked supported. Everything
else is a statement about source code or CI configuration, not a claim that the
product runs there.

## Build and run

| Platform | Built | Tests run | Real hardware run | Adapter | Honest status |
|---|---|---|---|---|---|
| Linux aarch64 (Ubuntu 26.04, PRoot on Android) | Yes, debug + release | Yes, 214 tests | Yes, one containerised device | `adapters/linux` | **Supported, partial data.** PRoot denied `power_supply`, alsa, DRM, `/sys/block`, EDAC and device nodes; those tests reported `NOT_AVAILABLE` with reasons |
| Linux aarch64 (non-containerised) | Same binary | Same suite | **No** | `adapters/linux` | Not validated. Expected to expose more interfaces, but this is unproven |
| Linux x86_64 | No | No | No | `adapters/linux` | Source is portable; `cargo check` for this target was not run here |
| Windows 10/11 x86_64 | No | No | No | none | **Not supported.** Enum value and report vocabulary exist; no adapter |
| macOS aarch64/x86_64 | No | No | No | none | **Not supported.** No adapter |
| Android (Termux/PRoot) | Via Linux build | Same suite | Yes, same container | `adapters/linux` | Runs, but reports `Platform::Linux` and device class `Phone`; it does not use Android APIs, and sandbox denials are frequent |
| Android native app | No | No | No | none | **Not started** |
| iOS | No | No | No | none | **Not started** |
| Boot environment (USB) | No | No | No | none | **Not started.** `Platform::BootEnvironment` exists as a vocabulary value only |

## What “built” means

- Debug build: `cargo build -p devicelab-cli --bin devicelab`.
- Release build: `cargo build --release --locked -p devicelab-cli --bin devicelab`.
- The binary dynamically links the host libc; no static musl build was
  produced.
- No installer, package, container image or boot image was produced.

## Feature availability by platform

| Feature | Linux | Windows | macOS | Android | iOS |
|---|---|---|---|---|---|
| Inventory (CPU/RAM/storage) | procfs/sysfs/DMI | no | no | via Linux adapter only | no |
| CPU frequency | cpufreq | no | no | partially, if exposed | no |
| ECC counters | EDAC only | no | no | usually absent | no |
| Thermal load test | hwmon + bounded load | no | no | if hwmon visible | no |
| SMART | `smartctl --json`, needs device node | no | no | blocked in PRoot | no |
| Battery health | `power_supply` counters | no | no | blocked in PRoot | no |
| GPU/display health | identification only | no | no | identification only | no |
| Reports (JSON/HTML/CSV/PDF/XLSX) | yes | code is portable, untested | untested | yes | untested |
| Console | yes, loopback | code is portable, untested | untested | yes | untested |
| Benchmarks | yes | code is portable, untested | untested | yes, noisy under PRoot | untested |

“Untested” for report and console code means the code has no platform-specific
branch, but no Windows or macOS run has been observed. That is not the same as
supported.

## Data honesty by platform

The engine's status vocabulary is the mechanism that keeps this matrix honest:

- A missing file, denied permission or absent driver yields `NOT_AVAILABLE`
  with the underlying error, never `PASS`.
- A test that the mode did not schedule yields `NOT_TESTED`, not `PASS`.
- A simulator run is marked `simulation: true` in JSON and with a banner in
  HTML; it is never presented as hardware evidence.
- Coverage is reported separately from health, so a platform with two readable
  interfaces cannot show a reassuring 100.

## Verification commands

```bash
# What this binary thinks it is
devicelab detect

# Full suite on the host
cargo test --workspace

# Report a run and verify it
devicelab run --mode standard --out ./reports --format json --format pdf
devicelab verify ./reports/<id>.json
```

## Roadmap, not support

The following are planned and explicitly **not** shipped:

- Windows adapter (WMI/CIM, SetupAPI, NVMe/ATA via `DeviceIoControl`).
- macOS adapter (`system_profiler`, IOKit, `smartctl`).
- Android adapter using `dumpsys`/`/sys` with the platform reported as
  `Android`, and an APK.
- iOS adapter and app.
- Bootable Debian Live image with DeviceLab preinstalled.
- Desktop-native shell (Tauri/Slint); the current console is served by axum.

Each requires an OS, toolchain and hardware that this host does not provide.
They stay on the roadmap until they can be built and run, not merely compiled.
