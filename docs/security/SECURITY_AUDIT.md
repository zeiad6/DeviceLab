# Security audit (internal)

Date: 2026-12-07, updated 2026-12-08 after the first CI runs and the 0.3.0
hardening pass. Target: release `0.3.0`. This is a source-level review by the project author. It is **not** an independent penetration test, and no third
party has reviewed this code.

## Scope

In scope:

- the CLI and its file outputs;
- the local HTTP console and its embedded SPA;
- SQLite persistence and the audit chain;
- report and update integrity;
- plugin signature verification;
- the optional AI composition path;
- dependency and CI posture.

Out of scope: the operating system, the Rust toolchain, llama.cpp or any model
server the operator runs, network infrastructure, and physical security.

## Assets and trust boundaries

| Asset | Boundary |
|---|---|
| Report contents (hardware identity, findings) | local files; shared only by the operator |
| SQLite database | local file; OS permissions only |
| Report fingerprint and evidence chain | integrity within one file set |
| Update manifest and artifacts | untrusted until an Ed25519 signature verifies |
| Plugin manifest and entrypoint | untrusted until signature, hash and API version verify |
| Console API | loopback only; no authentication |
| AI evidence package | leaves the process only when a model endpoint is configured |

The tool is local-first. There is no server component that listens on a public
interface, no telemetry, and no automatic upload.

## Method

1. Read every public entry point (CLI commands, HTTP handlers, file readers).
2. Trace untrusted input: paths, report files, manifests, signatures, HTTP
   query/path parameters, localisation codes.
3. Check the corresponding tests and add tests where a claim had none (the
   update verifier and the same-length artifact tamper case were added in this
   cycle).
4. Run the workspace suite and the operational update demo.
5. Record every failure encountered in the error memory database.

Limits of the method: no fuzzing, no taint analysis tool, no dynamic
instrumentation, no attempt to exploit a running service.

## Controls in place

| Control | Implementation | Evidence |
|---|---|---|
| Path traversal prevention | lexical `safe_join` + canonical `safe_join_existing` | 9 security tests |
| HTTP report path confinement | canonicalise root and file, require `starts_with(root)` | api-server tests |
| Filename sanitisation | `sanitize_filename` | security tests |
| Serial/MAC redaction | `redact_serial` before DB insert; MAC never collected | CLI e2e test asserts `****` |
| SQL injection | rusqlite parameter binding; the one interpolated table name is checked against a fixed allow-list | code review, DB tests including `devices; DROP TABLE devices` |
| XSS in reports | HTML/CSV escaping with tests | reporting tests |
| Browser hardening | CSP, `nosniff`, `no-referrer`, `X-Frame-Options: DENY`, `no-store` on downloads | middleware in api-server |
| Loopback binding | CLI refuses a non-loopback `--bind` | `serve` guard |
| Evidence integrity | SHA-256 per payload, hash chain | evidence tests |
| Report integrity | canonical-JSON fingerprint + `verify` | CLI tamper test |
| Audit trail | hash-chained `audit_logs` | DB test |
| Plugin trust | Ed25519, API version, entrypoint hash | 8 plugin tests |
| Update trust | signature before parse, SHA-256 + length, HTTPS-only, channel gating | 12 update tests + OpenSSL demo |
| Fail-closed updates | no pinned key → exit 2, no silent acceptance | CLI test |
| Memory safety | `unsafe_code = "forbid"` workspace lint | `Cargo.toml` |
| Dependency policy | `deny.toml` (advisories, licences, sources, wildcards) | `cargo-deny` 0.22.3 (released binary) passes locally and in CI; one unmaintained advisory ignored by design (F13) |
| No secrets in the repository | no key material; trust root is `null`; secret-scan workflow | `trust.json`, workflow |
| CI action integrity | every action pinned by full commit SHA; `toolchain: stable` supplied explicitly for `dtolnay/rust-toolchain`; Syft pinned to v1.57.2 | 33 `uses:` references, `actionlint` 1.7.12, refs resolved through the GitHub API |

## Findings

Severity reflects impact in the intended local, single-operator deployment.

| # | Finding | Severity | Status |
|---|---|---|---|
| F1 | The console was one inline HTML file, so the CSP needed `'unsafe-inline'` for scripts and styles. | Low | **Closed in 0.3.0.** `index.html` loads external `/app.css` and `/app.js`; the policy is `script-src 'self'; style-src 'self'` with no inline exemption, asserted by `security_headers_are_present`. |
| F2 | Loopback enforcement lived in the CLI `serve` guard only, not in `api_server::serve`, so a library caller could bind `0.0.0.0`. | Low | **Closed in 0.3.0.** `api_server::serve` now returns `ApiError::NonLoopback` before binding for any non-loopback address; `serve_refuses_to_bind_a_network_address` covers IPv4 and IPv6 wildcards, and the CLI keeps its own guard for a message before a listener is attempted. |
| F3 | The console has no authentication. | Informational | By design for a read-only loopback tool; must not be exposed |
| F4 | A report HTML file served with `Content-Disposition: inline` shares the console origin, so a malicious file in the reports directory could script it. | Low | **Closed in 0.3.0.** Stored HTML is served under `Content-Security-Policy: sandbox; default-src 'none'; style-src 'unsafe-inline'` with `img-src`/`font-src` limited to `data:`. A test asserts the header, and a headless Chromium run confirmed that a `<script>` inside a report does not execute. |
| F5 | Database and reports are not encrypted at rest. | Medium | Accepted; rely on OS permissions or full-disk encryption. No SQLCipher integration |
| F6 | Report fingerprints detect edits but not forgery: anyone who rewrites the whole report can recompute them. | Medium | Accepted; publisher signing is a separate, unimplemented feature. The update verifier does not sign reports |
| F7 | The AI path can send the evidence package to any configured endpoint. | Medium | Operator-controlled and documented; default is localhost; `--no-model` avoids all egress. No allow-list of endpoints |
| F8 | Update manifests can be replayed: there is no signed expiry or monotonic counter. | Low | An old signed manifest can hide a newer release but cannot force an install; `check` never downgrades |
| F9 | The secret-scan job could not scan on schedule, and an earlier audit misread the action's echoed script as a skip. | Low | **Fixed in 0.3.0; Actions run unobserved.** The upstream action emits `--since-commit --branch` when both refs are empty, and trufflehog 3.100.1 exits 1 with `expected argument for flag '--since-commit'` (reproduced locally). The job now calls the pinned `ghcr.io/trufflesecurity/trufflehog:3.100.1` image directly: PRs scan base..head, pushes and the weekly schedule scan the full history. The workflow no longer passes `--only-verified`: a fixture repository with a synthetic `ghp_...` token and `AKIA...` key reported `unverified_secrets: 1` and exit 183 by default, while the verified-only run exited 0 and reported nothing, so the filter would hide revoked or unverifiable credentials. Local full-history scan at `d8eb6dc` (21 commits): 732 chunks, 2,060,711 bytes, 0 verified and 0 unverified secrets, exit 0; the exact PR invocation (`--since-commit 11b56ad --branch d8eb6dc`) scanned 3 chunks and 782 bytes. Both modes agree on this repository, so dropping the flag costs no known false positives. CI run logs for the earlier workflow show push ranges were scanned (12, 9 and 97 chunks, 0 secrets), so the echoed string was not a skip; the schedule path was the real defect. The first run of the new job needs a push |
| F10 | Plugins are verified but never executed, so there is no sandbox to assess. | Informational | Execution is not implemented; nothing to exploit |
| F11 | `cargo-deny` was not installed on the validation host at review time, so the advisory database had not been queried there. | Low | Closed for 0.2.0: `cargo-deny` 0.22.3 was run against this lock file and `cargo-audit` 0.23.0 ran in CI; no vulnerabilities were reported. The one unmaintained advisory is F13 |
| F12 | Console responses are gzip-compressed; a future page reflecting secrets could enable compression side channels. | Informational | No secrets are rendered; local-only service |
| F13 | `chrono` is unmaintained as a whole (RUSTSEC-2026-0543); there is no maintained release and no safe upgrade. | Low | Accepted for 0.2.0: no known vulnerability, and replacing the timestamp type would change the serialized report format that stored reports depend on. Ignored explicitly in `deny.toml`; migration to `jiff` or `time` is the documented follow-up |
| F14 | Every workflow action used a moving tag (`actions/checkout@v4`, `dtolnay/rust-toolchain@stable`, `Swatinem/rust-cache@v2`, `anchore/sbom-action/download-syft@v0`), so a retargeted tag could run unreviewed code with the repository token. | Low | **Closed in 0.3.0; Actions run unobserved.** All 33 `uses:` references now pin a full 40-hex commit: checkout v4.4.0, rust-cache v2.9.3, upload-artifact v4.6.2, download-artifact v4.3.0, setup-python v5.6.0 and anchore v0.24.4. `dtolnay/rust-toolchain` is a composite action whose `toolchain` input is mandatory, so it pins a commit inside master history (as its README requires) and passes `toolchain: stable`; pinning the `stable` head would have failed the run and that commit is not in master history. The `v0` ref was 123 commits behind v0.24.4, whose embedded Syft is v1.57.2, matching the locally verified generator; `syft-version: v1.57.2` is explicit. Workflows keep `permissions: contents: read`, no moving tag remains, `actionlint` 1.7.12 is clean, and `.github/dependabot.yml` requests weekly grouped action updates (`master` SHA refreshed manually). `actions/checkout` stays on v4.4.0 because v5-v7 are unobserved majors and the Node 20 annotation is a warning, not a failure. The pins still need one observed Actions run. |

No critical or high findings were identified in this review. That is not a
guarantee: the review was not adversarial beyond the author's own attempts.

## Threat model summary

| Threat | Result |
|---|---|
| Malicious report opened in a browser | Generated HTML is escaped; stored report HTML is served under `sandbox; default-src 'none'`, so a hand-crafted file cannot script the console origin (F4) |
| Malicious manifest or artifact | signature and hash checks; fail closed without a key |
| Malicious plugin | signature, hash and API version checked; not executed |
| Local attacker reading the database | possible with file access; no encryption (F5) |
| Local attacker on loopback | can read the read-only console (F3) |
| Remote attacker | no listening public interface; `api_server::serve` refuses a non-loopback bind (F2) |
| Prompt injection through report strings | model has no tools and cannot change deterministic fields; ids and percentages validated |
| Supply-chain compromise | pinned lockfile, `deny.toml`, `--locked` builds; the packaging script emits a CycloneDX SBOM |
| Stolen release key | defeats update verification; custody is procedural (see `docs/UPDATE_SYSTEM.md`) |

## Recommendations, in order

1. ~~Add a nonce-based CSP and move the UI to an external bundle (F1).~~
   Closed in 0.3.0: the UI is external files and the CSP has no inline
   exemption.
2. ~~Enforce loopback inside `api_server::serve`, not only the CLI (F2).~~
   Closed in 0.3.0: the library refuses non-loopback addresses itself.
3. ~~Serve report files as `attachment`, or from a separate origin (F4).~~
   Closed in 0.3.0 with a `sandbox` policy that keeps reports viewable.
4. ~~Produce an SBOM.~~ Done: `scripts/package/package-linux.sh` writes a
   CycloneDX SBOM. `cargo-deny` and `cargo-audit` run in CI and pass (F11);
   ~~give the secret scan a base ref so it actually scans (F9)~~ — the job now
   runs the pinned scanner directly and scans full history on push and
   schedule.
5. Decide on encryption at rest: document OS-level guidance or integrate
   SQLCipher (F5).
6. If reports leave the machine, add publisher signing (F6); until then the
   fingerprint is integrity, not authenticity.
7. Add a signed expiry or version floor to update manifests (F8).
8. Commission an independent review before a 1.0 release.

## Reproduction

```bash
cargo test --workspace
cargo test -p devicelab-security
cargo test -p devicelab-update-engine
cargo test -p devicelab-api-server
cargo run -p devicelab-cli -- update trust
```

The update demo used a throwaway OpenSSL key; the same-length tamper case
returned exit 3 with a hash mismatch. No real device data was used in this
audit.
