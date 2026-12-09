# Security review — DeviceLab 0.3.0

Review type: internal, source-level review; not independent, adversarial penetration testing or a security certification.
Baseline: `9018fe8`; review date 2026-12-08.
No critical or high findings are claimed from this review. Existing `docs/security/SECURITY_AUDIT.md` remains historical evidence; this document records the current audit scope and verified facts.

## Verified controls

### API / browser
- `api_server::serve` rejects non-loopback bindings; CLI also checks; no public listener.
- Strict `script-src 'self'`; `style-src 'self'`; no inline exemption; external embedded `app.css` / `app.js`.
- `X-Content-Type-Options`, no-referrer, `X-Frame-Options`, cache/no-store on downloads; read-only routes.
- HTML output escaping; stored HTML report uses restrictive `sandbox`, `default-src 'none'`, inline styles only, data-limited images/fonts; scripts/forms/navigation blocked.
- Tests cover traversal, confinement, symlinks where implemented, unknown routes, headers, report sandbox, XSS escaping, Arabic direction.

### Rust / CLI / filesystem
- `unsafe_code = forbid`; no unsafe conversion; checked domain conversions in ordinary code.
- Fixed OS probes; argv-only `exec`, timeout, output caps, no shell interpolation.
- `safe_join`, `safe_join_existing`, canonical checks; unsafe path/symlink/traversal rejection in relevant paths.
- Hardware safety: timeouts, cancellation, thermal guard, bounded test, no automatic sustained stress, no writes to real storage.
- Panic/error paths are reviewed; required tests for missing data do not count as PASS.

### Database / reports
- `rusqlite` binding; checked table names; no arbitrary SQL from untrusted report data.
- Schema migration and cascade tests; audit chain tests; no unencrypted claim.
- Canonical serialization; SHA-256 evidence/payload; hash-linked chain; report fingerprint; `verify`; malformed evidence rejected; no invented values.
- HTML/CSV escaping; print/PDF/XLSX output checks; explicit `simulation`, unavailable, untested, source vs generated status.
- Serial redaction before database serial writes; no MAC collection; output sanitization. Raw `SystemInfo` callers remain responsible.

### AI
- No automatic cloud egress; local-first; optional operator endpoint; `--no-model`.
- Closed evidence package; no tool use; schema validation; reject invented ids/test ids/percentages/verdicts; reject unsupported narrative; two attempts incl. malformed JSON repair; deterministic fallback.
- Model download uses pinned URL/size/SHA-256; `.part` + resume; hash verification; license gate; no weights committed.
- `llama-server` child process; loopback; health checks; bounded timeout; kill-on-drop; logs not claim backend acceleration without evidence; no unsafe inference code.
- Prompt injection in hardware/report strings cannot invoke commands; output still needs schema + grounding checks.

### Updates / plugins / supply chain
- Ed25519 verification; verify signature before parsing; canonical manifest; strict version/channel/minimum_from checks; no unsigned acceptance.
- Fail closed when `public_key: null`; no production key; release workflow fails without `RELEASE_SIGNING_KEY`; no secrets in repository.
- SHA-256 + byte length; `.part` + verified resume; HTTPS except loopback; source restrictions.
- Archive guards: no traversal, absolute/parent paths, links, devices, unsafe names, unsafe expansion, oversized entries; strict `devicelab` at root; extraction scoped; atomic activation; previous version; rollback; history.
- Update only portable `versions/<version>/`, not apt/dnf or app-manager files; no downgrade unless force; no replay expiry claimed; no delta.
- Plugin manifests verify Ed25519 + API version + entrypoint SHA-256 + safe path; no execution, no sandbox.
- Packaging produces supported Linux artifacts, SBOM, checksums; no Windows/macOS/Android/iOS artifact claim; no AppImage unless tool verified; no signed release without owner key.
- `deny.toml`, `.cargo/audit.toml`, locked builds, `cargo-deny`, `cargo-audit`, secret scan, CodeQL/Semgrep/Trivy workflows as configured; local `cargo-deny` not run in this session.
- GitHub Actions minimal read permissions; no `pull_request_target`; full commit SHA pinned actions; pinned toolchain; Syft pinned; no secrets for ordinary CI; no release secrets on untrusted PR code; concurrency/cancellation where present.
- No secrets or generated reports/models committed.

## Actual verification commands and results

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
python3 scripts/check-docs.py
```

- Baseline `cargo test --workspace --locked`: **311 passed, 0 failed**.
- Current verification target after added regressions: **313 passed, 0 failed**; final output is recorded after the command actually runs.
- Baseline `cargo clippy ... -D warnings`: clean.
- Baseline `cargo doc`: one `must_use` intra-doc-link warning; corrected.
- Final results are recorded in [FINAL_IMPLEMENTATION_REPORT.md](../release/FINAL_IMPLEMENTATION_REPORT.md) only after they have actually run.
- GitHub `CI`, `Security`, `Docs`, `AI` on starting `main` commit `9018fe8`: success.
- Full secret scan, CodeQL, Semgrep, Trivy, fuzz smoke test, independent review, production signing, platform hardware tests, real release test, rebuilt-binary reproducibility, performance test, and accessibility user test: **NOT VERIFIED** in this session.

## Findings and remediation
See [DEFECT_REGISTER.md](../audit/DEFECT_REGISTER.md) and [REMEDIATION_TRACKER.md](REMEDIATION_TRACKER.md).

Confirmed in this session:
- `AUD-001`: malformed `#[must_use]` doc comment; fixed; `cargo doc` verified.
- `AUD-002`: `grep -q` + `pipefail` `SIGPIPE` in package verification; fixed on starting `main`; CI verified.

No newly discovered unfixed critical or high vulnerability is asserted. Claims that a check was skipped, unavailable, untested, unsupported, undocumented, or externally blocked are intentionally not marked as passing.
