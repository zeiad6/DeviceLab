# Requirements traceability

Legend, used exactly as defined for this release:

| Status | Meaning |
|---|---|
| `IMPLEMENTED_AND_TESTED` | Code exists, a command in this repository exercised it, and the result is recorded. |
| `IMPLEMENTED_NOT_VERIFIED` | Code exists and builds/tests, but the real environment (hardware, CI runner, signed key) was not available. |
| `PARTIAL` | A named part of the requirement is missing or limited; the limit is stated. |
| `NOT_IMPLEMENTED` | No code; stated as a gap. |
| `BLOCKED_WITH_REASON` | Work cannot proceed without an external decision or asset; the reason and owner action are stated. |

Verified on 2026-12-08 on aarch64 Ubuntu 26.04 (PRoot on Android), Rust 1.99.1,
Chromium headless available. Starting `main` commit `9018fe8` has successful
`CI`, `Security`, `Docs` and `AI` runs; the verified `feat/0.3-instrument-console`
branch was merged into `main`. Current `engineering/devicelab-complete-audit`
pull request #3 checks are observed on GitHub Actions; `gh pr checks 3`
returned `CHECKS_EXIT=0`. Earlier `main` runs are `0.2.0`-era historical
evidence. Hardware-specific, production-signing and release publication items
remain separate from compilation/CI verification.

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

## Explicitly not done

| # | Item | Status | Reason |
|---|---|---|---|
| N1 | Windows/macOS/Android/iOS apps or installers | `NOT_IMPLEMENTED` | No hardware validation for the adapters; no mobile app exists. Shipping one would be a false support claim. |
| N2 | Bootable USB environment | `NOT_IMPLEMENTED` | No Debian Live build, kernel packaging or Secure Boot handling. |
| N3 | WASM plugin sandbox and plugin execution | `NOT_IMPLEMENTED` | Verification exists; execution does not. |
| N4 | Fuzzing targets | `NOT_IMPLEMENTED` | Listed as a limitation; no `cargo-fuzz` target exists. |
| N5 | Production release key | `BLOCKED_WITH_REASON` | Owner must generate it offline and pin the public half; the product fails closed until then. |
| N6 | Independent security review / pen test | `NOT_IMPLEMENTED` | The security document is an internal source review. |
| N7 | Reference hardware validation matrix | `BLOCKED_WITH_REASON` | One aarch64 PRoot container is available; no second device. |
| N8 | Hosted update service and delta updates | `NOT_IMPLEMENTED` | Self-hosted signed manifests are supported; a service is out of scope. |

## Verdict

`APPROVED WITH DOCUMENTED LIMITATIONS`.

The release is a working, tested Linux product with a verifiable update path and
an honest multi-platform boundary. It is not a claim that Windows, macOS or
mobile are supported, and it is not a signed public release until the owner pins
a key.
