# Final implementation report — DeviceLab 0.3.0

Date: 2026-12-08
Author: ZeidexSoft (https://zeidexsoft.com)
Branch: `feat/0.3-instrument-console`
Scope: the 0.2.0 tree through the 0.3.0 work in this repository.

**Verdict: `APPROVED WITH DOCUMENTED LIMITATIONS`.**

This is a working Linux product with a tested diagnostic engine, an evidence
chain, five report formats, an original console, a local model runtime, a
resumable signed-update path, real Linux packages and CI files that describe the
gates. It is not a claim that Windows, macOS or mobile are supported, and it is
not a published signed release: no production update key is pinned.

## What was asked, what was delivered

| Area | Delivered | Status |
|---|---|---|
| Real defect fixes, not a review | 15 findings fixed in [../audit/FULL_REPOSITORY_AUDIT.md](../audit/FULL_REPOSITORY_AUDIT.md), each with a test or an executed command | `IMPLEMENTED_AND_TESTED` |
| Multi-platform hardware inspection | Linux adapter run on hardware; Windows/macOS providers on a shared HAL, fixture-tested only; Android/iOS absent and said so | `PARTIAL` |
| Original instrument console with component map | Seven hash-routed views, topology map + drawer, gauges, themes, RTL, reduced motion, print, focus trap; twelve real screenshots | `IMPLEMENTED_AND_TESTED` |
| Local AI runtime | Pinned schema-2 manifest, real 1.0 GiB pull with resume and hash check, supervised `llama-server`, evidence-gated narrative with deterministic fallback | `IMPLEMENTED_AND_TESTED` (prose quality: `IMPLEMENTED_NOT_VERIFIED`) |
| Signed updates and rollback | `keygen`, `sign`, `download`, `install`, `rollback`, `history`; guards tested; release workflow signs when the secret exists; no production key | `PARTIAL` |
| Packaging for supported platforms only | Linux `.tar.gz`, `.deb`, `.rpm`, SBOM, checksums; no Windows/macOS/AppImage artifact | `IMPLEMENTED_AND_TESTED` (AppImage skipped) |
| CI/CD, security and release workflows | Linux validate, Windows/macOS compile check, package + SBOM, advisories/deny/secret scan, manual signed release | `IMPLEMENTED_NOT_VERIFIED` (no push) |
| Brand, invention disclosure, README EN/AR, required docs | Assets + guidelines + drift guard; disclosure; English README and separate Arabic README; audit, traceability, research, tools and this report | `IMPLEMENTED_AND_TESTED` |
| Seven specialist workstreams + coordinator | [../TOOLS_AND_SKILLS.md](../TOOLS_AND_SKILLS.md) names each workstream, its tools and its evidence | `IMPLEMENTED_AND_TESTED` |

## Evidence

Commands were run in `/root/Downloads/DeviceLab` on 2026-12-08.

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked -p devicelab-cli --bin devicelab
scripts/package/package-linux.sh --out dist
```

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | clean |
| `cargo test --workspace --locked` | 311 passed, 0 failed, 22 binaries |
| Release binary | `devicelab 0.3.0`, 10,639,840 bytes, SHA-256 `5e9bcb95f814961df3d855238d84fa008c6732abf9b86769d1eebf17de6f3c7c` |
| Portable tarball | 5,287,794 bytes |
| `.deb` | 4,324,324 bytes |
| `.rpm` | 4,323,873 bytes |
| SBOM | 431,904 bytes |
| Package contents | `dpkg-deb -c`, `rpm -qlp` and `tar -tzf` all show `/usr/bin/devicelab` or the staged `devicelab-0.3.0-linux-aarch64/devicelab` |
| Checksums | `sha256sum --check SHA256SUMS` passes inside `dist/` |
| Reproducibility | two runs at `24f0538`: `.tar.gz`, `.deb`, `.rpm`, SBOM and `SHA256SUMS` byte-identical, exit 0 each |

Real runs, not sketches:

- `run --mode standard` on this aarch64 container: 5 PASS, 9 NOT_AVAILABLE,
  1 NOT_TESTED; every unavailable source recorded its OS error. `verify`
  returned `VERIFIED` with a matching fingerprint.
- `run --mode extended`: 6 PASS, 9 NOT_AVAILABLE, 0 NOT_TESTED; `thermal.load`
  ran a bounded 3 s load and peaked at 76.0 °C.
- A real 1.0 GiB model pull resumed from 84.6 MiB, matched the pinned SHA-256,
  and `llama-server` v8681 answered `/health` on loopback.
- `ai compose` against that server returned `source: model` on the second
  attempt: the first answer had ten sections and was rejected, the repair
  prompt restated the bound, and the second answer passed validation with five
  sections and five real test ids (20m51s of CPU inference). The deterministic
  fallback was separately run in Arabic.
- Signing round trip with a throwaway key from `update keygen`: the seed was
  written at mode `0600`, a second run on the same path exited 1 without
  touching it, `update sign` produced a signature that `update verify` accepted
  (`signature: valid`) and `update verify-artifact` matched the packaged
  tarball's size and SHA-256. The key was deleted afterwards.
- Twelve console screenshots captured from a real persistent database with forced
  reduced motion; see [../ui/UI_AUDIT.md](../ui/UI_AUDIT.md).
- Report-sandbox check: a crafted HTML report with
  `<script>document.title='pwned'</script>` was served with
  `Content-Security-Policy: sandbox; default-src 'none'`; headless Chromium kept
  its title and did not set the DOM marker, while the console still rendered
  under the strict `script-src 'self'` policy. The packaged binary served the
  same header.
- Secret scan: `trufflehog git` 3.100.1 over the full history at `d8eb6dc`
  (21 commits) scanned 732 chunks / 2,060,711 bytes with 0 verified and 0
  unverified secrets (exit 0); the exact PR invocation scanned 3 chunks /
  782 bytes. The workflow runs without `--only-verified` because a synthetic
  `ghp_...`/`AKIA...` fixture reported `unverified_secrets: 1` (exit 183) by
  default while the verified-only run exited 0. The upstream action's scheduled
  path was reproduced failing with `expected argument for flag
  '--since-commit'`; the workflow now calls the pinned image directly.
- Loopback guard: the packaged binary exited 2 with `the console binds to
  loopback only` for `--bind 0.0.0.0:7792`; `api_server::serve` enforces the
  same rule without the CLI, and a test covers `0.0.0.0` and `[::]`.
- Release smoke on the packaged binary: `run --simulate healthy-laptop` wrote
  JSON/HTML/CSV and the database; `verify` returned `VERIFIED`, fingerprint
  matched and the evidence chain held 14 records.
- Packaging: two consecutive runs at `24f0538` produced byte-identical
  `.tar.gz`, `.deb`, `.rpm`, SBOM and `SHA256SUMS`, exit 0 each; the rpm's
  payload digest for `/usr/bin/devicelab` equals the cargo binary and the
  tarball/deb members (`5e9bcb95…`), because the spec no longer runs
  `brp-strip`. The earlier rpm carried a rewritten binary.
- Workflow static check: `actionlint` 1.7.12 reports no errors for all five
  workflow files. All 33 action references pin full commit SHAs, no moving tag
  remains, and Syft is pinned to v1.57.2.

## What is genuinely new in 0.3.0

- One resumable, hash-pinned downloader shared by model weights and release
  artifacts, so two acquisition paths cannot drift.
- A portable updater with a guarded extractor (no traversal, links or devices;
  entry and size caps; required `devicelab` at root), atomic `install.json`,
  previous-version retention and rollback.
- Windows and macOS providers on a shared `exec`/`json` HAL, with 18 and 15
  fixture tests and honest `NOT_AVAILABLE` for sensors they do not probe.
- An instrument console and brand system derived from one geometry, with a
  drift guard rather than hand-maintained duplicates.
- A model manager that downloads, verifies and supervises real GGUF weights,
  plus a narrative validator that rejects invented ids, percentages and repair
  verdicts, and a repair attempt for malformed JSON.
- Linux packaging, a CycloneDX SBOM, checksums, a manifest generator and
  offline key generation plus signing, where the seed is written once at mode
  `0600` and never printed.
- CI jobs that fail closed: version mismatch, unsigned release, wrong AI
  manifest shape, and a secret scan pinned to `trufflehog:3.100.1` that scans
  pull-request diffs and the full history.

## Limitations

The full list is in [../KNOWN-LIMITATIONS.md](../KNOWN-LIMITATIONS.md). The
ones that determine the verdict:

1. **No production update key.** `trust.json` pins nothing, so the official
   channel fails closed. The owner must generate a key offline and pin the
   public half. This is `BLOCKED_WITH_REASON`.
2. **Windows and macOS are not supported.** The providers are fixture-tested and
   never touched real hardware; no installer is shipped. Status:
   `IMPLEMENTED_NOT_VERIFIED`.
3. **The 0.3.0 branch is unobserved on Actions.** The workflows ran green on
   `main` for the 0.2.0-era commits, but this branch was not pushed; the local
   equivalents ran. The secret scan's local full-history run is recorded below.
4. **No independent security review, fuzzing, rebuilt-binary reproducibility
   check or third-party hardware validation.** Packaging is reproducible for a
   fixed binary (two runs compared), but a rebuild of the Rust binary was not
   compared. The security document is an internal source review.
5. **Model prose quality is not measured.** The validator enforces grounding and
   shape, not writing quality.

## Verdict

`APPROVED WITH DOCUMENTED LIMITATIONS`.

The release is truthful about its platform boundary and its unsigned update
channel. It ships code and evidence, not a promise. It should not be described
as a Windows, macOS or mobile product, as a signed public release, or as
independently reviewed.
