# Status — 0.2.0

Legend: **Done** = implemented and covered by automated tests.
**Partial** = implemented with a documented limitation. **Not started** = no
code.

Verified on 2026-12-08 on aarch64 Ubuntu 26.04 (PRoot on Android), Rust 1.99.1,
Node 22.22.1, Chromium headless available.

## Engine

| Component | State | Notes |
|---|---|---|
| Rust workspace, lints, toolchain | Done | 18 members, edition 2024, `unsafe_code = forbid`, committed `Cargo.lock` |
| Domain types and status vocabulary | Done | six statuses, evidence, confidence |
| Error taxonomy `DL-E-*` | Done | 13 codes with cause, mitigation, severity, retryability |
| Hardware Abstraction Layer | Done | trait + models + deterministic simulator (4 profiles) |
| Diagnostic test framework | Done | planning, modes, platform filter, durations |
| Built-in tests | Done | 15 tests, including `cpu.frequency`, `memory.errors` and the bounded exclusive `thermal.load` |
| Orchestrator | Done | parallel waves, timeout, cancellation, thermal guard |
| Benchmark engine | Done | CPU single/multi integer+float, memory copy/read/write, optional storage write; median/spread; iteration counting and 1e12 Mops / 1e10 MFLOP plausibility guards |
| Scoring engine | Done | per-class weights, 59/79 critical caps, weakest-verdict component scores, coverage/confidence, provisional flag below 50% |
| Evidence chain | Done | SHA-256 linked, tamper detection |
| Intelligence rules | Done | 9 deterministic rules, AR/EN findings |
| Reporting engine | Done | JSON, HTML (RTL+QR), CSV, native PDF, Chromium PDF preference for shaped scripts, XLSX with five sheets |
| Report fingerprint | Done | canonical-JSON SHA-256, `verify` command |
| Localisation | Done | Fluent engine, 180 keys, 16 locales at 100% key coverage; EN/AR reviewed, 14 Draft pending native review |
| Evidence-grounded AI | Partial | closed evidence package, schema, allow-lists, one repair, deterministic fallback; no model weights bundled and no model calls in CI |
| SQLite database | Partial | 15 tables, v1→v2 migration, run/assessment/report/audit; `users`, `benchmark_records`, `reference_profiles` and `device_components` remain unpopulated by the engine |
| Security primitives | Done | safe join (lexical + canonical), sanitisation, redaction, audit chain |
| Plugin verification | Partial | manifests + Ed25519 + API version + entrypoint hash; no execution or sandbox |
| Update verification | Partial | signature-before-parse, channels, `minimum_from`, artifact SHA-256+length, fail-closed trust root; **no downloader, installer or pinned production key** |
| Linux adapter | Partial | real procfs/sysfs/DMI, cpufreq, EDAC, optional `smartctl --json`, bounded thermal; no VRAM, refresh rate or NVMe error-log decoding |
| Console | Done | eight JSON endpoints + embedded SPA, dark/light, RTL, 16-locale selector, loopback only; no authentication |
| CLI | Done | detect/run/report/verify/definitions/runs/plugins/bench/l10n/ai/update/serve |

## Not started

- Windows, macOS, Android and iOS adapters; any mobile app.
- Bootable USB environment.
- Desktop-native shell (Tauri/Slint); the shipped UI is the axum-served console.
- Installers (`.deb`, `.msi`, `.dmg`, APK, ISO), static musl build, container image.
- Release signing, pinned production update key, SBOM artifact.
- Plugin execution sandbox.
- Fuzzing targets.
- Reference benchmark database content and pre-purchase verification providers.

## Test evidence

- GitHub Actions on 2026-12-08: **CI, Security, AI and Docs all pass** on
  commit `89ae75d` (`cargo-deny` advisories/bans/licences/sources, `cargo-audit`
  with no vulnerability, Windows and macOS compile checks, docs link check).
  The secret-scan job is green but skipped its scan; see SECURITY_AUDIT F9.
- `cargo test --workspace`: **215 passed, 0 failed**, across 19 test binaries;
  doc-tests 0.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo fmt --all -- --check`: clean.
- Release build: `target/release/devicelab`, version `devicelab 0.2.0`,
  9,984,352 bytes, aarch64 PIE, stripped, dynamic `libc`/`libm`/`libgcc_s`.
  Local SHA-256 `66205275d93562adfae8a79e138fde77de9dac54419bddcd5267153b37c4a3f0`
  — an identifier for one local build, not a published checksum.
- Release-mode end-to-end: `run --simulate healthy-laptop` produced JSON, HTML,
  PDF (4 pages), XLSX and CSV plus a 118,784-byte database; `verify` returned
  `VERIFIED` with a matching fingerprint and a 14-record evidence chain.
- Update demo with a throwaway OpenSSL Ed25519 key: `verify` valid; `check`
  returned 10 (update available), 0 (up to date) and 11 (blocked by
  `minimum_from`); a matching artifact returned 0; a same-length tamper returned
  3 with a hash mismatch; a build without a pinned key returned 2.
- Console screenshots: ten real captures from a four-run database, generated
  with forced reduced motion; see [ui/UI_AUDIT.md](ui/UI_AUDIT.md).

The suite covers: error codes, status honesty, HAL simulator profiles, every
built-in test's PASS/WARNING/FAIL/NOT_AVAILABLE path, planning, orchestration,
timeout and cancellation, weights and both critical caps, weakest-verdict
component scoring, low-coverage provisional grading, chain tampering, rules,
fingerprint tampering, CSV/HTML escaping, PDF/XLSX production, SQLite migrations
and cascades, plugin signature tampering, path traversal, update signature and
artifact tampering, AI schema violations and fallback, i18n coverage, benchmark
guards, API path confinement and Linux fixture parsing (ARM MIDR names,
big.LITTLE clusters, cpufreq fixtures, EDAC sums, sentinel thermal values,
smartctl NVMe/ATA JSON).

## Recorded hardware runs

| Date | Environment | Mode | Result |
|---|---|---|---|
| 2026-12-07 | Linux aarch64, Termux/Ubuntu PRoot container | `detect` | CPU parsed as `aarch64` with the ARM MIDR name; memory 11.6 GB; storage enumerated. `power_supply`, `asound`, DRM and `net` were denied by PRoot (`os error 13`) and reported as `DL-E-DATA-001`, not as passes. |
| 2026-12-07 | same | `run --mode standard` + `verify` | 4 PASS, 8 NOT_AVAILABLE, 0 FAIL, coverage 33.3%, confidence 0.33. The overall 100.0 describes only the four executed tests and is labelled provisional. JSON/HTML/CSV sealed; verification returned `VERIFIED`. |
| 2026-12-07 | same, after Linux depth | `run --mode standard` | 5 PASS, 9 NOT_AVAILABLE, 1 NOT_TESTED, coverage 33.3%, confidence 0.32. `cpu.frequency` returned real per-core clocks (governor `walt`, driver `qcom-cpufreq-hw`, cores 3–7 policy-capped) and passed without treating the cap as a fault. `memory.errors` and `storage.health` stayed NOT_AVAILABLE because PRoot denies EDAC and `/sys/block`; both recorded the reason. |
| 2026-12-07 | same | `run --mode extended` | 6 PASS, 9 NOT_AVAILABLE, 0 NOT_TESTED, coverage 40.0%, confidence 0.38, wall time 7.4 s. `thermal.load` ran a 3 s load on 3 threads, peaked at 76.0 °C on `socd`, rose 0 °C within the window, and passed. A `bcl_warn` sensor returning −273 °C was ignored as an uncalibrated sentinel. |

This is one containerised device, not a validation study. No multi-device
validation matrix exists. SMART, EDAC and real block-device access remain
unverified on this host because PRoot denies them; the parsers are covered by
fixtures, which is not the same as hardware validation.

## Release criteria (not met yet)

The specification's acceptance criteria are not fully met. Open items include:

- validation on reference hardware beyond this one container;
- Windows/macOS/Android/iOS adapters and any mobile or bootable deliverable;
- a pinned production update key, signed releases and a published artifact;
- a secret-scan run that actually scans a commit range (the current job skips
  when `BASE == HEAD`); `cargo-deny` and `cargo-audit` are observed and pass;
- measured accuracy targets (identity, seeded-fault detection, false-FAIL rate);
- an independent security review;
- SBOM, fuzzing and reproducible-build verification.

These are stated as open, not as done.
