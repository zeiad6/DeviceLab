# Full repository audit

Date: 2026-12-08
Scope: `zeiad6/DeviceLab`, branch `feat/0.3-instrument-console`, from the 0.2.0
tree through the uncommitted 0.3.0 work.
Method: source reading, defect reproduction, automated tests, CLI runs against
real files, package inspection, and CI workflow review. This is an internal
audit performed with the code in front of it. It is **not** an independent
security review.

## Summary

The 0.2.0 repository was honest about being Linux-only, but several shipped
surfaces were thinner than a product release needs: update verification had no
downloader or installer, the AI runtime could verify a model file but not
obtain or serve one, Windows and macOS were vocabulary values rather than
adapters, packaging and signing did not exist, and two CI jobs could pass while
doing nothing.

This pass closes those gaps or marks them precisely. It also found defects in
the new work itself (a prompt that let the model write too many sections, a
120-second model timeout that is shorter than CPU inference, a release workflow
that could label a mismatched binary, and an AI CI assertion that checked the
wrong JSON shape). Those are recorded below with the fix and the evidence.

## Findings

Severity: **High** = product claim would be false or a trust boundary weak;
**Medium** = feature absent or unreliable; **Low** = polish, CI hygiene.

### Fixed

| ID | Severity | Finding | Resolution | Evidence |
|---|---|---|---|---|
| A1 | High | Update verification existed, but there was no downloader, installer or rollback. The update story stopped at "the manifest is valid". | Added `crates/downloader` (resumable, hash-pinned) and `update download/install/rollback/history` with archive guards and atomic `install.json`. | 9 downloader tests, 3 download tests, 11 install tests, CLI round-trip test |
| A2 | High | The AI manifest listed models with `sha256: null`; nothing could download, verify or serve weights, so "local AI" was a schema. | Manifest schema 2 pins two real Hugging Face files (size + SHA-256), adds a licence gate for non-Apache weights, `ai pull` uses the shared downloader, `ai serve` supervises `llama-server` with a health deadline and log tail. | Real 1.0 GiB pull resumed from 84.6 MiB and matched the pin; `llama-server` v8681 answered `/health` |
| A3 | High | Windows and macOS compiled as enum values only; no provider existed. Any claim of multi-platform support would have been false. | Added fixture-tested adapters on the shared `exec`/`json` HAL. Unsupported sensors are reported as `NOT_AVAILABLE`, never guessed. Both are labelled `IMPLEMENTED_NOT_VERIFIED`. | 18 Windows fixture tests, 15 macOS fixture tests, workspace build |
| A4 | High | No package, SBOM or signing step existed. The release workflow built tarballs and explicitly called them unsigned. | Added Linux packaging (tar.gz, deb, rpm, CycloneDX SBOM, checksums; two runs byte-identical), a manifest generator that hashes the real artifacts, `update sign`, and a release workflow that signs, verifies and deletes the key. | `dpkg-deb -c`, `rpm -qlp`, two-run hash comparison, `sha256sum --check`, local sign → verify → check run |
| A5 | Medium | The model call timed out at 120 s. On the aarch64 test host a 2,238-token prompt plus generation takes several minutes, so a healthy server was reported as a transport failure. | `ai compose --timeout` (default 900 s) and a transport error that now includes the cause chain (reqwest alone prints "error sending request"). | Reproduced at 2m0s; see A6 for the follow-on |
| A6 | Medium | The system prompt asked for structure but never bounded the section count. The validator rejects more than 8 sections, so a model that wrote 9 was rejected twice and fell back. | Prompt now asks for exactly five sections, eight hard maximum, ≤ 900 words, and the repair message repeats the bound. | Prompt review; re-run recorded in the AI architecture document |
| A7 | Medium | `ai.yml` asserted `len(data) >= 3` on a JSON object, not its `models` array. It would pass on any three-key object and never checked that hashes were pinned. | The check now requires schema 2, at least two models, and a 64-hex SHA-256 on every entry. | Workflow diff |
| A8 | Medium | `cargo audit` would fail on RUSTSEC-2026-0543 even though `deny.toml` documents the exception, because `cargo audit` does not read `deny.toml`. | Added `.cargo/audit.toml` with the same single ignore and the reason. | File present; advisory rationale in `SECURITY_AUDIT.md` F13 |
| A9 | Medium | The release workflow could label a `0.2.0` binary as `0.3.0` when dispatched with a new version input. | The workflow now fails unless `devicelab --version` equals the requested version. | `release.yml` step |
| A10 | Medium | The secret-scan job could not run on schedule: with empty base and head the upstream action emits `--since-commit --branch`, and trufflehog 3.100.1 exits 1. An earlier audit also misread the action's echoed script as a skip; CI logs show push ranges were scanned. | The job now calls the pinned `ghcr.io/trufflesecurity/trufflehog:3.100.1` image directly: pull requests scan base..head, pushes and the weekly schedule scan the full history. The job does not pass `--only-verified` because a synthetic-credential fixture showed that mode reporting `unverified_secrets: 1` (exit 183) while the verified-only run exits 0. A local full-history scan at `d8eb6dc` (21 commits, 732 chunks, 2,060,711 bytes) found 0 verified and 0 unverified secrets; the PR-shaped invocation scanned 3 chunks / 782 bytes. | `security.yml`; local scan output; CI run logs |
| A11 | Low | New CLI code failed `clippy -D warnings`: 9 arguments in `update_download`/`update_install`, manual checked division in progress reporting. | Introduced `SignedSource` and `ReleaseRequest`; replaced the division with `checked_div().unwrap_or(0)`. | `cargo clippy --workspace --all-targets --locked -- -D warnings` clean |
| A12 | Low | `appimagetool` is absent, so the AppImage path was written but never executed. | The packaging script skips it with a reason and CI only builds it when the tool exists; no AppImage is claimed. | `docs/PACKAGING.md` |
| A14 | Medium | A model answer that was valid prose but invalid JSON was raised as an `InvalidJson` transport error, so the repair attempt never ran. A real run returned a UUID-shaped field with a leading word and the whole compose fell back after one attempt. | `request_once` now returns `Attempt::Malformed { error, raw }`; the compose loop appends the raw answer and a parse-error repair prompt, then gives the model a second attempt. | Unit test `malformed_json_is_repaired_on_the_second_attempt`; the recorded model run rejected attempt 1 and accepted attempt 2 as `source: model` |
| A15 | Low | `cargo doc` emitted `unresolved link to must_use`; `#[must_use]` had been appended to the doc comment and no attribute was attached. | Put `#[must_use]` on `parse_asound_cards`. No runtime change. | Baseline `cargo doc` warning; post-fix `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` clean; full workspace tests |
| A13 | Low | Documentation described 0.2.0 as verify-only ("no downloader or installer", "no SBOM", "secret scan skips"). | `STATUS.md`, `KNOWN-LIMITATIONS.md`, `UPDATE_SYSTEM.md`, `AI_ARCHITECTURE.md` and the README are rewritten against the 0.3.0 tree; remaining gaps stay listed. | Docs diff |

### Open, with reason

| ID | Severity | Finding | Status |
|---|---|---|---|
| B1 | High | No production release key is pinned (`trust.json` has `public_key: null`). | **BLOCKED_WITH_REASON**: the key must be generated and held by the owner offline. Code fails closed; the release job refuses to produce an unsigned "release". |
| B2 | High | Windows and macOS adapters have never run on real hardware. | **IMPLEMENTED_NOT_VERIFIED**: fixture-tested parsers only. No installer is shipped. |
| B3 | Medium | No validation on reference hardware beyond one aarch64 PRoot container. | Remains open; the recorded runs are in `STATUS.md`. |
| B4 | Medium | No fuzzing targets for report JSON, SMART JSON, DMI strings or manifests. | **NOT_IMPLEMENTED**, listed as a limitation. |
| B5 | Medium | `chrono` is unmaintained (RUSTSEC-2026-0543), no maintained release, no known vulnerability. | Accepted with a single documented ignore; migration would change the serialized timestamp format. |
| B6 | Medium | The console has no authentication and is loopback-only. | Documented; `api_server::serve` refuses a non-loopback bind itself, with the CLI guard kept for an earlier message. The CSP needs no inline exemption (assets are external), and stored report HTML is served under a `sandbox` policy. |
| B7 | Medium | Only one viewport (1440×940) has real screenshots; no screen-reader session or automated axe run. | Documented in `KNOWN-LIMITATIONS.md`. |
| B8 | Low | No reproducible-build comparison, no performance budget test. | Packaging is now compared: two runs at `24f0538` produced byte-identical artifacts. A rebuilt-binary comparison and a performance budget remain open. |

## What was checked and found sound

- **No `unsafe` code.** The workspace forbids it at the crate level.
- **No committed secret.** The release key path only ever reads a file; the
  workflow writes the secret to a temporary file with mode 600 and removes it
  in a trap. The throwaway key used for the local proof was deleted.
- **No fake PASS path.** Simulation runs carry `simulation: true`; a test that
  cannot read its source is `NOT_AVAILABLE` with the OS error recorded. The
  Windows/macOS adapters report unsupported sensors rather than zero.
- **License and attribution intact.** Apache-2.0, `NOTICE`, `TRADEMARKS.md` and
  the ZeidexSoft metadata are unchanged; no "Patent Pending" claim was added.
- **Path confinement.** API report serving and the installer both reject
  traversal; both have tests.
- **Strict CSP.** The console has no inline handlers or inline styles; dynamic
  gauge values are set through CSSOM, keeping the policy enforceable.
- **Pinned CI actions.** All 33 `uses:` references pin full commit SHAs;
  `dtolnay/rust-toolchain` is a composite action whose `toolchain` input is
  mandatory, so it pins a master commit and passes `toolchain: stable`, and
  Syft is pinned to v1.57.2. No moving tag remains, `actionlint` 1.7.12 is
  clean, and every workflow keeps `permissions: contents: read`.

## How to reproduce the verification

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked -p devicelab-cli --bin devicelab
scripts/package/package-linux.sh --out dist
dpkg-deb -c dist/*.deb
rpm -qlp dist/*.rpm
(cd dist && sha256sum --check SHA256SUMS)
```

The command output behind the release claims is recorded in
[../release/FINAL_IMPLEMENTATION_REPORT.md](../release/FINAL_IMPLEMENTATION_REPORT.md).
