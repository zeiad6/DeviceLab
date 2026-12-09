# Security policy

## What DeviceLab collects

Nothing leaves the machine. There is no telemetry, no hidden upload and no
automatic online lookup. The engine reads procfs/sysfs/DMI and writes reports
and a local SQLite database where you ask it to.

- Serial numbers are redacted (`****` + last four characters) before the
  database insert.
- MAC addresses are never collected by the Linux adapter.
- Evidence payloads are stored locally with a SHA-256 hash.
- A report may still contain identifying hardware strings; review it before
  sharing.

## Controls implemented in 0.3.0

| Control | Implementation |
|---|---|
| Path traversal prevention | `devicelab-security::safe_join` / `safe_join_existing` (lexical + canonical check), plus `open_checked` / `create_new_checked`, which resolve each component with `O_NOFOLLOW` and return the handle, closing the check-then-use window for the paths that use them |
| Output filename sanitisation | `sanitize_filename` |
| Personal data reduction | `redact_serial`, `redact_mac`; CLI redacts before DB insert |
| Input validation | strict parsers return `None`/error instead of guessing |
| Privilege | built-in tests are read-only and require no root |
| Download integrity | `.part` resume, pinned length and SHA-256, delete on mismatch; HTTPS required except loopback fixtures |
| Archive extraction | no absolute paths, `..`, links or devices; entry/expanded-size caps; required `devicelab` at root; a destination that passes through a pre-existing symlink is refused, so an archive cannot write through a link an attacker placed in the versions directory |
| Update authenticity | detached Ed25519 signature verified over the exact manifest bytes before parsing; channel and `minimum_from` floors; fails closed without a pinned key |
| Model licence gate | non-Apache weights require an explicit `--accept-license` |
| Evidence integrity | SHA-256 per payload + hash chain |
| Report integrity | SHA-256 fingerprint over canonical JSON + `verify` |
| Audit trail | hash-chained `audit_logs` |
| Plugin trust | Ed25519 signature, API check, entrypoint hash, local trust store |
| Update trust | Ed25519 signature verified over manifest bytes before parsing; SHA-256 and byte length on artifacts; channel and `minimum_from` floors; fail closed with no pinned key |
| Console hardening | loopback-only in the CLI; CSP, `nosniff`, `no-referrer`, `X-Frame-Options: DENY`, `no-store` on downloads; no authentication, so it must not be exposed |
| Dependency audit | `cargo-deny` configuration and CI job |
| Secret scan | TruffleHog verified-only workflow |
| No unsafe code | workspace lint `unsafe_code = "forbid"` |

## Known gaps

- Until this revision, extraction followed a *pre-existing* symlink in the
  destination directory: an attacker who could write to `versions/` could place
  a link and have the archive write through it, outside the install root. The
  archive itself has never been able to carry links — those are refused entry by
  entry. Every destination component that already exists on disk is now checked,
  and the whole archive is refused when one is a symlink. This is a hardening of
  an installed-product path, not an independent audit: no external pen test has
  been performed.
- The database and reports are not encrypted at rest. Use OS permissions or
  full-disk encryption.
- Plugin execution is not implemented, so there is no sandbox to review yet.
- The update trust root has no pinned production key, so the official update
  channel fails closed until the owner pins one. Signed download, verified
  installation, rollback and history are implemented; private/self-hosted
  channels still require an explicitly pinned key. No unsigned update is
  accepted.
- No production release has been published or signed; do not treat a binary
  from an unknown source as authentic. `SHA256SUMS` is a checksum, not a
  signature.
- The evidence and audit chains detect silent local edits, not an attacker who
  rewrites every hash. Publisher signing is a later phase.
- The internal security review is not an independent penetration test.
- There is no independent security audit yet.

## Reporting a vulnerability

Open a private security advisory on the repository, or email the maintainers
listed in `Cargo.toml`. Include the version, platform and a minimal
reproduction. Do not include personal data from real devices. Do not open a
public issue before a fix is available.

Target response: acknowledgement within 7 days, assessment within 30 days.
