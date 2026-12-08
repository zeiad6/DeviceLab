# DeviceLab

**Hardware inspection and diagnostics with evidence you can verify.**
Built by [ZeidexSoft](https://zeidexsoft.com). Apache-2.0.

> **Version 0.3.0.** The diagnostic engine, Linux adapter, evidence chain,
> five report formats, instrument console, local AI runtime, signed-update
> path and Linux packages are implemented. **Linux is the supported platform.**
> Windows and macOS adapters exist and are fixture-tested but have never run on
> real hardware. No production update key is pinned yet, so the official update
> channel fails closed. Details: [STATUS.md](docs/STATUS.md),
> [KNOWN-LIMITATIONS.md](docs/KNOWN-LIMITATIONS.md).

![DeviceLab operator console, dark theme](docs/assets/screenshots/dashboard-dark.png)

## The rule

**Not finding a problem is not proof that the component is healthy.**

Every test outcome carries one of six statuses, and only `PASS` is a success:

| Status | Meaning |
|---|---|
| `PASS` | The test ran and the machine met the criterion. |
| `FAIL` | The test ran and found a problem. |
| `WARNING` | Abnormal indicators, not conclusive. |
| `NOT_AVAILABLE` | The platform or device does not expose the data; the reason is recorded. |
| `NOT_TESTED` | The test did not run (fast mode, cancellation, exclusion). |
| `INCONCLUSIVE` | Not enough data to decide. |

Each outcome carries evidence (payload + SHA-256), a measured time, a source
and a confidence value. Reports are hash-linked and can be verified later with
`devicelab verify`.

Health, coverage and confidence are three separate numbers. A critical failure
caps the grade at 59; a critical warning caps it at 79; coverage below 50% marks
the assessment **provisional**. A simulator run is labelled `simulation: true`
with a visible banner and is never presented as hardware evidence.

## Quick start

```bash
# Inspect this Linux machine (procfs, sysfs, DMI)
cargo run -p devicelab-cli -- detect

# Full run, every report format, local database
cargo run -p devicelab-cli -- run \
    --mode standard --out ./reports \
    --format json --format html --format csv --format pdf --format xlsx \
    --db ./devicelab.db

# Deterministic hardware simulator (no real device needed)
cargo run -p devicelab-cli -- run \
    --simulate worn-phone --mode standard --out ./reports

# Verify the fingerprint and the evidence chain
cargo run -p devicelab-cli -- verify ./reports/<id>.json

# Local, read-only operator console (loopback only)
cargo run -p devicelab-cli -- serve --db ./devicelab.db --reports ./reports
# http://127.0.0.1:7717

# Microbenchmarks
cargo run -p devicelab-cli -- bench --quick

# Local AI: pull a pinned model, serve it, compose a narrative
cargo run -p devicelab-cli -- ai pull
cargo run -p devicelab-cli -- ai serve
cargo run -p devicelab-cli -- ai compose ./reports/<id>.json --locale en

# Signed updates: create a key, verify, download, install, roll back
cargo run -p devicelab-cli -- update keygen --out ./release.seed
cargo run -p devicelab-cli -- update trust
cargo run -p devicelab-cli -- update download ./update.json \
    --signature ./update.json.sig --key <hex> --version 0.3.0 --dir ./staging

# Localisation coverage
cargo run -p devicelab-cli -- l10n check --min-percent 100
```

## What 0.3.0 adds

| Area | State |
|---|---|
| **Local AI runtime** | Manifest schema 2 pins two real GGUF files (size + SHA-256). `ai pull` resumes, hashes and only then renames; the 3B model requires `--accept-license`. `ai serve` supervises `llama-server` on loopback with a health deadline and a log tail. |
| **Signed updates** | `update keygen` writes a `0600` seed once and prints only the public half; resumable download, install under `versions/<version>/`, atomic `install.json`, rollback, history, and `update sign` for the offline release step. Archive extraction refuses traversal, links, devices and oversized expansion. |
| **Packaging** | Linux `.tar.gz`, `.deb`, `.rpm`, CycloneDX SBOM and `SHA256SUMS`, built by `scripts/package/package-linux.sh` and inspected with `dpkg-deb`/`rpm`. No installer for an unverified platform. |
| **More platforms** | Windows and macOS providers on a shared `exec` HAL, with 18 and 15 fixture tests. `IMPLEMENTED_NOT_VERIFIED`: no hardware run, no installer. |
| **Instrument console** | Seven hash-routed views, interactive topology map, detail drawer, gauges, light/dark, RTL, reduced motion, print layout, focus trap, honest empty states. |
| **Brand** | One geometry, IBM Plex Mono outlines, generated SVGs/PNGs/ICO with a drift guard. See [BRAND_GUIDELINES.md](docs/BRAND_GUIDELINES.md). |
| **CI** | Linux validate, Windows/macOS compile check, package + SBOM job, dependency/licence audit, a pinned `trufflehog:3.100.1` secret scan over PR diffs and full history, and a manual signed-release workflow. |

The console is not a dashboard of invented numbers: every element is rendered
from the database or the API, and a missing run is shown as missing.

![DeviceLab reports view](docs/assets/screenshots/reports-dark.png)

## Architecture

```
apps/cli                     command line, JSON output, tests
crates/common                domain types, DL-E-* codes, canonical JSON
crates/hardware-abstraction  HardwareProvider, models, deterministic simulator,
                             shared exec + json HAL helpers
crates/diagnostic-core       test definitions + 15 built-in tests
crates/orchestrator          waves, timeout, cancellation, thermal guard
crates/benchmark-engine      CPU / memory / optional storage, plausibility guards
crates/scoring-engine        health × coverage × confidence, critical caps
crates/evidence-engine       SHA-256 linked evidence chain
crates/intelligence-engine   9 deterministic rules, AR/EN findings
crates/reporting-engine      JSON / HTML / CSV / PDF / XLSX + fingerprint
crates/database              SQLite, v1→v2 migration, audit chain
crates/security              path traversal prevention, sanitisation, redaction
crates/plugin-api            Ed25519, API version, entrypoint hash (no execution)
crates/i18n                  Fluent, 16 locales, measurable coverage
crates/ai-engine             evidence package, model manifest, supervised server
crates/downloader            resumable, hash-pinned fetch shared by AI and updates
crates/api-server            JSON API + embedded console (loopback)
crates/update-engine         manifests, download, guarded install, rollback, sign
adapters/linux               procfs / sysfs / DMI, fixtures
adapters/windows             CIM / PowerShell through the exec HAL, fixtures
adapters/macos               system_profiler / sysctl / ioreg, fixtures
```

## Verification model

- `fingerprint` is the SHA-256 of the **canonical JSON** of the report content,
  with the fingerprint field itself excluded.
- Every evidence record carries the previous record's hash.
- `devicelab verify` recomputes the fingerprint, the chain and every payload
  hash, and fails if any field changed.
- The QR code in HTML reports carries
  `devicelab://verify/<id>?sha256=<fingerprint>`.
- The fingerprint is **integrity, not authenticity**: anyone who rewrites the
  whole report can recompute it. Publisher signing of reports is not
  implemented; update manifests are signed.

## Build and test

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked -p devicelab-cli --bin devicelab
scripts/package/package-linux.sh --out dist
```

Requirements: stable Rust (edition 2024, `rust-version = 1.89`) and `gcc` for
the bundled SQLite. Optional: Chromium for shaped-script PDF and console
screenshots; `smartctl` for storage health; `llama-server` for the AI runtime.

The exact test count, binary hash and package sizes for the recorded build are
in [STATUS.md](docs/STATUS.md). Those numbers describe one machine, not a
promise about yours.

## Documentation

- [docs/STATUS.md](docs/STATUS.md) — what is implemented, verified and open.
- [docs/KNOWN-LIMITATIONS.md](docs/KNOWN-LIMITATIONS.md) — the gaps, stated.
- [docs/REQUIREMENTS_TRACEABILITY.md](docs/REQUIREMENTS_TRACEABILITY.md) — requirement → status → evidence.
- [docs/audit/FULL_REPOSITORY_AUDIT.md](docs/audit/FULL_REPOSITORY_AUDIT.md) — defects found and fixed.
- [docs/RESEARCH_AND_DEPENDENCY_DECISIONS.md](docs/RESEARCH_AND_DEPENDENCY_DECISIONS.md) — why these dependencies.
- [docs/PACKAGING.md](docs/PACKAGING.md) — artifacts, signing, workflow.
- [docs/UPDATE_SYSTEM.md](docs/UPDATE_SYSTEM.md) — trust model and commands.
- [docs/ai/AI_ARCHITECTURE.md](docs/ai/AI_ARCHITECTURE.md) — the explanation layer.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — layers and dependency direction.
- [docs/TEST-METHODOLOGY.md](docs/TEST-METHODOLOGY.md) — each test's criterion.
- [docs/platforms/PLATFORM_SUPPORT_MATRIX.md](docs/platforms/PLATFORM_SUPPORT_MATRIX.md) — platform claims.
- [docs/ui/UI_AUDIT.md](docs/ui/UI_AUDIT.md) — console review and screenshots.
- [docs/security/SECURITY_AUDIT.md](docs/security/SECURITY_AUDIT.md) — internal security review.
- [docs/release/FINAL_IMPLEMENTATION_REPORT.md](docs/release/FINAL_IMPLEMENTATION_REPORT.md) — release verdict.
- [README.ar.md](README.ar.md) — النسخة العربية.
- [CHANGELOG.md](CHANGELOG.md) · [SECURITY.md](SECURITY.md) · [CONTRIBUTING.md](CONTRIBUTING.md)

## License

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE). The name and logo are
protected under [TRADEMARKS.md](TRADEMARKS.md). © ZeidexSoft —
https://zeidexsoft.com
