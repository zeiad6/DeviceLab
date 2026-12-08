# Architecture

## Shape

```
CLI / future UI
      │  (calls use-cases, never hardware APIs)
Orchestrator ── Diagnostic Core ── Scoring / Intelligence / Reporting
      │                                  │
      └──────── Hardware Abstraction ────┘
                       │
              Platform adapters (Linux, Windows, macOS)
```

Dependency direction is one-way. `common` depends on nothing local. The
diagnostic tests depend on `hal`, never on an adapter. The CLI wires everything
together; no engine crate imports the CLI.

## Crates and responsibilities

| Crate | Owns | Must not know about |
|---|---|---|
| `devicelab-common` | status vocabulary, component/device taxonomies, measurements, evidence, error codes, canonical JSON | hardware, storage, reports |
| `devicelab-hal` | `HardwareProvider` trait, hardware models, deterministic simulator | tests, scoring, OS APIs |
| `devicelab-diagnostic-core` | `DiagnosticTest`, `TestDefinition`, planning, 15 built-in tests | orchestration policy, output formats |
| `devicelab-orchestrator` | scheduling, parallelism, per-test timeout, cancellation, thermal guard | scoring, rendering |
| `devicelab-scoring-engine` | component scores, grade bands, per-class weights, coverage/confidence | test implementations |
| `devicelab-evidence-engine` | hash-chained evidence log and verification | file layout, UI |
| `devicelab-intelligence-engine` | deterministic rules → findings with evidence ids | raw hardware access |
| `devicelab-reporting-engine` | report model, fingerprint, JSON/HTML/CSV, QR | hardware access |
| `devicelab-database` | SQLite schema, migrations, run persistence, audit chain | rendering, hardware |
| `devicelab-security` | path traversal prevention, filename sanitisation, redaction | business logic |
| `devicelab-plugin-api` | manifest format, Ed25519 signing/verification, API compatibility | execution sandbox (not built) |
| `devicelab-adapter-linux` | procfs/sysfs/DMI parsing and `HardwareProvider` impl | tests, reporting |
| `devicelab-downloader` | resumable, hash-pinned HTTP fetch shared by models and releases | update policy, model policy |
| `devicelab-ai-engine` | evidence package, narrative contract, model manifest, supervised `llama-server` | hardware, scoring |
| `devicelab-api-server` | loopback JSON API and the embedded console | hardware internals |
| `devicelab-update-engine` | signed manifests, download, guarded install, rollback, signing | hardware, rendering |
| `devicelab-adapter-windows` | fixed PowerShell/CIM probes through the `exec` HAL | tests, reporting |
| `devicelab-adapter-macos` | system_profiler/sysctl/pmset/ioreg parsing through the `exec` HAL | tests, reporting |
| `devicelab-i18n` | Fluent catalogues and locale negotiation | hardware, rendering internals |
| `devicelab-cli` | command parsing, wiring, file output, DB writes | hardware internals |

## Key decisions

1. **`rusqlite` with the bundled SQLite** instead of SQLx. The database is
   local, synchronous and single-process; bundled SQLite removes a system
   dependency and keeps report generation deterministic. The specification
   listed SQLx as a candidate, not a requirement.
2. **`TestOutcome.component` is stamped by the orchestrator.** Scoring and
   reporting group by component without a side table, and a result can never
   lose its component when serialised.
3. **Statuses are not booleans.** `TestStatus::was_executed()` distinguishes
   "produced data" from "passed". Coverage counts executed tests only;
   `NOT_AVAILABLE` and `NOT_TESTED` lower coverage instead of scoring 100.
4. **Three separate numbers.** Health, coverage and confidence are reported
   independently. A critical failure (CPU, storage, thermal, mobile battery)
   caps the overall score at 59 so it cannot hide behind a high average; a
   warning on one of those components caps it at 79. Below 50% coverage the
   assessment is also marked provisional.
5. **Per-class weights.** Desktops have no battery weight; phones weight the
   battery at 25%. Tables sum to exactly 100.
6. **Simulation is a first-class input, not a mock hidden in tests.** The
   simulator implements the same trait, and every report records
   `simulation: true`.
7. **Fingerprint over canonical JSON.** Serialisation sorts object keys so the
   fingerprint does not depend on map iteration order or struct field order.
8. **Evidence chain, not a signature.** The chain detects silent edits; it does
   not claim authenticity. Authenticity would require publisher keys and is
   reserved for the release-signing phase.
9. **Plugins are verified, not executed.** No `dlopen` of untrusted code. A
   process/IPC boundary is planned; until then the CLI only verifies manifests
   and entrypoint hashes.
10. **Fail closed on errors.** A missing data source becomes `NOT_AVAILABLE` or
    `INCONCLUSIVE` with a `DL-E-*` code, never a pass and never a panic.
11. **External tools are optional, bounded and read-only.** The Linux adapter
    may run `smartctl --json` for SMART; it kills the process after 1.5 s,
    parses only documented fields, and never executes a helper for a fixture
    root. If the helper is absent or the device node is denied, the reason is
    reported instead of inventing health data.
12. **One downloader, one verification policy.** Model weights and release
    artifacts both use `devicelab-downloader`: `.part` resume, full-file
    SHA-256, rename only on a match, delete on a mismatch. Two paths would
    drift; one path has one set of tests.
13. **The updater never replaces a package-manager install.** `install` owns a
    portable root with `versions/<version>/` and an atomic `install.json`; a
    `.deb`/`.rpm` installation stays with `apt`/`dnf`. The previous version is
    kept until an explicit rollback.
14. **The model server is a child process, not an embedded runtime.** No FFI,
    no `unsafe`, and an operator can upgrade `llama-server` without rebuilding
    DeviceLab. The supervisor owns the child, waits for `/health`, and kills it
    on drop.

## Data flow of one run

1. CLI selects a provider (`LinuxProvider` or `MockProvider`).
2. `plan()` filters tests by inspection depth and platform, recording every
   excluded test with a reason.
3. Orchestrator runs non-exclusive tests in parallel, then exclusive tests one
   at a time; each result is stamped with its component.
4. Outcomes plus synthesized `NOT_TESTED` entries for excluded tests feed the
   scoring engine and intelligence rules.
5. Reports are rendered and sealed; each evidence payload enters the chain.
6. Optional SQLite persistence stores the device, run, results, measurements,
   evidence, assessment and report metadata in one transaction.

## Adapter status

`adapters/windows` and `adapters/macos` implement the same `HardwareProvider`
trait and return `HalError::unsupported` for sources they do not probe; the
engine renders that as `NOT_AVAILABLE`. They are fixture-tested only. Android,
iOS and the boot environment remain future work; the boot environment would
reuse the Linux adapter with a read-only root.
