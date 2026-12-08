# Architecture Audit — DeviceLab 0.2.0

This audit records the state of the tree before the 0.2.0 redesign, what was
changed, and what was deliberately left alone. Numbers come from the working
tree, not from a plan.

## 1. Baseline inventory

| Item | Value |
| --- | --- |
| Workspace crates | 14 (13 libraries + 1 binary) |
| Adapters | 1 (`adapters/linux`) |
| Rust source files | 28 |
| Rust source lines | ~14 700 |
| Tests before 0.2.0 | 128 (`cargo test --workspace`) |
| `unsafe` blocks | 0 — the workspace lints set `unsafe_code = "forbid"` |
| Edition | 2024, MSRV 1.89 |

The baseline was measured by running the suite before any edit, so the 128 is
an observed count rather than an estimate.

## 2. Crate responsibilities

| Crate | Responsibility | Boundary |
| --- | --- | --- |
| `common` | Shared value types: `TestStatus`, `RiskLevel`, `Component`, ids | No I/O |
| `hardware-abstraction` | `HardwareAdapter` trait and the neutral hardware model | No platform code |
| `adapters/linux` | Linux implementation of the adapter (sysfs, `/proc`, DMI) | Only crate allowed to read raw platform data |
| `diagnostic-core` | Test definitions and test execution semantics | Knows the HAL, not an OS |
| `orchestrator` | Scheduling, modes, per-test timeouts, cancellation | Owns the run lifecycle |
| `benchmark-engine` | CPU integer/float, memory bandwidth/latency, storage | Pure compute + timing |
| `scoring-engine` | Deterministic health score with weights and coverage | No model, no network |
| `evidence-engine` | Evidence records and hashes attached to findings | Append-only in-process |
| `intelligence-engine` | Rule-based findings and repair recommendations | Deterministic |
| `reporting-engine` | JSON, HTML, CSV, PDF, XLSX editions | Pure rendering |
| `database` | SQLite history, runs, findings, stored reports | Single connection, caller-synchronised |
| `security` | Integrity checks and signed-artifact primitives | No ambient authority |
| `plugin-api` | Versioned plugin surface | Stable types only |
| `i18n` | Fluent catalogue, coverage, negotiation, direction | Feeds the console and report strings |
| `ai-engine` | Evidence package, narrative validation, model client | Cannot invent findings |
| `api-server` | Read-only HTTP API plus embedded SPA | Loopback, no auth by design |
| `apps/cli` | Command surface and wiring | Composes everything above |

## 3. What the audit found

1. **The benchmark suite reported impossible numbers.** `run_for` summed the
   return value of `integer_workload` — a hash — into an operation counter,
   saturating `u64` and printing 4.6e20 Mops/s. Fixed by counting the iteration
   budget and adding plausibility guards (`< 1e12` Mops/s, `< 1e10` MFLOP/s) so
   a future regression fails a test instead of shipping.
2. **The report layer had no text predicate.** Callers guessed binary vs text
   formats. Added `ReportFormat::is_text`.
3. **PDF output was undocumented about script support.** The native `printpdf`
   backend is WinAnsi/Helvetica: English only. Arabic and other complex scripts
   need the Chromium print backend. This is now explicit in code, tests and
   docs instead of silently producing broken glyphs.
4. **The database layer stored runs but not report artifacts.** Added
   `StoredReport`, `list_reports`, `find_report`, so the console can link a run
   to its actual files.
5. **There was no read-only observability surface.** Added `api-server` with a
   strict read-only contract: inspections start from the CLI; HTTP can only
   read what already exists.
6. **Legal identity was missing.** Added `LICENSE` (Apache-2.0), `NOTICE`,
   `COPYRIGHT`, `TRADEMARKS.md`, all naming ZeidexSoft.

## 4. Boundary decisions

- **No PostgreSQL on this host.** The project defaults to SQLite; a PostgreSQL
  server is not started inside the PRoot image (see `AGENTS.md`), and no code
  path in 0.2.0 needs one.
- **No Tauri in 0.2.0.** The host has 3 cores and ~2 GB free RAM; a WebKitGTK
  link is the single most expensive step in the tree. The UI is instead an
  embedded SPA served by the same axum process that serves the API, which is
  smaller, testable in a headless browser, and can be lifted into Tauri later
  without changing the transport. This is a scope decision, not a claim that
  Tauri is unnecessary.
- **Hardware truth over completeness.** Only Linux is compiled and exercised.
  Every other platform is reported as roadmap in
  `docs/platforms/PLATFORM_SUPPORT_MATRIX.md`.

## 5. Residual risk

| Risk | Severity | Mitigation |
| --- | --- | --- |
| API has no authentication | Low (loopback only, read-only) | Binding refuses non-loopback; security headers; path confinement |
| Chromium backend shells out | Medium | Fixed argument list, no user-controlled flags, env var opt-in |
| LLM may hallucinate | High if unvalidated | `Narrative::validate` rejects unknown ids, unsupported percentages, contradictory verdicts |
| SQLite connection is not `Sync` | Low | Wrapped in `Mutex`; single process |
| Benchmark numbers are noisy | Medium | Median-of-N, warm-up, plausibility gates, documented reference host |

## 6. Follow-up work

- Windows/macOS/Android/iOS adapters (cannot be compiled or hardware-validated
  on the reference host).
- Tauri shell once a host with enough RAM is available.
- PostgreSQL backend, if a deployment needs concurrent writers.
