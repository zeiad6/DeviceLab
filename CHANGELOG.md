# Changelog

All notable changes to DeviceLab. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

The source is published at https://github.com/zeiad6/DeviceLab. No binary release
has been created or signed; versions below describe repository states.

## [Unreleased]

### Added

- Audit records for baseline verification, complete tracked-file inventory,
  defect tracking, security threat modeling, security review and remediation.
- `docs/security/THREAT_MODEL.md`, `docs/security/SECURITY_REVIEW.md`, and
  `docs/security/REMEDIATION_TRACKER.md`.
- `docs/audit/BASELINE.md`, `docs/audit/REPOSITORY_INVENTORY.md`, and
  `docs/audit/DEFECT_REGISTER.md`.

### Changed

- Update `serde`, `serde_core`, and `serde_derive` in `Cargo.lock` from
  yanked `1.0.229` to `1.0.230`; no API/dependency addition.
- `CI`: use locked test/clippy commands, add `cargo doc --workspace --no-deps
  --locked`, and deny rustdoc warnings.
- Correct stale console wording and pushed/unpushed status in living docs.
- Reconcile verified pull request checks, platform compile checks, update
  download/install implementation, current 0.3.0 baseline, and release blockers
  in living documentation.
- Resolve the git/release state contradiction with
  `docs/audit/GIT_BRANCH_AND_RELEASE_AUDIT.md`: `feat/0.3-instrument-console`
  is merged (PR #1), PR #3 is the open audit branch, no tags, no releases.

### Added (0.4 round, unreleased)

- **Report publisher signature envelope** (`crates/reporting-engine/src/publisher.rs`):
  Ed25519 over a canonical `issuer`/`report_hash`/`schema_version` claim, with
  fail-closed verification that distinguishes `Unsigned`, `WrongKey`,
  `KeyIdMismatch`, `SchemaMismatch`, `IssuerMismatch`, `MalformedSignature` and
  `UnsupportedSignatureVersion`. No publisher key is pinned, so this is
  engine-tested only. No private key material is committed.
- **Charts from measured series only** (`crates/reporting-engine/src/charts.rs`):
  at least two real samples of the same named quantity, no interpolation,
  `NO_SERIES_MARKER` when no series exists, values keep round-trip precision.
- **Signed plugin capability declarations, default-deny** (`crates/plugin-api`):
  `filesystem.read:<relative-path>`, `network`, `process`, `measurement.read`;
  strict parsing; omitted from signed bytes when empty so pre-0.4 manifests
  still verify; `CapabilityPolicy` grants nothing by default. Plugin execution
  and a sandbox remain `NOT_IMPLEMENTED` (see
  `docs/security/PLUGIN_SANDBOX_DESIGN.md`; `wasmtime`/`wasmer`/`extism`/
  native isolation were costed and deferred).
- Update manifests and trust roots are now size-bounded before deserialisation
  (`MAX_MANIFEST_BYTES`, `MAX_TRUST_BYTES`), and the downloader refuses a
  response that declares more bytes than the pinned length before writing a
  body byte.
- **CLI publisher signing**: `devicelab sign-report` writes the envelope beside
  the report and refuses a report whose fingerprint does not match;
  `devicelab verify --publisher --publisher-key --issuer` checks authenticity in
  addition to integrity and prints `UNSIGNED` (not authentic) when no envelope is
  supplied. Keys are accepted as hex or as `@path`; `canonical_report_bytes()` is
  the single source of the signed bytes, so signer and verifier cannot disagree
  about them. No publisher key is pinned, so a build does not authenticate its
  own reports.
- Linux depth: per-slot SMBIOS Type 17 decoding (locator, bank, part number,
  manufacturer, configured clock, voltage, ECC), NVMe error-log/available
  spare/critical-warning/data-units fields, DRM refresh range and EDID panel
  details, and hwmon `fan*_input` readings with a conservative `fans()` default.
- Windows and macOS adapters fill the new fields as explicit `None` — those
  interfaces are not probed today, so nothing is claimed.

- **Physical inspection checklist** (`crates/diagnostic-core/src/physical.rs`,
  `physical.inspection` built-in test, `devicelab run --inspection <file>`):
  11 closed areas and 7 findings, strict parsing that refuses unknown/duplicate
  areas and unknown findings, every measurement sourced `operator-entered`,
  `NOT_AVAILABLE` when no checklist is supplied, zero-coverage on an empty
  checklist, and verdict mappings (`liquid_evidence`/`missing` fail, `damaged`
  warns, `intact`/`minor_wear` pass, `uncertain` inconclusive). The test has no
  hardware access and cannot auto-detect anything.

### Added (0.4 reporting and print)

- The HTML report now has a real printable edition: `@media print` and `@page`
  margins, `thead { display: table-header-group; }`, `break-inside:avoid` /
  `page-break-inside:avoid`, a `prefers-reduced-motion` rule, table `<caption>`
  elements and bidi-isolated identifiers (`<bdi>` + `unicode-bidi:isolate`).
  A new test, `the_html_report_is_printable_motion_safe_and_semantic`, pins these
  properties. A release-binary run produced HTML with 3 captions and 4 bdi
  identifiers and a valid 6-page PDF; no visual print review is claimed.

### Fixed (0.4 round)

- A benchmark budget that expired before the first chunk could publish a zero
  throughput or abort the suite; both measurement paths now guarantee at least
  one iteration per worker, and an empty sample set is refused instead of
  becoming a `0.0` metric.
- Chart display rounded measured samples to one decimal, silently turning
  78.25 into 78.2; sample values now keep their round-trip precision.
- Publisher claim bytes are serialised canonically (sorted keys) so a valid
  signature cannot fail for a formatting reason; the tamper test now covers
  both the hash-binding refusal and the cryptographic refusal.
### Withdrawn (0.4 confinement)

`open_checked` / `create_new_checked` were added to `crates/security` to close the
check-then-use window with `O_NOFOLLOW`, using only `std`. They were **withdrawn
before release** for two reasons recorded here rather than hidden: no production
path called them, so they were untested scaffolding with a security-shaped API;
and their symlink test passed in the PRoot development environment while the
same commit failed it three times on a real Linux CI runner, which means the
control could not be verified where it would run. `SEC-13` stays open and
`docs/security/INDEPENDENT_SECURITY_REVIEW.md` records why. The extraction-path
symlink refusal (`SEC-04`) remains, because it is exercised end to end.

### Added (0.4 hardware coverage)

- `docs/HARDWARE_COVERAGE.md` — the field-by-field matrix the compatibility
  document was missing: every Linux field, the interface it is read from, its
  verification level, and the caveat that keeps the number honest (a declared
  EDID refresh range is a capability statement, not a measurement; a 0 RPM fan
  is not a fault; VRAM, HDR and NVMe vendor attributes are not read at all). The
  permission reality is recorded from the actual host: DMI absent, and
  `/sys/block`, DRM, hwmon, EDAC, power_supply, asound and net denied with
  `os error 13`, against `/proc/cpuinfo`, `/proc/meminfo`, thermal and cpufreq
  readable. Windows and macOS rows state that the fields added in 0.4 are
  explicit `None` there, and the Android/iOS/boot rows stay `NOT_IMPLEMENTED`.

### Added (0.4 traceability)

- `docs/REQUIREMENTS_TRACEABILITY.md` extended with rows `R21`-`R30` covering
  report publisher signing, measured-series charts, plugin capability
  declarations, the physical inspection checklist, bounded inputs, benchmark
  honesty, extraction destination confinement, the security documentation set,
  the git/release audit and the dependency position. Rows `N3`-`N6` updated to
  the current state (capabilities now exist but execution does not; the security
  review is internal with 9 fixed and 11 open findings; the trust-root procedure
  is written but unexercised). Two verdicts are now stated separately:
  the existing product verdict `APPROVED WITH DOCUMENTED LIMITATIONS` and the PR
  verdict `READY FOR REVIEW`.

### Added (0.4 documentation)

- `docs/security/INDEPENDENT_SECURITY_REVIEW.md` — internal deep review with a
  numbered finding register (`SEC-01`..`SEC-20`), each finding mapped to a file,
  a severity, a status and the external resource an open one needs. Explicitly
  not a penetration test, third-party audit or certification.
- `docs/security/UPDATE_TRUST_ROOT_PROCEDURE.md` — the owner procedure for
  offline Ed25519 generation, pinning the public half in `trust.json`, offline
  backup, `RELEASE_SIGNING_KEY` as a protected secret, rotation/revocation, and
  the pre-release checklist. No step of it has been run and no key was created.
- `docs/THIRD_PARTY_LICENSE_REVIEW.md` — 31 direct dependencies and 324 total
  lockfile packages inventoried with declared licences, the `ring`/OpenSSL-derived
  and brand-font items flagged for a human, and the explicit statement that this
  is not legal advice.
- `docs/UPDATE_SYSTEM.md` now documents the destination-symlink refusal and
  corrects the entry ceiling from the wrong 4,096 to the actual 10,000
  (`MAX_ENTRIES`), which never matched the code.

- **Archive extraction followed a pre-existing symlink.** An attacker with
  write access to `versions/` could place a symlink and have the updater write
  through it, outside the install root. The archive itself has never been able
  to carry links (each entry is refused), but the destination was not checked.
  Every destination component that already exists on disk is now inspected and
  the whole archive is refused when one is a symlink. Reproduced by a test that
  seeds a symlink, extracts a same-named file and asserts the link target is
  untouched; the fix keeps all 35 update-engine tests passing.

- **A loopback port reservation was a time-of-check/time-of-use race.**
  `free_port()` returned a number and released the socket immediately, so
  another process could claim the port before `llama-server` bound it; on CI
  that surfaced as `a_reserved_port_is_usable` failing with "port was not
  actually free". The reservation now holds the listener until the child has
  been handed the port, and the test asserts the port stays reserved while held
  and is released afterwards. Verified over 12 consecutive runs.
- `CI` package verification no longer uses `grep -q` in `pipefail` producer
  pipelines; full output is read while matching output is sent to `/dev/null`.
  This avoids `SIGPIPE` from `dpkg-deb`, `rpm`, and `tar`.

### Fixed

- Put `#[must_use]` on `parse_asound_cards`, not inside its rustdoc; `cargo
  doc` is now clean.
- Console rendering: prevent duplicate renders/requests; restore focus, search
  value/caret and keyboard state; reject stale async responses; make skip link,
  retry, languages, boot recovery, locale rendering, Arabic query matching,
  duration labels, About labels, and actual-vs-estimated wording correct.
- Console accessibility: real table + result-button semantics; `dl`; `scope`;
  captions; `<bdi>`; safe class tokens; `inert` + restored modal focus;
  reduced-motion scrolling; print; localized labels; contrast-safe tokens.
- API: reject invalid `Host`; require valid `Origin` when present; restrict to
  loopback + bound-address hosts; restrict `Origin` to server origins.
- CSV: neutralise leading spreadsheet formula triggers (`=`, `+`, `-`, `@`,
  tab, CR, whitespace variants) while preserving ordinary numeric negatives.
- Brand/UI screenshot capture routes corrected; Benchmarks + Diagnostic captures
  added; screenshots regenerated; `UI_AUDIT` rewritten from verified checks.

## [0.3.0] — 2026-12-08

### Added

- **Local AI runtime** (`crates/ai-engine`, `crates/downloader`): manifest
  schema 2 with two real pinned GGUF files (size + SHA-256), `ai pull` with
  `.part` resume and full-file hash, a licence gate for the non-Apache 3B
  model, and `ai serve` supervising `llama-server` on loopback with a health
  deadline, a log tail on failure, and kill-on-drop.
- **Portable updater** (`crates/update-engine`): `update keygen`, `update
  download|install|rollback|history` and `update sign`. `keygen` draws the seed
  from the OS CSPRNG, writes it once with mode `0600`, refuses to overwrite an
  existing file, and prints only the public key and fingerprint. Downloads
  resume and are hash-pinned; install extracts under `versions/<version>/` with
  traversal/link/device/expansion guards and writes `install.json` atomically;
  the previous version stays for an explicit rollback.
- **Linux packaging**: `scripts/package/package-linux.sh` builds `.tar.gz`,
  `.deb`, `.rpm`, a CycloneDX SBOM and `SHA256SUMS`;
  `make-release-manifest.py` hashes the artifacts that will be published; the
  release workflow signs and verifies the manifest with `RELEASE_SIGNING_KEY`.
  Packaging is reproducible for a fixed binary: two runs at `24f0538` produced
  all five files byte-identical. `SOURCE_DATE_EPOCH` is exported, rpm payload
  mtimes are pinned in the spec (rpm 6 has no clamp macro), the brp post-install
  stage is skipped so the rpm carries the same binary as the deb and tarball,
  and syft's serial, timestamp and root ref are pinned. The script also exits 0
  when AppImage is absent instead of failing after writing every artifact.
- **Windows and macOS providers** (`adapters/windows`, `adapters/macos`) on a
  shared `exec`/`json` HAL, with 18 and 15 fixture tests. Labelled
  `IMPLEMENTED_NOT_VERIFIED`: no hardware run, no installer.
- **Instrument console**: seven hash-routed views, interactive topology map,
  detail drawer, gauges, light/dark, RTL, reduced motion, print layout, focus
  trap, honest empty states; embedded with `include_str!` under a strict CSP.
- **Brand kit**: `assets/branding/` generated from one geometry with IBM Plex
  Mono outlines, a drift guard, and `docs/BRAND_GUIDELINES.md`.
- **CI/CD**: Windows/macOS compile check, Linux package + SBOM job, a secret
  scan run from a pinned `trufflehog:3.100.1` image over pull-request diffs and
  the full history, and a manual signed release workflow that fails without the
  signing secret. Every action reference is pinned by a full commit SHA
  instead of a moving tag; `dtolnay/rust-toolchain` passes `toolchain: stable`
  because that input is mandatory under a SHA ref, and Syft is pinned to
  v1.57.2 (the version behind the recorded SBOM). Workflow tokens stay
  read-only, and Dependabot requests weekly grouped action updates; the
  `master` SHA of the toolchain action is refreshed manually.

### Changed

- `ai compose` accepts `--timeout` (default 900 s) because CPU inference of a
  2,238-token prompt takes minutes; transport errors include their cause chain.
- The narrative prompt asks for exactly five sections, eight at most, and the
  model is told to use `[]` rather than guess an id. Malformed JSON now gets a
  repair attempt instead of being treated as a dead endpoint.
- Workspace version is `0.3.0`; README is English-first with `README.ar.md`.

### Fixed

- `ai.yml` asserted the length of the whole JSON object instead of its `models`
  array; it now checks schema 2, at least two models and a pinned SHA-256.
- `cargo audit` did not see the `RUSTSEC-2026-0543` exception that lived only in
  `deny.toml`; `.cargo/audit.toml` now carries the same single ignore.
- The release workflow could label a binary with a version different from the
  requested input; it now refuses.
- New CLI code failed `clippy -D warnings` (too many arguments, manual checked
  division); both are fixed.
- The secret-scan action's scheduled path was broken: with no base or head it
  emitted an empty `--since-commit --branch`, which trufflehog 3.100.1 rejects
  with `expected argument for flag '--since-commit'` (reproduced locally). The
  job now calls the pinned image directly and scans the full history on push
  and schedule, without `--only-verified`: a fixture with a synthetic
  `ghp_...` token and `AKIA...` key produced `unverified_secrets: 1` (exit 183)
  by default while the verified-only run exited 0, so the filter would hide
  revoked credentials. A local full-history scan of this repository at
  `d8eb6dc` (21 commits, 732 chunks, 2,060,711 bytes) found no verified or
  unverified secrets; the PR-shaped invocation scanned 3 chunks / 782 bytes.

### Not done

- No production release key is pinned; the official channel fails closed.
- No Windows/macOS hardware validation, no installer for either.
- No Android/iOS app, bootable image, plugin sandbox or fuzzing target.

## [0.2.0] — 2026-12-07

### Added

- **Benchmark engine** (`crates/benchmark-engine`): single- and multi-thread
  integer/float throughput, memory copy/read/write and optional storage write
  test, with median and spread, iteration counting and plausibility guards.
  `devicelab bench` writes a JSON record; the storage test requires
  `--storage-dir` and performs one small write-and-delete.
- **Reporting depth**: real PDF output through native `printpdf` (English) and
  headless Chromium (`render_pdf_preferred`, shaped Arabic), and one XLSX
  workbook with Summary, Components, Findings, Outcomes and Excluded sheets.
  `report` re-renders an existing JSON report; `run` accepts
  `--format json|html|csv|pdf|xlsx`.
- **Operator console** (`crates/api-server`): read-only SPA over eight JSON
  endpoints, dark/light themes, RTL Arabic, French and 16-locale selector,
  reduced-motion support and loopback-only serving via `devicelab serve`.
- **Localisation engine** (`crates/i18n`, Fluent): 180 message keys across 16
  locales, all at full key coverage; English and Arabic reviewed, the other 14
  marked `Draft` until native review. `devicelab l10n` reports coverage and
  exits non-zero below the requested floor.
- **Evidence-grounded AI narratives** (`crates/ai-engine`): a closed evidence
  package, strict JSON schema, id and percentage allow-lists, repair-verdict
  equality, one repair attempt, and a deterministic rule-based fallback when
  no model is configured. `devicelab ai compose|models`.
- **Update verification** (`crates/update-engine`): Ed25519 signature checked
  over the exact manifest bytes **before** parsing, channel-aware non-downgrade
  selection, `minimum_from` migration floor, SHA-256 and byte-length artifact
  verification, HTTPS-only URLs and fail-closed trust root. Exit codes 0, 2, 3,
  10 and 11 are documented in `docs/UPDATE_SYSTEM.md`. No downloader or
  installer is implemented.
- **Linux depth**: per-core CPU frequency, EDAC ECC counters, optional
  `smartctl --json` storage health, bounded thermal load and richer inventory.
- **Accessibility and UI evidence**: measured WCAG contrast for every token,
  focus-visible rings, `aria-current`, `<bdi>` isolation, logical properties
  for RTL, and ten real screenshots under `docs/assets/screenshots/`.
- **Documentation and process**: architecture and dependency audits, test
  strategy, UI audit, AI architecture, security audit, platform support matrix,
  research references, defensive publication, packaging and distribution, a
  documentation link checker, and CI workflows for security, docs and offline
  AI checks. Release workflow builds unsigned artifacts only.

### Changed

- Light-theme accent changed from `#0d7c70` to `#0c766a` after the first value
  measured 4.48:1 for link text (WCAG AA failure).
- The report writer prefers the Chromium PDF path when available and records
  which path ran; the native path remains the fallback.
- The GitHub workflows were observed for the first time on 2026-12-08. The
  first push failed on the advisory gate and on an AI JSON assertion; after
  both fixes, CI, Security, AI and Docs pass on commit `89ae75d`. The
  secret-scan job's schedule path was later found to be broken (F9): the
  echoed `BASE and HEAD commits are the same` string was script source, not a
  skip, and push ranges did scan; the scheduled run could not start.
- Version raised from 0.1.0 to 0.2.0 across the workspace.

### Fixed

- Benchmark iteration counting returned a derived value and produced a
  physically impossible 4.6e20 Mops/s in an early run; it now counts completed
  iterations and rejects implausible rates.
- Console translation and theme handling no longer reflows RTL numbers outside
  their sentence, and localized view titles update with the locale.
- The Reports view no longer says "No reports in this data directory yet" as its
  subtitle while reports exist; the subtitle now describes the view and the
  message appears only when a run genuinely has no stored report. Its table
  headers are localized and the nav badge counts stored reports rather than runs.
- CLI help text for `run --format` and `report --format` now names PDF and XLSX.
- The connection chip and the theme and language controls now take their labels
  from the message catalogue instead of hard-coded English, so the Arabic and
  French consoles no longer show an English tooltip or "API online".

### Security

- Added `docs/security/SECURITY_AUDIT.md` with twelve original findings (no
  critical or high), accepted risks and an ordered remediation list; F13, the
  chrono advisory exception, was added after the first CI run.
- Secret-scan (TruffleHog verified-only), `cargo-audit` and `cargo-deny`
  workflows added.
- Dependency upgrades after the first advisory run on GitHub: `ed25519-dalek` 3
  (curve25519-dalek 5.1.0), `rusqlite` 0.43 (libsqlite3-sys 0.40.0), `printpdf`
  0.13 (lopdf 0.47.0) and `rust_xlsxwriter` 0.105 (zip 9.7.3). These versions
  clear RUSTSEC-2026-0620, RUSTSEC-2026-0459, RUSTSEC-2026-0187 and the zip
  extraction advisories (RUSTSEC-2026-0367, -0368, -0369, -0429, -0545, -0548).
- `chrono` is flagged unmaintained (RUSTSEC-2026-0543) with no maintained
  release and no known vulnerability. It stays for 0.2.0 so stored report
  timestamps remain readable; the advisory is the single explicit `ignore`
  entry in `deny.toml`, and the migration is tracked in `SECURITY_AUDIT.md`
  (F13).

### Known limitations

See `docs/KNOWN-LIMITATIONS.md`. Notably: Linux only, no installer or signed
release, no independent audit, uncalibrated thresholds, no measured accuracy
targets, and the update trust root intentionally has no pinned key.

## [0.1.0] — 2026-12-07

### Added

- Rust 2024 workspace with `unsafe_code = "forbid"`, error taxonomy `DL-E-*`,
  six-state status vocabulary, evidence chain, scoring with critical caps and
  provisional grading.
- Hardware abstraction layer with deterministic simulator (four profiles),
  diagnostic catalogue of 15 tests, orchestrator with timeout, cancellation and
  thermal guard, deterministic intelligence rules, JSON/HTML/CSV reporting with
  fingerprint, SQLite persistence (15 tables, one migration) and plugin
  signature verification.
- Linux adapter reading procfs, sysfs and DMI; CLI with
  `detect/run/report/verify/definitions/runs/plugins`.
- Legal identity: Apache-2.0 `LICENSE`, `NOTICE`, `COPYRIGHT`, `TRADEMARKS.md`.
