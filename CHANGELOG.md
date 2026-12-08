# Changelog

All notable changes to DeviceLab. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

The source is published at https://github.com/zeiad6/DeviceLab. No binary release
has been created or signed; versions below describe repository states.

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
  secret-scan job still skips its scan when `BASE == HEAD` (F9).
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
