# Security review

Date: 2026-12-09. Head at the time of review: `12e0dcc`.

> **This is an internal engineering review of DeviceLab's own source. It is not
> an independent penetration test, not a third-party audit, and not a security
> certification.** No external reviewer, fuzzer, or red team was involved.
> `docs/KNOWN-LIMITATIONS.md` records that fuzzing, adversarial archive testing,
> and independent review are `NOT_IMPLEMENTED`. Everything below was read from
> source or executed locally; nothing is inferred.

## Method

1. Enumerated every crate, adapter, workflow, script and document.
2. Read the security-relevant paths end to end: update verification, download,
   archive extraction, install staging, path/symlink handling, API binding and
   request validation, report rendering, plugin verification, AI model
   acquisition, database access, console isolation.
3. Ran the local gate (`cargo fmt`, `cargo clippy -D warnings`,
   `cargo test --workspace --locked`, `cargo doc -D warnings`,
   `scripts/check-docs.py`) and the real CLI (detect, run, verify, report
   signing, update keygen/sign/install/rollback history with throwaway keys).
4. Reproduced defects before fixing them and recorded the reproduction.

## Threat model, briefly

| Attacker | Capability | What stops them today |
|---|---|---|
| Local process on the same machine | Reads the loopback console while it runs | Only read-only console content; no authentication, so this is **not** defended — the console must not be exposed (documented R9). |
| Malicious release artifact | Publishes a manifest + archive hosted anywhere | Ed25519 signature verified over the exact manifest bytes **before parsing**; SHA-256 + byte length per artifact; channel and `minimum_from` floors; fail closed with no pinned key. |
| Malicious network / DNS | Answers a download request | Pinned SHA-256 over the whole file; `Content-Length` above the pin refused before the first byte is written; no `Content-Length` is served by a byte-by-byte streaming cap; HTTPS required except loopback fixtures; delete-on-mismatch. |
| Attacker with write access to the install directory | Places a symlink in `versions/` | **Fixed on 2026-12-09**: every destination component that already exists is checked and the archive is refused when one is a symlink. Before that fix, extraction wrote through it. |
| Malicious report content | A report is opened from the console | Stored HTML is served under `sandbox; default-src 'none'`; the console's own CSP has no `unsafe-inline`; console rendering uses `textContent`/`createElement`, not escaped `innerHTML`. |
| Malicious CSV content | A report is opened in a spreadsheet | Leading formula triggers (`=`, `+`, `-`, `@`, tab, CR and whitespace variants) are prefixed with `'`; ordinary negative numbers are preserved. |
| Malicious plugin manifest | A signed plugin is offered | Signature over the canonical manifest, API-version check, entrypoint SHA-256, and (new) signed capability declarations defaulting to grant-nothing. |

## Findings

Severity is internal judgement: **HIGH** means it can move data or code across
a trust boundary; **MEDIUM** means it can mislead a user or waste their time;
**LOW** is hygiene.

### Fixed in this branch

| ID | Severity | Finding | Status |
|---|---|---|---|
| SEC-04 | **HIGH** | Archive extraction wrote through a **pre-existing** symlink in the destination directory. The archive itself cannot carry links (each entry is refused), but the destination was never checked, so `versions/` write access became a write outside the install root. | **Fixed**, reproduced by a test that seeds the symlink and asserts the link target is untouched. `crates/update-engine/src/install.rs::reject_symlinked_path`. |
| SEC-05 | MEDIUM | `free_port()` returned a number and released the socket immediately, so another process could claim the port before `llama-server` bound it. Surfaced on CI as `a_reserved_port_is_usable` failing; a real `ai serve` could fail with an unexplained bind error. | **Fixed**; the reservation is held until after `spawn`. Verified over 12 consecutive runs. |
| SEC-06 | MEDIUM | A benchmark sample budget could expire before the first chunk and publish a `0.0` throughput, or abort the suite. | **Fixed**; one iteration guaranteed per worker, empty sample sets refused. |
| SEC-07 | MEDIUM | `physical.inspection` verdict mapping let an unresolved area report a pass, because the finding enum's declaration order put `Intact` above `Uncertain`. | **Fixed**; declaration order is now severity order and both the module and the built-in side pin it. |
| SEC-08 | LOW | `verify` described an unsigned report as verified when no publisher envelope was supplied. | **Fixed**; the unsiged path prints `publisher: UNSIGNED` and is never described as authentic. |
| SEC-09 | LOW | Publisher claim bytes were serialised in field order rather than canonically, so a valid signature could fail for a formatting reason. | **Fixed**; canonical serialisation, and the tamper test covers both refusals. |
| SEC-10 | LOW | Chart display rounded measured samples to one decimal, turning `78.25` into `78.2` and publishing a different number than the device reported. | **Fixed**; round-trip precision. |
| SEC-11 | MEDIUM | Update manifests and trust roots were parsed with no size bound, and a deeply nested document relied only on the deserialiser's recursion limit. | **Fixed**; `MAX_MANIFEST_BYTES` / `MAX_TRUST_BYTES` enforced before deserialisation, error text bounded so it cannot echo caller-controlled bytes. |
| SEC-12 | MEDIUM | The downloader accepted a `Content-Length` larger than the pinned byte total. | **Fixed**; refused before any body byte is written, and the streaming loop still caps byte-by-byte. |

### Open, with the external resource each needs

| ID | Severity | Finding | What is needed |
|---|---|---|---|
| SEC-01 | **HIGH** | No pinned production update key, and no publisher report key. The official update channel and report authenticity both fail closed until the owner pins a key. | Owner key generation + custody + rotation. Procedure written: `UPDATE_TRUST_ROOT_PROCEDURE.md`. |
| SEC-02 | **HIGH** | The console has **no authentication** and is loopback-only. Any local process can read it while it runs; a DNS-rebinding attack has not been tested. | An authentication design decision, and a rebinding test. Until then: keep it on loopback. |
| SEC-03 | **HIGH** | No fuzzing targets. Archive extraction, canonical JSON, report deserialisation and evidence verification are untested against malformed input except for hand-written cases. | `cargo-fuzz` targets and a campaign in CI. |
| SEC-13 | MEDIUM | The `check-then-use` window in path confinement is not fully closed: `safe_join` checks lexically and canonically, but a canonical check followed by an open is still a TOCTOU window on a mutable filesystem. | **Partly fixed 2026-12-09**: `devicelab_security::open_checked` and `create_new_checked` now resolve every component by opening it with `O_NOFOLLOW` (`O_DIRECTORY` for parents, `O_CREAT|O_EXCL` for the final file) using only `std`, so a planted symlink fails the open and the returned handle is what the caller uses. **Still open**: the callers themselves (`safe_join_existing` in the report/plugin paths) have not been migrated to the new functions, so the race remains where those callers open after checking. |
| SEC-14 | MEDIUM | Process supervision: spawned helpers are bounded by a timeout, but the process tree and its captured output are not capped the way the downloader now is. | A process-group kill and an output cap. |
| SEC-15 | MEDIUM | The PDF path invokes headless Chromium, which needs `--no-sandbox` in the environments where it runs. Report HTML is sandboxed separately. | A hardened renderer configuration, or the native PDF path extended for shaped scripts. |
| SEC-16 | MEDIUM | Plugin execution is not implemented, so there is no sandbox to review. Verification (signature, API version, entrypoint hash, capability declarations) exists. | A sandbox decision. `PLUGIN_SANDBOX_DESIGN.md` costs `wasmtime`/`wasmer`/`extism`/native isolation and defers them. |
| SEC-17 | MEDIUM | SQLite is not encrypted at rest; the audit and evidence chains detect silent edits but not a full rewrite by someone with write access. Report fingerprints are integrity, not authenticity. | A decision on SQLCipher or an encrypted container, and publisher report signing with a pinned key. |
| SEC-18 | LOW | Manifest replay: no signed expiry or monotonic counter. An old signed manifest can hide a newer release, but cannot force a downgrade or an install. | A manifest field, which is a schema change and therefore an owner decision. |
| SEC-19 | LOW | The evidence/report writer and reader share one codebase, so a bug in both could round-trip. The reader tests do use hand-built hostile archives as well as self-produced ones. | Independent implementations, or differential testing against another extractor. |
| SEC-20 | LOW | `chrono` `RUSTSEC-2026-0543`: unmaintained as a whole, no known vulnerability, single documented exception. | A migration to `jiff`/`time`, which changes the serialized timestamp format — owner decision. |

## Controls that are enforced in code today

Verified by reading the source and by tests that exercise them:

- **Loopback only.** `api_server::serve` and the CLI both refuse a non-loopback
  bind; a test asserts the refusal, and the console was checked against a
  network bind with the release binary.
- **`Host` and `Origin`.** Exact loopback host allowlist plus bound-address
  hosts; same-origin `Origin` when the header is present; invalid values get
  `403`. Defence in depth, not authentication.
- **CSP.** `script-src 'self'; style-src 'self'`, no `unsafe-inline`, no remote
  assets; stored report HTML gets `sandbox; default-src 'none'`.
- **No unsafe code.** Workspace lint `unsafe_code = "forbid"`.
- **Console rendering.** `document.createElement` + `textContent` +
  `replaceChildren`; a SonarCloud `S5696` DOM-XSS finding was remediated this
  way rather than with escaped `innerHTML`.
- **CSV formula neutralisation** with negative numbers preserved.
- **Download integrity.** `.part` resume, pinned length and SHA-256, delete on
  mismatch, HTTPS except loopback fixtures.
- **Archive guards.** No absolute paths, no `..`, no links or devices in the
  archive, entry and expansion caps, required root binary, and now the
  destination symlink check.
- **Update verification.** Signature over exact manifest bytes before parsing,
  channels, `minimum_from`, artifact hash + length, fail closed without a key.
- **Secrets hygiene.** No private key, token or credential in the repository;
  `error_messages_never_print_secret_material` asserts the update error text
  cannot echo a seed or a key; the release workflow shreds its temp key and runs
  `workflow_dispatch`-only.
- **CI hygiene.** Full-SHA action pins, read-only token permissions, concurrency
  controls, secret scan over PR diffs and full history, dependency + licence
  audit, SBOM, package verification that reads full producer output instead of
  `grep -q` under `pipefail`.
- **Redaction.** Serial numbers are redacted to `****` + last four before a
  database insert; MAC addresses are never collected by the Linux adapter.

## What this review did not do

- No external penetration test, no fuzzing, no `cargo-mutants`, no CodeQL or
  Semgrep run against this repository (CI runs static analysis through SonarCloud,
  which is not a security certification).
- No DNS-rebinding attempt against the console.
- No test on real Windows or macOS hardware, on any Android/iOS device, or on a
  second Linux machine. Compile checks are compilation evidence only.
- No review of the operator's `llama-server` build, of model weights, or of any
  hardware driver behaviour.
- No confirmation that any licence position here is legally correct.

## Where the detail lives

- Threat model: `THREAT_MODEL.md`
- Open remediation items: `REMEDIATION_TRACKER.md`
- Plugin/sandbox decision: `PLUGIN_SANDBOX_DESIGN.md`
- Key procedure: `UPDATE_TRUST_ROOT_PROCEDURE.md`
- Dependencies and licences: `../THIRD_PARTY_LICENSE_REVIEW.md`
- Full limitations: `../KNOWN-LIMITATIONS.md`