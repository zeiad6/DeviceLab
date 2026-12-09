# Status — 0.3.0

Verified on 2026-12-08 on aarch64 Ubuntu 26.04 (PRoot on Android), Rust 1.99.1,
Chromium headless available. Only Linux was run on hardware. Windows/macOS are
`IMPLEMENTED_NOT_VERIFIED`; Android/iOS/boot environment are `NOT_IMPLEMENTED`.
Verified starting `main` commit `9018fe8` on `origin/main`: `CI`, `Security`,
`Docs` and `AI` are green. The verified `feat/0.3-instrument-console` branch was
merged into `main`. Pushed `engineering/devicelab-complete-audit` pull request
#3 has observed `CI`, `Security`, `Docs`, `AI`, `SonarCloud`, Windows/macOS/
Linux, `Secret scan`, `Linux packages and SBOM`, advisory + licence checks;
`gh pr checks 3` returned `CHECKS_EXIT=0`. Earlier `main` runs on `89ae75d`
are historical `0.2.0`-era evidence, not evidence for `0.3.0`.

Legend: **Done** = implemented and covered by tests that ran here.
**Partial** = implemented with a documented limitation. **Not started** = no
code.

## Engine

| Component | State | Notes |
|---|---|---|
| Rust workspace, lints, toolchain | Done | 21 members, edition 2024, `unsafe_code = forbid`, committed `Cargo.lock`, version `0.3.0` |
| Domain types and status vocabulary | Done | six statuses, evidence, confidence |
| Error taxonomy `DL-E-*` | Done | 13 codes with cause, mitigation, severity, retryability |
| Hardware Abstraction Layer | Done | trait + models + deterministic simulator (4 profiles), shared `exec` and `json` HAL |
| Diagnostic test framework | Done | planning, modes, platform filter, durations |
| Built-in tests | Done | 16 tests, including `cpu.frequency`, `memory.errors`, the bounded exclusive `thermal.load` and the operator-entered `physical.inspection` |
| Orchestrator | Done | parallel waves, timeout, cancellation, thermal guard |
| Benchmark engine | Done | CPU single/multi integer+float, memory copy/read/write, optional storage write; median/spread; iteration counting and 1e12 Mops / 1e10 MFLOP plausibility guards |
| Scoring engine | Done | per-class weights, 59/79 critical caps, weakest-verdict component scores, coverage/confidence, provisional flag below 50% |
| Evidence chain | Done | SHA-256 linked, tamper detection |
| Intelligence rules | Done | 9 deterministic rules, AR/EN findings |
| Reporting engine | Done | JSON, HTML (RTL+QR), CSV, native PDF, Chromium PDF preference for shaped scripts, XLSX with five sheets |
| Report fingerprint | Done | canonical-JSON SHA-256, `verify` command |
| Report publisher signature | Partial | `sign-report` + `verify --publisher/--publisher-key/--issuer` implemented and exercised end to end with a real throwaway key (AUTHENTIC / UNSIGNED / REFUSED all observed); no publisher key pinned, so a build does not authenticate its own reports |
| Localisation | Done | Fluent engine, 180 keys, 16 locales at 100% key coverage; EN/AR reviewed, 14 Draft pending native review |
| Evidence-grounded AI | Partial | closed evidence package, schema validation, model-id repair, deterministic fallback; manifest pins two real GGUF files; no weights bundled |
| Model acquisition and serving | Done | `ai pull` resumes and verifies; `ai serve` supervises `llama-server` with health deadline and kill-on-drop; 3B licence gate |
| SQLite database | Partial | 15 tables, v1→v2 migration, run/assessment/report/audit; `users`, `benchmark_records`, `reference_profiles` and `device_components` remain unpopulated |
| Security primitives | Done | safe join, sanitisation, redaction, audit chain |
| Plugin verification | Partial | manifests + Ed25519 + API version + entrypoint hash + signed capability declarations (default-deny); no execution or sandbox |
| Update verification | Done | signature-before-parse, channels, `minimum_from`, artifact SHA-256+length, fail-closed trust root |
| Update download/install | Done | resumable hash-pinned download, guarded extraction, `versions/<version>/`, atomic `install.json`, rollback and history; no production key pinned |
| Linux adapter | Partial | real procfs/sysfs/DMI, cpufreq, EDAC, optional `smartctl --json`, bounded thermal; no VRAM, refresh rate or NVMe error-log decoding |
| Windows adapter | Implemented, not verified | fixed CIM/PowerShell probes through `exec`; 18 fixture tests; never run on Windows |
| macOS adapter | Implemented, not verified | system_profiler/sysctl/pmset/ioreg through `exec`; 15 fixture tests; never run on macOS |
| Console | Done | seven hash-routed views, eight JSON endpoints, topology map/drawer, themes, RTL, reduced motion, print; loopback only, no authentication |
| CLI | Done | detect/run/report/verify/definitions/runs/plugins/bench/l10n/ai/update/serve |
| Packaging | Done | `.tar.gz`, `.deb`, `.rpm`, CycloneDX SBOM, `SHA256SUMS`; contents inspected; two runs at `24f0538` byte-identical; rpm carries the same binary as the deb/tarball; AppImage skipped because the tool is absent; a rebuilt binary was not compared |
| Release signing | Done locally | `update sign` and a throwaway-key end-to-end run; production key `BLOCKED_WITH_REASON` |
| Security review | Partial | internal deep review in `docs/security/INDEPENDENT_SECURITY_REVIEW.md`; register `SEC-01`..`SEC-20`: 9 fixed and tested (`SEC-04`-`SEC-12`), 11 open each naming its external blocker (`SEC-01`-`SEC-03`, `SEC-13`-`SEC-20`); no independent audit or fuzzing |
| Update trust root | `BLOCKED_WITH_REASON` | `public_key` still `null`; owner procedure in `docs/security/UPDATE_TRUST_ROOT_PROCEDURE.md`; no run of any step, rotation untested |
| CI workflows | Partial | `CI`, `Docs`, `Security`, `AI`, `SonarCloud`, Windows/macOS/Linux, package + SBOM, advisories/deny/secret scan observed on pull request #3; `CHECKS_EXIT=0`; manual `release.yml` not run; production key absent; all 33 action references pinned by full commit SHA |

## Not started

- Android and iOS adapters and apps.
- Bootable USB environment.
- Desktop-native shell (Tauri/Slint); the shipped UI is the axum-served console.
- Windows/macOS/AppImage installers; static musl build; container image.
- Plugin execution sandbox.
- Fuzzing targets.
- Reference benchmark database content and pre-purchase verification providers.

## Test evidence

- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets --locked -- -D warnings`: clean.
- `cargo test --workspace --locked`: **375 passed, 0 failed** across
  22 test binaries and 43 result lines; 21 doc-test targets ran 0 tests. The 0.4 round added
  62 tests including the new print/accessibility report test. Earlier groups:
  15 plugin capability declarations, 14 publisher-signature
  envelope tests, 6 chart tests, 3 update/oversize/secret-hygiene tests,
  2 downloader transfer-cap tests, 2 benchmark honesty tests and 1 fan-profile
  simulator test. All 43 are listed by name in the audit report.
- Release build: `target/release/devicelab`, version `devicelab 0.3.0`,
  10,705,376 bytes, SHA-256 recorded in the run log — an identifier for one
  local build, not a published checksum. The earlier 10,639,840-byte build is
  superseded by the 0.4 changes; both are local identifiers only.
- Packages: see [PACKAGING.md](PACKAGING.md) for exact sizes and hashes
  (built at commit `24f0538`). Two consecutive runs produced byte-identical
  `.tar.gz`, `.deb`, `.rpm`, SBOM and `SHA256SUMS`; each run exited 0 and
  `sha256sum --check` passed.
- Release-mode end-to-end: `run --simulate healthy-laptop` produced JSON, HTML,
  PDF, XLSX and CSV plus a database; `verify` returned `VERIFIED`.
- Update demo with a throwaway key from `update keygen`: the seed file was
  created at mode `0600`, a second run on the same path exited 1 and left it
  intact, `sign` produced a signature the release binary verified, and
  `verify-artifact` matched the packaged 5,284,620-byte tarball byte-for-byte.
  Earlier `check` runs returned 10 (update available), 0 (up to date) and 11
  (blocked by `minimum_from`); a same-length tamper returned 3; a build without
  a pinned key returned 2. The key was deleted.
- AI: a real 1.0 GiB pull resumed from 84.6 MiB and matched its SHA-256;
  `llama-server` v8681 answered `/health`; `ai compose` returned `source:
  model` after one repaired rejection (five sections, real test ids) and the
  Arabic fallback also ran. Records are in
  [ai/AI_ARCHITECTURE.md](ai/AI_ARCHITECTURE.md).
- Console screenshots: twelve real captures from a persistent database, generated
  with forced reduced motion; see [ui/UI_AUDIT.md](ui/UI_AUDIT.md).
- Report sandbox: a stored HTML report containing
  `<script>document.title='pwned'</script>` was served with
  `Content-Security-Policy: sandbox; default-src 'none'; style-src
  'unsafe-inline'`; headless Chromium kept the document title and never set the
  DOM marker, while the console itself still rendered (`Inspection overview`
  present) under `script-src 'self'; style-src 'self'`. The packaged binary was
  checked the same way.
- Secret scan: `trufflehog git` 3.100.1 over the full history at `d8eb6dc`
  (21 commits) scanned 732 chunks / 2,060,711 bytes and found 0 verified and 0
  unverified secrets (exit 0); the PR-shaped invocation scanned 3 chunks /
  782 bytes. The workflow runs without `--only-verified`, because a fixture
  with a synthetic `ghp_...` token and `AKIA...` key reported
  `unverified_secrets: 1` and exit 183 by default while the verified-only run
  exited 0 and reported nothing. The
  upstream action's scheduled path was reproduced failing with `expected
  argument for flag '--since-commit'`, which is why the workflow now calls the
  pinned image directly.
- Loopback: the packaged binary refused `--bind 0.0.0.0:7792` with exit 2 and
  `the console binds to loopback only`, while `127.0.0.1` served the console and
  the sandboxed report header. `api_server::serve` refuses on its own, so the
  library, not only the CLI, enforces this.
- Release smoke on the packaged binary: `run --simulate healthy-laptop` wrote
  JSON/HTML/CSV and the database; `verify` returned `VERIFIED` with a matching
  fingerprint and a valid 14-record evidence chain.
- Workflow static check: `actionlint` 1.7.12 reports no errors for `ci.yml`,
  `security.yml`, `ai.yml`, `docs.yml` or `release.yml`.
- CI action pinning: all 33 `uses:` references resolve to full 40-hex commit
  SHAs (checkout v4.4.0, rust-cache v2.9.3, upload-artifact v4.6.2,
  download-artifact v4.3.0, setup-python v5.6.0, anchore v0.24.4); no moving
  tag remains. `dtolnay/rust-toolchain` pins a commit in master history with
  `toolchain: stable` because that input is mandatory, and Syft is pinned to
  v1.57.2. `.github/dependabot.yml` requests weekly grouped action updates.

The suite covers: error codes, status honesty, HAL simulator profiles, every
built-in test's PASS/WARNING/FAIL/NOT_AVAILABLE path, planning, orchestration,
timeout and cancellation, weights and both critical caps, weakest-verdict
component scoring, low-coverage provisional grading, chain tampering, rules,
fingerprint tampering, CSV/HTML escaping, PDF/XLSX production, SQLite migrations
and cascades, plugin signature tampering, path traversal, update signature and
artifact tampering, AI schema violations and fallback, i18n coverage, benchmark
guards, API path confinement, Linux fixture parsing, and Windows/macOS fixture
parsing.

## Recorded hardware runs

| Date | Environment | Mode | Result |
|---|---|---|---|
| 2026-12-07 | Linux aarch64, Termux/Ubuntu PRoot container | `detect` | CPU parsed as `aarch64` with the ARM MIDR name; memory 11.6 GB; storage enumerated. `power_supply`, `asound`, DRM and `net` were denied by PRoot (`os error 13`) and reported as `DL-E-DATA-001`, not as passes. |
| 2026-12-07 | same | `run --mode standard` + `verify` | 4 PASS, 8 NOT_AVAILABLE, 0 FAIL, coverage 33.3%, confidence 0.33. The overall 100.0 describes only the four executed tests and is labelled provisional. JSON/HTML/CSV sealed; verification returned `VERIFIED`. |
| 2026-12-07 | same, after Linux depth | `run --mode standard` | 5 PASS, 9 NOT_AVAILABLE, 1 NOT_TESTED, coverage 33.3%, confidence 0.32. `cpu.frequency` returned real per-core clocks and passed without treating a policy cap as a fault. `memory.errors` and `storage.health` stayed NOT_AVAILABLE because PRoot denies EDAC and `/sys/block`; both recorded the reason. |
| 2026-12-07 | same | `run --mode extended` | 6 PASS, 9 NOT_AVAILABLE, 0 NOT_TESTED, coverage 40.0%, confidence 0.38, wall time 7.4 s. `thermal.load` ran a 3 s load on 3 threads, peaked at 76.0 °C on `socd`, and passed. A `bcl_warn` sensor returning −273 °C was ignored as an uncalibrated sentinel. |

This is one containerised device, not a validation study. No multi-device
validation matrix exists. SMART, EDAC and real block-device access remain
unverified on this host because PRoot denies them; the parsers are covered by
fixtures, which is not hardware validation.

## Release criteria

Met for a Linux release: tests, lints, packages inspected, signed-update
mechanics exercised, docs traceable.

Open, and stated as open:

- a pinned production update key and a published, signed artifact;
- Windows/macOS hardware validation and installers;
- Android/iOS apps and a bootable image;
- measured accuracy targets (identity, seeded-fault detection, false-FAIL rate);
- an independent security review;
- fuzzing, and bit-reproducibility of a rebuilt Rust binary: packaging is
  reproducible for a fixed binary, but the binary itself was not rebuilt and
  compared.
