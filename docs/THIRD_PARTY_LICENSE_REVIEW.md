# Third-party licence review

Snapshot date: 2026-12-09. Scope: every dependency DeviceLab links into a
shipped binary, resolved from `Cargo.lock` at the current head.

**This is an internal engineering review, not legal advice.** The licence names
below come from each project's own declaration as recorded by the ecosystem
(crates.io metadata and the upstream repository). A licence review that a lawyer
has not read is not a compliance opinion: `docs/KNOWN-LIMITATIONS.md` records
that an external legal review has not been obtained, and §5 of this file lists
what needs one.

## Scale

| Measure | Count |
|---|---|
| Direct dependencies in the root `Cargo.toml` | **31** |
| Workspace members (DeviceLab's own crates) | 21 |
| Total packages in `Cargo.lock`, including transitive | **324** |

DeviceLab itself is **Apache-2.0** (`Cargo.toml` `license = "Apache-2.0"`,
`LICENSE` file, `NOTICE`, `TRADEMARKS.md`, `ZeidexSoft` as author). Nothing in
this review changes that.

## Licensing posture

The dependency set was chosen so that a single licence family dominates, which
is the property that keeps a binary legally redistributable:

- The Rust ecosystem default is `MIT OR Apache-2.0` dual licensing. Every
  dependency listed below that follows that pattern can be relicensed under
  Apache-2.0 alongside DeviceLab without conflict, because the `OR` makes the
  choice ours.
- The copyleft and unusual cases are the ones that need attention: `rusqlite`
  (the bundled SQLite amalgamation), `ring` via `ed25519-dalek`/`reqwest`
  (a mixed licence with an OpenSSL-derived component), and the fonts bundled in
  the brand kit.

## Direct dependencies

| Crate | Version | Declared licence | Notes |
|---|---|---|---|
| `serde` | 1.0.230 | MIT OR Apache-2.0 | Moved from yanked `1.0.229` in this branch; see `docs/RESEARCH_AND_DEPENDENCY_DECISIONS.md`. |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | Deserialisation of every report and manifest. |
| `serde_core` / `serde_derive` | 1.0.230 | MIT OR Apache-2.0 | Locked in step with `serde`. |
| `tokio` | 1.54.1 | MIT | Async runtime; the only "large" dependency that is effectively unavoidable for `axum`. |
| `tokio-util` | 0.7.20 | MIT | `CancellationToken`. |
| `futures` | 0.3.34 | MIT OR Apache-2.0 | Stream combinators in the downloader. |
| `async-trait` | 0.1.92 | MIT OR Apache-2.0 | The `HardwareProvider` / `DiagnosticTest` traits. |
| `axum` | 0.8.9 | MIT | Embedded console HTTP server. |
| `tower-http` | 0.6.11 | MIT | Response compression only; security headers are set in DeviceLab's own code. |
| `clap` | 4.6.10 | MIT OR Apache-2.0 | CLI parsing. |
| `reqwest` | 0.12.28 | MIT OR Apache-2.0 | **Rustls-only TLS** (`rustls-tls` feature), deliberately not `native-tls`, so no OpenSSL is linked on any platform. |
| `chrono` | 0.4.45 | MIT OR Apache-2.0 | Unmaintained as a whole — `RUSTSEC-2026-0543`, single documented exception in `deny.toml`. No known vulnerability. |
| `semver` | 1.0.28 | MIT OR Apache-2.0 | Version comparison. |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 | Report fingerprints, evidence chain, model hashes. |
| `ed25519-dalek` | 3.0.0 | BSD-3-Clause | Update manifests and the report publisher envelope. |
| `base64` | 0.22.1 | MIT OR Apache-2.0 | |
| `tar` | 0.4.46 | MIT OR Apache-2.0 | Archive extraction; guarded in DeviceLab's own code. |
| `flate2` | 1.1.11 | MIT OR Apache-2.0 | gzip for update archives. |
| `thiserror` | 2.0.21 | MIT OR Apache-2.0 | |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 | **Dev and test dependency only**; not reachable from shipped code paths except the updater's staging directory, which is created by DeviceLab's own logic. |
| `rusqlite` | 0.43.0 | MIT (DeviceLab side) + the bundled SQLite amalgamation is **public domain** | `bundled` feature compiles SQLite from source, so no system SQLite licence is inherited. SQLite's own blessing text applies to the amalgamation, not to DeviceLab. |
| `getrandom` | 0.2.17 | MIT OR Apache-2.0 | CSPRNG source for key generation and UUIDs. |
| `uuid` | 1.26.1 | MIT OR Apache-2.0 | Report and run identifiers (`v4`). |
| `printpdf` | 0.13.1 | MIT OR Apache-2.0 | Native PDF edition. Uses **built-in Type 1 fonts** — no embedded font file, so no font licence is inherited by the PDF path. |
| `rust_xlsxwriter` | 0.105.0 | MIT OR Apache-2.0 | XLSX edition. |
| `qrcode` | 0.14.1 | MIT OR Apache-2.0 | QR code in HTML reports. |
| `fluent-syntax` / `fluent-bundle` | 0.12.0 / 0.16.0 | Apache-2.0 | Fluent localisation parser. |
| `unic-langid` | 0.9.6 | MIT OR Apache-2.0 | Language identifiers. |
| `unicode-normalization` | 0.1.26 | MIT OR Apache-2.0 | Unicode normalisation for identifiers. |
| `unicode-bidi` | 0.3.18 | MIT OR Apache-2.0 | Bidi algorithm for RTL rendering. |
| `tracing` / `tracing-subscriber` | 0.1.44 / — | MIT | Logging. |

### Transitive notes that matter

- **`ring`** (pulled in through `ed25519-dalek` and, indirectly, `reqwest`'s
  rustls stack) is the one component whose licence is a *mixed* one: a
  `ISC`-style core plus code derived from OpenSSL under a custom licence, with
  the project documenting per-file provenance. It is widely used in the Rust
  ecosystem and redistributed inside Apache-2.0 projects, but a licence lawyer
  should confirm the OpenSSL-derived attribution requirements before a
  commercial distribution. `cargo deny` currently reports it as acceptable
  under the configured policy.
- **`libfuzzer-sys` / `arbitrary`** are *not* present: no fuzzing dependency has
  been added. `docs/security/PLUGIN_SANDBOX_DESIGN.md` and
  `docs/KNOWN-LIMITATIONS.md` record that fuzzing is `NOT_IMPLEMENTED`.
- **`wasmtime` / `wasmer` / `extism`** are *not* present. The plugin sandbox
  was costed and deferred rather than shipped; see
  `docs/security/PLUGIN_SANDBOX_DESIGN.md`.
- **`libsqlite3-sys`** links the SQLCipher/`SQLITE_ENABLE_*` configuration only
  when a caller asks; DeviceLab asks for none, so the bundled build is plain
  SQLite.

## Brand assets and fonts

`assets/branding/` is generated by `scripts/brand/build-brand-assets.py` and
documented in `docs/BRAND_GUIDELINES.md`:

- The mark is DeviceLab's own geometry, not a copy of any third-party logo.
- IBM Plex Mono is the typeface the brand kit outlines, under the
  **SIL Open Font License 1.1**. The OFL is included by the font's own
  distribution and permits embedding in binaries and PDFs; it does **not**
  permit selling the font on its own. **No font file is committed to this
  repository** — the PDF writer uses built-in Type 1 fonts, and the browser
  renders the console with whatever the operator has installed. The OFL
  obligation therefore attaches only if and when a font is actually bundled,
  which is a decision for whoever adds it.
- `og-image.*` and the icon set are generated from DeviceLab's own geometry;
  no stock image or generated mockup is used as a product screenshot.

## AI models

No model weights are committed. `crates/ai-engine` pins **manifest entries**
(name, size, SHA-256) for two GGUF files that the operator downloads on demand
through `crates/downloader`:

- One is Apache-2.0 licensed; the other is **not**, which is why `ai pull`
  refuses it without an explicit `--accept-license`. The model licence is the
  operator's responsibility and is surfaced, not hidden.
- Model provenance and integrity (SHA-256 over the full file, resumable
  transfer, delete-on-mismatch) are enforced in code; see `docs/ai/`.

## What needs a human

1. **A licence lawyer**, not an engineer, must confirm the `ring` / OpenSSL-derived
   attribution requirements if DeviceLab is distributed commercially.
2. **A lawyer or the trademark owner** must confirm the `TRADEMARKS.md` position
   before any co-branded distribution. Apache-2.0 covers the code; it
   explicitly does **not** grant trademark rights.
3. **A patent check** has not been performed. `docs/INVENTION_DISCLOSURE.md`
   exists and is scoped to implemented mechanisms, and no "Patent Pending"
   claim appears anywhere in this repository.
4. The **chrono** advisory (`RUSTSEC-2026-0543`) is an engineering risk decision,
   not a legal one, and is recorded in `deny.toml` and `.cargo/audit.toml`.

This file records what was reviewed on the date above. It is not a warranty,
and it must be re-run whenever `Cargo.lock` changes — which is exactly what the
`Dependency and licence audit` CI job is for.