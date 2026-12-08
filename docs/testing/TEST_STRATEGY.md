# Test strategy

The suite exists to keep one promise: a report must never look healthier than
the evidence supports. Tests therefore check status honesty, evidence
integrity and refusal paths at least as hard as they check happy paths.

## Layers

| Layer | Scope | Tools | Where |
|---|---|---|---|
| Unit | Parsing, scoring, validation, hashing, selection | `#[test]`, `tempfile` | each crate's `src/lib.rs` |
| Integration (CLI) | Full run → reports → database → verify | `#[tokio::test]` calling `run()` | `apps/cli` |
| Process-level | Real PDF via headless Chromium, real files | `std::process::Command` | `reporting-engine`, `apps/cli` |
| Protocol-level | LLM client against a local mock server | `tokio::net::TcpListener` | `ai-engine` |
| Cryptographic | Signature verify/reject, known vectors | `ed25519-dalek`, SHA-256 vector | `update-engine`, `plugin-api` |
| UI capture | Rendered console pages in both themes and RTL | Chromium `--screenshot` | `scripts/capture-ui.sh` |
| Supply chain | Licence and advisory policy | `cargo-deny` | CI |

The deterministic simulator is used wherever hardware behaviour is not the
subject under test. A test that needs real hardware is a validation exercise,
not a unit test, and is listed as missing rather than mocked into a pass.

## Real numbers (2026-12-07)

`cargo test --workspace` → **215 passed, 0 failed** across 19 test binaries.

| Crate | Tests | Focus |
|---|---|---|
| adapter-linux | 21 | procfs/sysfs/DMI fixtures, ARM MIDR names, cpufreq, EDAC, smartctl NVMe/ATA, sentinel temperatures |
| ai-engine | 16 | evidence package, schema validation, contradiction rejection, fallback, manifest, mock HTTP |
| api-server | 11 | routes, JSON shapes, path confinement, locale negotiation, real DB counts |
| benchmark-engine | 15 | units, plausibility guards, storage opt-in, cancellation, iteration accounting |
| cli | 14 | end-to-end runs, report magic bytes, verify tampering, update exit codes |
| common | 11 | status vocabulary, canonical JSON, error codes |
| database | 9 | migrations, cascades, report renditions, run rows with result/issue counts |
| diagnostic-core | 14 | test definitions, planning by mode/platform, exclusion reasons |
| evidence-engine | 8 | chain linkage, tamper detection |
| hardware-abstraction | 10 | simulator profiles, device classes, missing battery |
| i18n | 14 | 16 locales, key coverage, negotiation, RTL metadata, unknown keys |
| intelligence-engine | 7 | rule firing, bilingual findings, repair verdicts |
| orchestrator | 6 | waves, timeout, cancellation, thermal guard |
| plugin-api | 8 | signature, API version, entrypoint hash, trust store |
| reporting-engine | 18 | JSON/HTML/CSV/PDF/XLSX, escaping, fingerprint, Chromium fallback |
| scoring-engine | 11 | weights, both critical caps, provisional grading, coverage |
| security | 9 | lexical and canonical path escape, sanitisation, redaction |
| update-engine | 12 | signatures, schema, channels, floors, artifact hash, trust root |

Doc-tests: 10 binaries, 0 tests (the crates document APIs but do not carry
runnable examples).

## What the tests assert

- **Status honesty.** Missing interfaces produce `NOT_AVAILABLE` with a reason,
  not `PASS`. A desktop profile produces no invented battery.
- **Coverage separation.** A 100% score over four executed tests stays
  provisional; the overall percentage never hides a critical failure.
- **Evidence integrity.** Editing one byte of a report or evidence chain fails
  verification.
- **Report reality.** PDF files start with `%PDF-`, XLSX files are ZIP
  containers, and unknown formats are a usage error rather than a silent CSV.
- **Escaping.** HTML and CSV writers escape hostile payloads.
- **Signature refusal.** A wrong key, modified manifest, malformed hex or
  truncated signature is rejected before parsing.
- **Same-length tampering.** The artifact test changes one byte without
  changing the length; only the hash can catch it, and it does.
- **Key absence.** With no pinned key the CLI exits 2 with an explanation
  instead of pretending to verify.
- **Localisation truth.** The coverage command reports real percentages, exits
  3 under the floor and never rounds up; a synthetic partial catalogue in the
  i18n tests proves missing keys fall back to English instead of rendering the
  raw key.
- **Benchmark plausibility.** The engine rejects physically impossible scores,
  which is how the iteration-counting bug was caught.

## Running

```bash
cargo test --workspace                                   # everything
cargo test -p devicelab-update-engine                    # one crate
cargo test -p devicelab-cli update_ -- --nocapture       # filtered
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

External dependencies for specific tests:

| Test area | Requirement | Behaviour when absent |
|---|---|---|
| PDF with Arabic | `chromium` or `$DEVICELAB_CHROMIUM` | native English PDF with a recorded note |
| SMART parsing | fixtures only | no hardware required |
| Screenshots | Chromium + a running console | script fails loudly |
| AI client | local mock server | no network required |

## Conventions for new tests

1. No test may depend on a public network. Use a local listener or a fixture.
2. Time-dependent tests use bounded durations and assert a range, not an exact
   wall time.
3. Every error path asserts the error variant, not only a message substring,
   unless the message is the contract.
4. File tests use `tempfile::tempdir()`; nothing writes into the repository.
5. A regression test names the bug it prevents in its name or a comment.
6. Tests that generate keys use fixed seed bytes and say they are test-only.
7. When a test encodes the current trust state (for example, "no release key is
   pinned"), it is a tripwire: it must fail when the state changes, and the
   change must update the test deliberately.

## Error memory

Every build, lint or test failure encountered during development is recorded in
`~/.local/share/opencode/errors.db` with the root cause, a copy-paste fix and a
prevention rule. This is process memory, not a substitute for tests, but it
prevents the same trap (for example, `pgrep -f` matching its own command line)
from recurring across sessions.

## CI

`.github/workflows/ci.yml` runs:

- fmt, clippy with `-D warnings`, the full test suite;
- an end-to-end simulator run that writes JSON/HTML/CSV and verifies the JSON;
- `cargo check --workspace --all-targets` on macOS and Windows;
- `cargo deny check`.

`.github/workflows/security.yml` adds an advisory/licence audit and a secret
scan. `.github/workflows/docs.yml` checks links and the screenshot inventory.
`.github/workflows/ai.yml` runs the AI crate tests offline and verifies that
the fallback path needs no model.

**Observed state (2026-12-08):** CI, Security, AI and Docs pass on GitHub for
commit `89ae75d`. The first run failed on the advisory gate (now cleared with
one written exception) and on an AI JSON assertion (now fixed). The
secret-scan job was later found to fail on its scheduled path (an empty
`--since-commit`); it now calls the pinned trufflehog image directly and scans
the full history. The 0.3.0 branch itself has not been pushed; see
SECURITY_AUDIT F9.

## Known gaps

- No coverage instrumentation (`llvm-cov`) and no coverage threshold.
- No fuzzing. Report JSON, SMART JSON, DMI strings and update manifests are the
  obvious targets.
- No mutation testing.
- No hardware matrix: validation is one aarch64 container where several
  interfaces are denied.
- No screen-reader session (NVDA/VoiceOver); contrast and keyboard behaviour
  were reviewed manually.
- Screenshots verify rendering, not behaviour under interaction; there is no
  browser automation suite for clicks or keyboard navigation.
