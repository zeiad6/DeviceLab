# Requirements traceability

Legend, used exactly as defined for this release:

| Status | Meaning |
|---|---|
| `IMPLEMENTED_AND_TESTED` | Code exists, a command in this repository exercised it, and the result is recorded. |
| `IMPLEMENTED_NOT_VERIFIED` | Code exists and builds/tests, but the real environment (hardware, CI runner, signed key) was not available. |
| `PARTIAL` | A named part of the requirement is missing or limited; the limit is stated. |
| `NOT_IMPLEMENTED` | No code; stated as a gap. |
| `BLOCKED_WITH_REASON` | Work cannot proceed without an external decision or asset; the reason and owner action are stated. |

Verified on 2026-12-09 on aarch64 Ubuntu 26.04 (PRoot on Android), Rust 1.99.1,
Chromium headless available. Starting `main` commit `9018fe8` has successful
`CI`, `Security`, `Docs` and `AI` runs; the verified `feat/0.3-instrument-console`
branch was merged into `main`. Current `engineering/devicelab-complete-audit`
pull request #3 head is `23a7042`; `gh pr checks 3 --watch` returned
`CHECKS_EXIT=0` with **10/10 checks passing** and `mergeStateStatus=CLEAN`.
Earlier `main` runs are `0.2.0`-era historical evidence. Hardware-specific,
production-signing and release publication items remain separate from
compilation/CI verification.

The 0.4 rows (`R21`+) were added on 2026-12-09 and are additive: no row below
was downgraded to make room for them.

## Product and engineering requirements

| # | Requirement | Status | Evidence |
|---|---|---|---|
| R1 | Fix real defects in the existing 0.3.0 repository; deliver code, not a review document. | `IMPLEMENTED_AND_TESTED` | 15 fixed findings in [audit/FULL_REPOSITORY_AUDIT.md](audit/FULL_REPOSITORY_AUDIT.md), each with a commit or test; packaging and the update path were executed, not sketched. |
| R2 | Keep the Rust core architecture (workspace, crates, adapters) | `IMPLEMENTED_AND_TESTED` | 21 workspace members; `cargo metadata` resolves; `cargo test --workspace --locked` passes. |
| R3 | Preserve Apache-2.0, `NOTICE`, ZeidexSoft attribution and trademarks | `IMPLEMENTED_AND_TESTED` | `LICENSE`, `NOTICE`, `TRADEMARKS.md`, `[workspace.metadata.devicelab]`; no licence text changed; no "Patent Pending" string anywhere. |
| R4 | Never claim untested platform or locale support; use the five status labels | `IMPLEMENTED_AND_TESTED` | Windows/macOS labelled `IMPLEMENTED_NOT_VERIFIED`; 14 locales labelled Draft; `STATUS.md` and this table use the labels; CI checks docs links. |
| R5 | No fake data, no fake PASS, no invention in reports or console | `IMPLEMENTED_AND_TESTED` | Simulation flag + banner; unread sensors are `NOT_AVAILABLE` with the OS error; console renders only DB/API values; narrative validator rejects ids/percentages/verdicts not in the package. |
| R6 | Evidence-backed diagnostics with verifiable reports | `IMPLEMENTED_AND_TESTED` | Hash-linked evidence chain, canonical-JSON fingerprint, `devicelab verify`; recorded run `f8a59d71…` with 14 evidence records. |
| R7 | Multi-platform hardware inspection | `PARTIAL` | Linux is real (`IMPLEMENTED_AND_TESTED` on this host). Windows and macOS providers are `IMPLEMENTED_NOT_VERIFIED` (18 + 15 fixture tests, never run on hardware). Android/iOS: `NOT_IMPLEMENTED`. |
| R8 | Original instrument-style console, not a generic AI dashboard | `IMPLEMENTED_AND_TESTED` | 7 hash-routed views, topology map, drawer, gauge bank, print styles; screenshots in `docs/assets/screenshots/`; `docs/ui/UI_AUDIT.md`. |
| R9 | Interactive component map | `IMPLEMENTED_AND_TESTED` | Topology view with keyboard-reachable nodes and a detail drawer; captured in `catalogue-dark.png`. |
| R10 | RTL, light/dark, reduced motion, keyboard focus | `IMPLEMENTED_AND_TESTED` | `dashboard-arabic.png`; forced `prefers-reduced-motion` captures; focus trap and skip link; `UI_AUDIT.md` records what was and was not tested. |
| R11 | Local AI runtime without cloud dependency | `IMPLEMENTED_AND_TESTED` | Pinned manifest, real 1.0 GiB pull (resumed, hash matched), `llama-server` v8681 `/health` ok, `ai serve` supervision, deterministic fallback. Model-authored narrative quality is `IMPLEMENTED_NOT_VERIFIED` and recorded separately. |
| R12 | Signed updates with download, install and rollback | `PARTIAL` | `update keygen/sign/download/install/rollback/history` implemented and tested (CLI round trip, tamper refusal); release workflow signs and verifies when `RELEASE_SIGNING_KEY` exists; **no production key is pinned**, so the official channel is `BLOCKED_WITH_REASON` (owner action: generate and pin the key). |
| R13 | Packaging only for supported platforms | `IMPLEMENTED_AND_TESTED` | Linux `.tar.gz`, `.deb`, `.rpm`, SBOM, checksums built and inspected; two runs byte-identical at `24f0538`; no Windows/macOS installer; AppImage skipped with a reason. See [PACKAGING.md](PACKAGING.md). |
| R14 | Full CI/CD: matrix, security, signed release | `PARTIAL` | `ci.yml`, `docs.yml`, `security.yml`, `ai.yml`, `SonarCloud`, Windows/macOS/Linux checks, package + SBOM and `gh pr checks 3` observed `CHECKS_EXIT=0`. `security.yml` uses pinned `trufflehog:3.100.1` over PR diffs/full history; `release.yml` contains signed-manifest verification but was not run. `BLOCKED_WITH_REASON` for production key + publication; no unobserved signed-release claim. Every action reference is pinned by full commit SHA and Syft is pinned to v1.57.2. |
| R15 | Brand kit and guidelines | `IMPLEMENTED_AND_TESTED` | `assets/branding/` generated by `scripts/brand/build-brand-assets.py`; drift guard; [BRAND_GUIDELINES.md](BRAND_GUIDELINES.md). |
| R16 | Invention disclosure | `IMPLEMENTED_AND_TESTED` | [INVENTION_DISCLOSURE.md](INVENTION_DISCLOSURE.md), scoped to implemented mechanisms (evidence chain, capability-gated sampling, bounded thermal test), no pending-patent claim. |
| R17 | README in English (primary) and Arabic (separate), real screenshots | `IMPLEMENTED_AND_TESTED` | `README.md` and `README.ar.md`; images are Chromium captures of the served console, script recorded. |
| R18 | Required audit, traceability, research, tools and final-report docs | `IMPLEMENTED_AND_TESTED` | This file; `audit/FULL_REPOSITORY_AUDIT.md`; `RESEARCH_AND_DEPENDENCY_DECISIONS.md`; `TOOLS_AND_SKILLS.md`; `release/FINAL_IMPLEMENTATION_REPORT.md`. |
| R19 | Seven specialist workstreams plus a coordinator | `IMPLEMENTED_AND_TESTED` | [TOOLS_AND_SKILLS.md](TOOLS_AND_SKILLS.md) lists the seven workstreams, their tools and their evidence; the coordinator gate is the fmt/clippy/test command set. |
| R20 | Honest limitations and a final verdict | `IMPLEMENTED_AND_TESTED` | [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md), [STATUS.md](STATUS.md), [release/FINAL_IMPLEMENTATION_REPORT.md](release/FINAL_IMPLEMENTATION_REPORT.md) with `APPROVED WITH DOCUMENTED LIMITATIONS`. |

## 0.4 requirements (added 2026-12-09)

| # | Requirement | Status | Evidence |
|---|---|---|---|
| R21 | Report authenticity, separate from integrity | `IMPLEMENTED_AND_TESTED` at engine and CLI level, `IMPLEMENTED_NOT_VERIFIED` at publisher level | `crates/reporting-engine/src/publisher.rs` + `devicelab sign-report` / `verify --publisher`; 14 publisher tests + 1 end-to-end CLI test; real run produced `AUTHENTIC`, `UNSIGNED` (exit 0) and `REFUSED` (exit 1). No publisher key pinned, so a build does not authenticate its own reports — same blocker as R12. |
| R22 | Charts drawn only from measured data | `IMPLEMENTED_AND_TESTED` | `crates/reporting-engine/src/charts.rs`; `MIN_SERIES_SAMPLES = 2`; `NO_SERIES_MARKER` when no series; 6 tests including "no series ⇒ no chart bytes" and round-trip precision (`78.25` not `78.2`). |
| R23 | Plugin capability declarations, default-deny | `IMPLEMENTED_AND_TESTED` | `crates/plugin-api`; 15 tests; empty list omitted from signed bytes so pre-0.4 manifests still verify; strict parsing refuses unknown/duplicate/malformed capabilities. Execution remains `NOT_IMPLEMENTED` (see N3). |
| R24 | Physical inspection recorded by a person, never inferred | `IMPLEMENTED_AND_TESTED` | `crates/diagnostic-core/src/physical.rs` + `physical.inspection` test + `--inspection`; 7 module tests + 3 built-in tests + 1 CLI test; 11 closed areas, 7 findings, every measurement `operator-entered`; `NOT_AVAILABLE` with no checklist. Severity ordering fixed after a reproduced defect. |
| R25 | Bounded untrusted inputs | `IMPLEMENTED_AND_TESTED` | `MAX_MANIFEST_BYTES`/`MAX_TRUST_BYTES` before deserialisation; downloader refuses a declared length above the pin before writing a byte and caps the stream byte-by-byte; 2 downloader tests + 2 update tests. |
| R26 | Benchmarks report honestly under load | `IMPLEMENTED_AND_TESTED` | A budget that expired before the first chunk published `0.0` throughput or aborted the suite; both paths now guarantee one iteration per worker; 2 tests. Defect reproduced before the fix. |
| R27 | Update extraction cannot write outside the install root | `IMPLEMENTED_AND_TESTED` | Pre-existing destination symlinks are now refused (SEC-04); a test seeds the symlink and asserts the link target is untouched. Reproduced before the fix. Residual TOCTOU inside `safe_join` stays open (SEC-13). |
| R28 | Required security documentation | `IMPLEMENTED_AND_TESTED` | `docs/security/INDEPENDENT_SECURITY_REVIEW.md` (register `SEC-01`..`SEC-20`: 9 fixed, 11 open, each naming its external blocker), `UPDATE_TRUST_ROOT_PROCEDURE.md`, `THIRD_PARTY_LICENSE_REVIEW.md`. Documentation, not certification. |
| R29 | Git and release state resolved | `IMPLEMENTED_AND_TESTED` | `docs/audit/GIT_BRANCH_AND_RELEASE_AUDIT.md`: PR #1 merged 0.3.0 into `main`; PR #3 open and fully checked; no tags; no releases; no force-push; no merge. The old "branch not pushed" contradiction was corrected in `a72bb84`. |
| R30 | Dependencies unchanged beyond one patch update | `IMPLEMENTED_AND_TESTED` | `serde`/`serde_core`/`serde_derive` `1.0.229`→`1.0.230` (yanked release); 31 direct deps, 324 lockfile packages inventoried; `cargo-deny`, licence audit and SBOM observed remotely green. |
| R31 | Printable, accessible HTML reports and a produced PDF | `IMPLEMENTED_AND_TESTED` | New reporting test `the_html_report_is_printable_motion_safe_and_semantic` plus a real generated HTML report: `@media print`, `@page`, reduced-motion, break-avoid, 3 `<caption>` elements and 4 `<bdi>` identifiers; release-binary PDF: 6 pages, valid `%PDF-1.4` header. No visual print review claimed. |

## Explicitly not done

| # | Item | Status | Reason |
|---|---|---|---|
| N1 | Windows/macOS/Android/iOS apps or installers | `NOT_IMPLEMENTED` | No hardware validation for the adapters; no mobile app exists. Shipping one would be a false support claim. |
| N2 | Bootable USB environment | `NOT_IMPLEMENTED` | No Debian Live build, kernel packaging or Secure Boot handling. |
| N3 | WASM plugin sandbox and plugin execution | `NOT_IMPLEMENTED` | Verification exists (signature, API version, entrypoint hash, capability declarations); execution does not. `wasmtime`/`wasmer`/`extism`/native isolation were costed in [security/PLUGIN_SANDBOX_DESIGN.md](security/PLUGIN_SANDBOX_DESIGN.md) and deferred: dependency weight, MSRV above 1.89, a new advisory surface, and no hardware access for a hardware product. |
| N4 | Fuzzing targets | `NOT_IMPLEMENTED` | Listed as a limitation; no `cargo-fuzz` target exists and `cargo-fuzz` is not installed locally. Archive extraction, canonical JSON and report deserialisation have hand-written hostile cases only. |
| N5 | Production release key | `BLOCKED_WITH_REASON` | Owner must generate it offline and pin the public half; the product fails closed until then. Procedure: [security/UPDATE_TRUST_ROOT_PROCEDURE.md](security/UPDATE_TRUST_ROOT_PROCEDURE.md). No step of it has been run and rotation is untested. |
| N6 | Independent security review / pen test | `NOT_IMPLEMENTED` | [security/INDEPENDENT_SECURITY_REVIEW.md](security/INDEPENDENT_SECURITY_REVIEW.md) is an internal engineering review, explicitly not a penetration test, third-party audit or certification. 9 findings fixed and tested; 11 open. |
| N7 | Reference hardware validation matrix | `BLOCKED_WITH_REASON` | One aarch64 PRoot container is available; no second device. |
| N8 | Hosted update service and delta updates | `NOT_IMPLEMENTED` | Self-hosted signed manifests are supported; a service is out of scope. |

## Verdict

Two verdicts are kept deliberately distinct:

- **Existing product verdict:** `APPROVED WITH DOCUMENTED LIMITATIONS`. The
  release is a working, tested Linux product with a verifiable update path and an
  honest multi-platform boundary. It is not a claim that Windows, macOS or mobile
  are supported, and it is not a signed public release until the owner pins a key.
- **Engineering pull request #3 verdict:** `READY FOR REVIEW`. All 30 product
  requirements and 10 additional 0.4 rows carry an honest status, every
  `IMPLEMENTED_AND_TESTED` row names a command or test in this repository, and
  nothing in this file claims hardware verification, an independent audit, a
  fuzzing campaign, a pinned key or a published release.
