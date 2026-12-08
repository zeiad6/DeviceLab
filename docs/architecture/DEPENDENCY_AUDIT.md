# Dependency Audit

The workspace pins every direct dependency in `Cargo.toml` and commits
`Cargo.lock`. This document records why each direct dependency exists, what it
costs, and which licence it carries.

## 1. Direct dependencies

| Crate | Version | Used by | Why this and not something else | Licence |
| --- | --- | --- | --- | --- |
| `clap` | 4 | CLI | Derive-based parsing; the de-facto standard | MIT OR Apache-2.0 |
| `tokio` | 1 | CLI, API | Async runtime required by axum and reqwest | MIT |
| `axum` | 0.8 | API | Small, tower-native, no macro magic | MIT |
| `tower-http` | 0.6 | API | Compression and header layers | MIT |
| `serde` / `serde_json` | 1 | everywhere | Stable wire format | MIT OR Apache-2.0 |
| `thiserror` | 2 | everywhere | Typed errors without boilerplate | MIT OR Apache-2.0 |
| `chrono` | 0.4 | reports, DB | RFC 3339 timestamps with serde | MIT OR Apache-2.0 |
| `uuid` | 1 | reports, DB | Run and report identifiers | Apache-2.0 OR MIT |
| `rusqlite` | 0.43 | DB | Bundled SQLite: no system dependency | MIT |
| `printpdf` | 0.13 | reports | Pure-Rust PDF with no C toolchain | MIT |
| `rust_xlsxwriter` | 0.105 | reports | Real XLSX with formatting, no Excel | MIT OR Apache-2.0 |
| `reqwest` | 0.12 | AI client | Rustls, no OpenSSL | MIT OR Apache-2.0 |
| `sha2` | 0.10 | reports, AI | SHA-256 fingerprints and model hashes | MIT OR Apache-2.0 |
| `ed25519-dalek` | 3 | security | Update signature verification | BSD-3-Clause |
| `fluent-bundle` / `fluent-syntax` | 0.16 / 0.12 | i18n | Mozilla's localization format | Apache-2.0 OR MIT |
| `unic-langid` | 0.9 | i18n | BCP-47 parsing | MIT OR Apache-2.0 |
| `unicode-bidi` | 0.3 | i18n | Direction metadata | MIT OR Apache-2.0 |
| `semver` | 1 | update design, DB | Version comparison | MIT OR Apache-2.0 |
| `qrcode` | 0.14 | reports | Verification QR in HTML/PDF | MIT OR Apache-2.0 |
| `base64` | 0.22 | reports | Embedding the QR as a data URI | MIT OR Apache-2.0 |
| `tempfile` | 3 | tests | Isolated report and DB directories | MIT OR Apache-2.0 |
| `tracing` / `tracing-subscriber` | 0.1 / 0.3 | API | Structured logs, env-filtered | MIT |
| `async-trait` | 0.1 | HAL | Object-safe async adapter trait | MIT OR Apache-2.0 |
| `futures` | 0.3 | orchestrator | Concurrent test execution | MIT OR Apache-2.0 |
| `tokio-util` | 0.7 | orchestrator | Cancellation tokens | MIT |
| `tower` (dev) | 0.5 | API tests | `oneshot` without binding a socket | MIT |

No dependency is pulled in for a feature that does not exist. `ed25519-dalek`
and `semver` support the update design in `docs/UPDATE_SYSTEM.md`; `security`
uses the former for detached-signature checks today.

## 2. Licence policy

`deny.toml` allows the common permissive set and refuses copyleft licences that
would change the distribution terms of the binary:

- Allowed: MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Unicode-3.0,
  Zlib, MPL-2.0 (file-level, no linking obligation), CC0-1.0.
- Refused: GPL, AGPL, LGPL (with an exception list reviewed case by case),
  SSPL, Commons Clause.

`cargo deny check` is part of CI (`.github/workflows/ci.yml`, `deny` job). The
command to reproduce locally:

```sh
cargo install cargo-deny --locked
cargo deny check advisories bans licenses sources
```

This audit states the policy; CI is where the tree is actually checked, so a
dependency addition cannot land without passing it.

## 3. Supply-chain controls

- `Cargo.lock` is committed for the workspace, so builds are reproducible
  unless someone runs `cargo update` deliberately.
- `rust-toolchain.toml` pins the channel; CI reads the same file.
- `unsafe_code = "forbid"` at the workspace level removes a whole class of
  memory-safety defects from first-party code. Dependencies may still use
  `unsafe` (SQLite, Rustls), which is why they are kept few and mainstream.
- Model weights are never downloaded automatically. The manifest ships with
  `sha256: null`; an operator must run `devicelab ai pin <model>` and commit the
  real hash before a model is trusted.

## 4. Advisory exceptions

| ID | Crate | State | Why it is not fixed | Control |
| --- | --- | --- | --- | --- |
| RUSTSEC-2026-0543 | `chrono` 0.4.45 | Unmaintained (all versions) | No maintained release exists (the advisory offers `jiff`/`time`, which would change the serialized timestamp format and break existing report files) and no vulnerability is known | `cargo audit` reports no vulnerability; the advisory is the single entry in `deny.toml` `ignore`, with a written reason. Migration is tracked in `docs/security/SECURITY_AUDIT.md` (F13) |

`webpki-roots` (transitive through `reqwest`/`rustls`) ships the Mozilla root
store under `CDLA-Permissive-2.0`, a permissive data licence; it is explicitly
allowed in `deny.toml` rather than silently accepted.

## 5. Known trade-offs

| Choice | Cost | Why accepted |
| --- | --- | --- |
| `rusqlite` with `bundled` | Longer first build | No system `libsqlite3`, works on minimal images |
| Chromium for complex-script PDFs | ~200 MB runtime dependency, opt-in | Correct Arabic shaping is not available in a pure-Rust text PDF at this size |
| Both `printpdf` and Chromium | Two code paths | One always works; the other is better when available |
| `axum` + `tokio` in a desktop tool | ~1.5 MB of binary | The same server powers the console and the tests |

## 6. Binary size

Release profile: `lto = "thin"`, `strip = "symbols"`,
`codegen-units = 1`. Report the measured size from `ls -lh` after
`cargo build --release`; no size figure is claimed here before that build runs
on the release host.
