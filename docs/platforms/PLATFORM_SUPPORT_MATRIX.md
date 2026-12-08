# Platform support matrix

Only what was built and exercised is marked supported. Everything else is a
statement about source code or CI configuration, not a claim that the product
runs there. This matrix describes 0.3.0.

## Build and run

| Platform | Built here | Tests run here | Real hardware run | Adapter | Honest status |
|---|---|---|---|---|---|
| Linux aarch64 (Ubuntu 26.04, PRoot on Android) | Yes, debug + release | Yes, full workspace | Yes, one containerised device | `adapters/linux` | **Supported, partial data.** PRoot denied `power_supply`, alsa, DRM, `/sys/block`, EDAC and device nodes; those tests reported `NOT_AVAILABLE` with reasons |
| Linux aarch64 (non-containerised) | Same binary | Same suite | **No** | `adapters/linux` | Not validated. Expected to expose more interfaces, but unproven |
| Linux x86_64 | **No** locally | No | No | `adapters/linux` | Source is portable; the CI workflow builds and packages this target on `ubuntu-24.04`, but that run is `IMPLEMENTED_NOT_VERIFIED` here |
| Windows 10/11 x86_64 | No | Fixture tests (18) | **No** | `adapters/windows` | `IMPLEMENTED_NOT_VERIFIED`: fixed CIM/PowerShell probes, fixture-tested parsers. No installer |
| macOS aarch64/x86_64 | No | Fixture tests (15) | **No** | `adapters/macos` | `IMPLEMENTED_NOT_VERIFIED`: system_profiler/sysctl/pmset/ioreg parsers. No installer |
| Android (Termux/PRoot) | Via Linux build | Same suite | Yes, same container | `adapters/linux` | Runs, but reports `Platform::Linux` and class `Phone`; no Android APIs, frequent sandbox denials |
| Android native app | No | No | No | none | **Not implemented** |
| iOS | No | No | No | none | **Not implemented** |
| Boot environment (USB) | No | No | No | none | **Not implemented.** `Platform::BootEnvironment` is a vocabulary value only |

## What "built" means

- Debug: `cargo build -p devicelab-cli --bin devicelab`.
- Release: `cargo build --release --locked -p devicelab-cli --bin devicelab`.
- The binary dynamically links the host libc; no static musl build was produced.
- Linux packages (`.tar.gz`, `.deb`, `.rpm`, SBOM) were built and inspected;
  no Windows, macOS, AppImage or Android package was produced.

## Feature availability by platform

| Feature | Linux | Windows | macOS | Android | iOS |
|---|---|---|---|---|---|
| Inventory (CPU/RAM/storage) | procfs/sysfs/DMI | CIM/PowerShell | system_profiler/sysctl | via Linux adapter only | no |
| CPU frequency | cpufreq | CIM | sysctl | partially, if exposed | no |
| ECC counters | EDAC only | `NOT_AVAILABLE` | `NOT_AVAILABLE` | usually absent | no |
| Memory errors | EDAC | `NOT_AVAILABLE` (documented) | `NOT_AVAILABLE` | usually absent | no |
| Thermal | hwmon + bounded load | CIM thermal zone | `pmset` / `ioreg` | if hwmon visible | no |
| Thermal load test | yes | `NOT_AVAILABLE` | `NOT_AVAILABLE` | if hwmon visible | no |
| SMART | `smartctl --json`, needs device node | `NOT_AVAILABLE` | `NOT_AVAILABLE` | blocked in PRoot | no |
| Battery health | `power_supply` counters | CIM design/full charge | IOKit capacities at reported mV | blocked in PRoot | no |
| GPU/display health | identification only | identification only | identification only | identification only | no |
| HDR | unknown | always false | always false | unknown | no |
| Reports (JSON/HTML/CSV/PDF/XLSX) | yes | code portable, untested on hardware | untested on hardware | yes | untested |
| Console | yes, loopback | code portable, untested | untested | yes | untested |
| Benchmarks | yes | code portable, untested | untested | yes, noisy under PRoot | untested |

"Untested on hardware" means the adapter's parser is exercised by fixtures, but
no real Windows or macOS machine has produced the report. That is not support.

## Data honesty by platform

- A missing file, denied permission or absent driver yields `NOT_AVAILABLE`
  with the underlying error, never `PASS`.
- A sensor the adapter does not implement is `NOT_AVAILABLE` with a note, never
  zero. Windows reports memory errors as unsupported; macOS reports thermal
  load, frequency and ECC as unsupported; HDR is false on both because it is not
  probed.
- A test the mode did not schedule is `NOT_TESTED`, not `PASS`.
- A simulator run is `simulation: true` in JSON and carries a banner in HTML.
- Coverage is separate from health, so a platform with two readable interfaces
  cannot show a reassuring 100.

## Verification commands

```bash
devicelab detect
cargo test --workspace --locked
devicelab run --mode standard --out ./reports --format json --format pdf
devicelab verify ./reports/<id>.json
```

## Roadmap, not support

- Running the Windows and macOS providers on real hardware, then a signed
  installer for each.
- An Android adapter using `dumpsys`/`/sys` with the platform reported as
  `Android`, and an APK.
- A bootable Debian Live image.
- A desktop-native shell (Tauri/Slint); the current console is served by axum.

Each requires an OS, toolchain and hardware this host does not provide. They
stay on the roadmap until they can be built and run, not merely compiled.
