# Threat model

Status: internal source-level threat model for DeviceLab `0.3.0`; not an independent penetration test or a security certification.
Snapshot: `9018fe8`; audit branch `engineering/devicelab-complete-audit`; date 2026-12-08.

## Product boundary

DeviceLab is a local, single-operator hardware-inspection tool. The shipped console is an **axum** server bound only to loopback, serving three embedded files and read-only hardware/database reports. The CLI can read local hardware interfaces, write reports, read/write its own SQLite database, download pinned AI model files, launch an operator-supplied `llama-server`, verify plugin manifests, verify/download/install signed updates, and invoke fixed operating-system probes. It does not expose a public service, telemetry, cloud upload, or arbitrary remote-command endpoint.

Core scoring and diagnostics are deterministic. Optional AI can only compose prose over a closed evidence package; it cannot create measurements, change PASS/FAIL, invent evidence ids, or override deterministic findings. Unsupported, inaccessible, malformed, stale or untested data is explicitly `NOT_AVAILABLE`, `NOT_TESTED`, `UNSUPPORTED`, `WARNING`, `FAIL`, `INCONCLUSIVE`, or another documented non-pass state, not a successful measurement. Simulation is explicitly labelled.

## Protected assets

- Hardware and device identity; serials/MAC data must not leak unnecessarily.
- Hash-linked evidence and report fingerprints; report integrity, accuracy, coverage and confidence.
- Local SQLite records and reports; audit log chain.
- Console/API availability and loopback-only binding; browser origin and report sandbox.
- Downloadable AI model files; pinned size/SHA-256, source, license acceptance; `llama-server` process boundary.
- Update manifests/artifacts; Ed25519 trust root; `minimum_from`, channels, version checks; SHA-256 + length; safe archive extraction; atomic `install.json`; previous-version retention; rollback.
- Plugin manifests and entrypoints; Ed25519, API version, SHA-256; **no plugin execution**.
- Secrets: no private keys, tokens, credentials, generated local data, model weights, or production signing keys in source control or logs.
- Release artifacts; checksums, SBOM, reproducible packaging where verified; signed release only after owner-approved production key.

## Trust boundaries and actors

| Boundary | Untrusted / lower-trust input | Trusted side | Existing controls |
|---|---|---|---|
| Hardware / OS | sensor output, DMI/procfs/sysfs, OS error text, locale, malformed vendor output, hotplug, permissions | parser + domain model | argv-only `exec`, no shell, timeouts, output caps, `NOT_AVAILABLE`, explicit error, honest unknown; tested fixture parsers; no unsafe Rust |
| Browser console | URL path/query, local process requests, DOM/user input, report content, mixed-direction text, locale | axum + embedded console | loopback-only, read-only API, safe `fetch`, escaped rendering, strict `script-src 'self'`, `style-src 'self'`, `nosniff`, no-referrer, frame deny, no-store downloads, sandbox for stored HTML reports, output escaping |
| CLI | user-supplied output paths, report reads, update source, model endpoint/model selection, locale | CLI + filesystem guards | safe joins / canonical confinement, symlink refusal where implemented, no shell interpolation, hardware safety/timeouts/cancellation, `DL-E-*`, redaction before DB serial writes |
| Reports | malicious HTML/CSV/PDF/XLSX content, evidence payload edits, fingerprint rewrite, huge reports | verifier + viewers | canonical JSON, SHA-256, hash chain, payload re-hash, schema/status checks, HTML escaping, sandboxed HTML, print layouts; publisher authenticity not claimed |
| SQLite | local write access, malformed rows, migration state, SQL injection attempts | `rusqlite` + schema | parameterized queries, checked table allow-list, migrations/transactions, local OS permissions; no encryption |
| AI | malicious source strings, prompt injection, malformed/schema-invalid output, invented ids/percentages/verdicts, slow/unreachable server, model-file tampering | schema validator + deterministic fallback | closed evidence package; no tools; strict schema; ids/percentage/verdict checks; source-vs-generated separation; second repair attempt; deterministic fallback; local-first; `--no-model`; optional non-local endpoint requires operator choice; no secret forwarding |
| Downloader | HTTP responses, redirects, ranges, corrupt/truncated/oversized content, checksum mismatch, URL confusion | shared `devicelab-downloader` | HTTPS except loopback; pinned size + SHA-256; `.part`; resume; range restart; delete on mismatch; refuse unsafe existing file; size bounds |
| Updates | malicious manifest/artifact, bad signature, replay, downgrade, traversal, symlinks, links/devices, expansion bomb, unsafe path, version confusion | `devicelab-update-engine` | fail closed without production key; verify signature before parse; strict schema/channels; semver checks; `minimum_from`; SHA-256 + length; strict safe extraction; caps; no overwrites outside version dir; atomic `install.json`; previous version retained; rollback; no package-manager replacement; no delta |
| Plugins | malicious manifest, forged signature, entrypoint replacement, incompatible API, path escape | `devicelab-plugin-api` | canonical verification, API version, Ed25519, SHA-256, safe path checks, reject unsafe; **not executed**; no sandbox claim |
| CI / release | malicious PRs, compromised action tags, secrets in logs, artifact tampering, version mismatch, unsigned output, poisoned cache | GitHub Actions + release scripts | minimal `permissions`, full-SHA pinned actions, no `pull_request_target`, no untrusted checkout execution with secrets, `--locked`, secret scan, advisories, license, SBOM, checksums, signature verification, version checks, key removed; no production key |
| Operator environment | shell environment, filesystem permissions, other local processes, local AI server, llama.cpp, model source | operator | loopback, no remote exposure, document key custody, no secrets in repo, no global replacement; no protection against an already-compromised OS/account |

## STRIDE analysis

### Spoofing
- Report/hardware values can be forged by a local process or malicious hardware vendor; verification detects later edits, not truthfulness at acquisition. No publisher authenticity for reports.
- Update/plugin/release artifacts require cryptographic verification; production update key is not pinned.
- No remote user identity because no remote or authenticated multi-user service exists. Loopback does not authenticate which local process sent a request.

### Tampering
- Evidence and report checks recompute hashes/fingerprints; chain reordering/removal/editing/payload invalidation tested. A complete rewrite can recompute unkeyed hashes; no independent timestamp or signing.
- SQLite relies on OS file permissions; no database encryption; local attacker with write access can damage data. Application audit chain does not prevent full rewrite by file owner.
- Safe path checks reduce traversal/symlink issues; local attacker controlling filesystem races remains a residual risk unless a specific check closes it; no independent race review.
- Update artifact tampering fails signature/hash checks; `install.json` writes are atomic; rollback uses retained verified previous version.

### Repudiation
- Local `audit_logs` is hash chained; report provenance records what was run; simulator labelled; actual hardware values are distinguished from generated narrative.
- No external attestation, trusted timestamp, operator identity, or immutable remote audit store.

### Information disclosure
- Console is read-only but any local process can read it while it runs; no remote binding.
- Hardware serials are redacted before DB insert where implemented; CLI users must avoid publishing raw `SystemInfo`; reports can contain device identity and local findings and are shared only by operator.
- Logs must not contain secrets/keys/tokens or unredacted unit/environment data. AI endpoint receives evidence package; no automatic cloud upload; non-local endpoint choice can send evidence.
- Stored HTML reports are sandboxed; CSP; output escaping. No encryption at rest.

### Denial of service
- Hardware probes have timeouts, output caps, cancellation, thermal guard; diagnostic tests have safety bounds; no automatic sustained stress test; storage write requires explicit permission.
- Downloads have size/expansion caps; AI has timeout and bounded output; update archive has entry/size caps; process supervision kills child on drop; console payload limits depend on deployment but loopback only.
- SQLite local resource exhaustion remains possible for local user; no query timeouts independent of OS. No public rate limiting because no remote service.
- Panic-DoS is reviewed; no fuzzing/adversarial proof. Console cannot bind remote.

### Elevation of privilege
- `unsafe_code = forbid`; no native privileged service; hardware access is limited by OS permissions; unsupported reads are honest.
- No arbitrary shell evaluation; fixed commands/argv only; safe extraction; no plugin execution; update installs only portable `versions/<version>/`, not package-manager files; no production key committed.
- Local user already has account authority; console does not grant additional OS privileges; no sandbox for arbitrary local content beyond stored-report HTML sandbox.

## Sensitive operations requiring explicit owner care

- Generate any production Ed25519 key **offline**, outside repository/CI logs; pin only public key; store private seed in owner custody; do not print it; restrict `RELEASE_SIGNING_KEY` to release job; do not reuse throwaway keys; plan key rotation and revocation; no real production key generated here.
- Select local vs remote AI endpoint; model source and license; verify model checksum/provenance; resource limits; no secrets in evidence.
- Choose output/report/database/update roots; protect OS permissions; backup before irreversible user data operations; no deletion of user data performed.
- Run hardware tests only after safety review; thermal/power limits; no writes to real partitions; storage scratch only; no sustained stress without approval.
- Publish release only after all gates, signed key, artifacts verified, release notes, known limitations; publication not performed.

## Explicitly out of scope / not implemented
- Native Windows/macOS hardware validation and packaging; Android/iOS; bootable environment; untrusted native plugin execution; plugin sandbox; independent security review; production release; public network service; encrypted database; report publisher signing; universal authenticity.
- Fuzzing exists as recommended future work, not as verified targets.
- OS, firmware, browser, llama.cpp, model server, model provider, CPU/GPU driver, hardware correctness, physical attacker, and supply-chain compromise of upstream source are outside this project's boundary, though dependency checks reduce some risks.

## Residual risks
See [KNOWN-LIMITATIONS.md](../KNOWN-LIMITATIONS.md), [REMEDIATION_TRACKER.md](REMEDIATION_TRACKER.md), and [SECURITY_REVIEW.md](SECURITY_REVIEW.md). In particular: no production key; no independent review/fuzzing; incomplete hardware validation; no encryption; unkeyed integrity vs authenticity; local trust; partial sensor coverage; Node.js 20 action deprecation; accepted `chrono` advisory exception; no observed production Actions release run.
