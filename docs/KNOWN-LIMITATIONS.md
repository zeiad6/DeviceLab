# Known limitations

This file is part of the deliverable, not an afterthought. Every item is a
known gap in `0.2.0`.

## Scope of this release

1. **Linux only, and only through the interfaces listed in
   [COMPATIBILITY.md](COMPATIBILITY.md).** No Windows, macOS, iOS or native
   Android adapter exists. `Platform::Windows`, `MacOs`, `Ios` and
   `BootEnvironment` are vocabulary values, not support.
2. **The console is a local HTML dashboard served by axum, not a desktop app.**
   Tauri/Slint was considered and deferred; the UI is one inline HTML file and
   requires a browser.
3. **No bootable USB image.** No Debian Live build, no kernel packaging, no
   Secure Boot handling.
4. **No mobile apps** and no Host Inspector.
5. **No installers or packaged artifacts.** Only an uncompressed release binary
   was built. No `.deb`, `.rpm`, AppImage, Flatpak, Snap, `.msi`, `.dmg`, APK,
   ISO or container image.
6. **No binary release has been published or signed.** The source repository is
   public, but there is no GitHub Release, no release key and no pinned
   production update key.

## Diagnostics

7. **Extended mode adds one test, not a deeper suite.** `thermal.load` is the
   only Extended-only test. There is still no extended memory, storage, GPU or
   sustained stress pass.
8. **Benchmarks are microbenchmarks, not validated scores.** The engine measures
   single/multi-thread integer and float throughput, memory copy/read/write and
   an optional storage write. It reports median and spread but has no reference
   database, no cross-machine calibration and no thermal normalisation. A single
   run is not a measurement; compare repeated runs only on the same machine and
   configuration.
9. **The storage benchmark writes and deletes one scratch file.**
   It is off unless `--storage-dir` is passed, and it does not test sustained
   throughput, IOPS at depth, latency percentiles or NVMe health.
10. **No sustained stress test.** One bounded smoke test exists: 3 s of CPU load
    on at most four threads, stopped early at 92 °C. There is no multi-minute
    soak, no memory stress and no disk stress.
11. **SMART depends on an external helper and a readable device node.**
    `storage.health` calls `smartctl --json` (read-only, 1.5 s bound) when the
    binary exists and `/dev/<disk>` is accessible. In the PRoot-based Android
    environment used for validation, the device node is denied, so SMART stays
    `NOT_AVAILABLE` with the underlying reason recorded. Windows/macOS SMART
    requires their own adapters.
12. **No battery discharge test.** Health is computed from reported capacities
    only; a worn battery can still report optimistic counters.
13. **Thermal response is a smoke test, not a curve.** `thermal.load` samples for
    at most four seconds; it cannot detect slow heatsink saturation, fan faults
    that appear after minutes, or throttling over a long session. Fan RPM and
    per-core sensors are not read.
14. **Display tests are identification only.** No pixel, uniformity, flicker,
    touch or burn-in tests.
15. **No camera, sensor, GNSS, cellular or port loopback tests.**
16. **No physical inspection module.**
17. **No pre-purchase identity/tamper comparison.** Identity is collected, but no
    manufacturer database or reference profile comparison exists.
18. **No reference benchmark database content.** Tables exist; data does not.
19. **GPU/display fields are partial on Linux.** VRAM, refresh rate and HDR are
    unknown.
20. **RAM module details are merged.** `/proc/meminfo` gives a total, not
    per-slot modules; the adapter reports one synthetic module.

## Reports

21. **PDF and XLSX are real but shaped-script PDF depends on Chromium.** The
    native `printpdf` path is English-oriented; Arabic and other shaped scripts
    are correct only through headless Chromium. If Chromium or an
    Arabic-capable font is absent, the writer falls back and records the reason
    instead of silently claiming shaped output.
22. **No charts in reports.** Tables and KPIs only.
23. **QR code encodes a local verification URI**, not a cloud lookup. No online
    verification service exists.
24. **Fingerprint is integrity, not authenticity.** Anyone who rewrites the whole
    report can recompute it. Publisher signing is not implemented.
25. **Report language** is bilingual Arabic/English in HTML; CSV headers are
    English-only and JSON keeps Arabic/English text fields. PDF language
    coverage depends on the chosen path and installed fonts.
26. **XLSX has no formulas, pivot tables or styling beyond headers and widths.**
    It is a data workbook, not an interactive analysis template.

## Console

27. **No authentication and loopback only.** The console is read-only, but any
    local process can read it while it runs. It must not be exposed on a LAN.
    The loopback check lives in the CLI `serve` guard, not in
    `api_server::serve`.
28. **CSP allows `'unsafe-inline'`.** The UI is one inline HTML file; a nonce or
    external bundle would remove the exemption.
29. **Report files are served inline from the same origin.** A hand-crafted HTML
    file placed in the reports directory could run inline script under the CSP.
    The directory is operator-controlled; serving as `attachment` or from a
    separate origin would remove the risk.
30. **One viewport was verified.** Captures are 1440×940. The 1080 px and 860 px
    breakpoints were not captured, and no mobile browser was tested.
31. **No screen-reader session, automated axe/Lighthouse run or user study.**
    Contrast was computed from tokens; ARIA was reviewed by hand.
32. **The console is a 910-line inline HTML file.** This keeps the binary
    self-contained at the cost of file-level modularity and a bundler step.

## Localisation

33. **All 16 locales have full key coverage, but only English and Arabic are
    reviewed.** The other 14 carry 180/180 keys with `Draft` status: translated,
    not signed off by a native speaker. `devicelab l10n check` reports coverage
    and the Language view shows the draft tag, so completeness is never
    presented as review.
34. **Locale negotiation covers `zh-Hant` → `zh-TW` only.** No general fallback
    chain beyond base-language resolution is implemented.
35. **Fluent messages take no arguments.** This avoided placeholder/RTL bugs but
    limits grammatical number and gender handling.

## Persistence

36. **The database is not encrypted.** It relies on OS file permissions.
    SQLCipher or an encrypted container is not integrated.
37. **`users`, `benchmark_records`, `reference_profiles` and
    `device_components` are created but not populated** by the current engine.
    `bench` writes JSON, not database rows.
38. **One migration only.** Schema v1 → v2 is implemented and tested; no v3
    exists.
39. **Anonymous comparison data separation is schema-level only.** No export or
    anonymisation pipeline exists.

## Security and updates

40. **Plugins are verified but not executed.** No IPC process boundary, no
    sandbox. The CLI only checks a manifest, API version, entrypoint hash and
    Ed25519 signature.
41. **The update trust root has no pinned key.** `trust.json` contains
    `public_key: null`, so the official channel fails closed with exit 2. A
    production key must be generated offline and pinned by the owner before any
    update can verify.
42. **No downloader or installer.** `update` verifies and selects; it does not
    fetch, stage, install or roll back. No signed expiry or monotonic counter
    exists, so an old signed manifest can hide a newer release (but cannot force
    a downgrade).
43. **No SBOM artifact, no fuzzing targets, no independent security audit.** The
    security document is an internal source review, not a pen test.
44. **One unmaintained dependency is accepted.** `chrono` is unmaintained as a
    whole (RUSTSEC-2026-0543), has no maintained release and no known
    vulnerability. It stays in 0.2.0 because replacing it changes the serialized
    timestamp format; the advisory is the single explicit entry in `deny.toml`
    `ignore`, and migration to `jiff`/`time` is tracked in `SECURITY_AUDIT.md`
    (F13). `cargo-audit` and `cargo-deny` themselves now run in CI, so the rest
    of the tree is checked there.
45. **Serial redaction happens when writing the database**, not when the Linux
    adapter reads DMI. A caller that prints `SystemInfo` directly can expose the
    raw serial; the CLI does not.
46. **Evidence and audit chains detect silent edits, not a full rewrite.** An
    attacker with write access can recompute a consistent chain.
47. **The optional AI path can send the evidence package to any configured
    endpoint.** The default is localhost; `--no-model` avoids all egress. There
    is no endpoint allow-list, and a malicious model can still return poor prose
    (the validator only prevents invented facts, ids, percentages and verdicts).
48. **No model weights are bundled.** Operators supply their own; model licences
    are their responsibility.

## Measurement validity

49. **Thresholds are uncalibrated.** 80% battery health, 85/95 °C thermal and the
    grade bands are engineering defaults. No reference-hardware study has been
    performed.
50. **No repeatability study.** The simulator is deterministic; real hardware
    repeatability has not been measured.
51. **No false-positive/false-negative measurement.** The specification targets
    (99% identity accuracy, 95% seeded-fault detection, <1% false FAIL) have not
    been measured.
52. **Confidence values are assigned per test, not statistically derived.**
53. **CPU frequency is a point-in-time policy sample.** It records current
    clocks, governor, driver and any policy cap; it does not prove sustained
    throttling.
54. **ECC counters exist only where EDAC does.** Absence is reported as
    `NOT_AVAILABLE`, never as "0 errors".
55. **SMART field coverage is partial.** NVMe wear/media errors and ATA
    attributes 5/9/194 are mapped; vendor-specific attributes and NVMe error-log
    entries are not interpreted.

## Performance

56. **No performance budget test in CI.** Startup time, memory footprint and
    report generation time are not asserted.
57. **Parallelism is bounded but untuned** for low-power devices.
58. **Reproducible builds are not verified.** Two clean builds were not compared;
    the binary hash is an identifier, not a reproducibility proof. The toolchain
    file pins the channel, not a dated version.

## Platform claims

59. **The Linux adapter under Termux/PRoot reports `Platform::Linux` and class
    `Phone`.** It does not use Android APIs, and sandbox denials are frequent.
60. **No x86_64 build was produced on this host.** The source is portable and CI
    builds both Linux architectures, but only aarch64 was exercised here.
61. **Windows/macOS report and console code is portable but untested there.**
    "Compiles" is not "supported".

## Project process

62. **CI runs on GitHub, but the secret scan is not yet meaningful.** On
    2026-12-08, CI, Security, AI and Docs passed on commit `89ae75d`.
    TruffleHog still logs `BASE == HEAD` and scans nothing, so a green
    secret-scan job does not yet prove a scan happened (SECURITY_AUDIT F9).
63. **No third-party review, no user testing, no field deployment.**
64. **The release workflow builds unsigned artifacts only.** Attaching them to a
    release is a separate human decision.
