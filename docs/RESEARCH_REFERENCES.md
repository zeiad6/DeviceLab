# Research references

Sources consulted while implementing and auditing release `0.2.0`. Each entry
says what it was used for. No third-party code was copied; the referenced
component was used as visual direction only.

## Formats and protocols

| Reference | Used for |
|---|---|
| [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html) | Version comparison, prerelease ordering, `minimum_from` validation |
| [RFC 8032 — Ed25519](https://www.rfc-editor.org/rfc/rfc8032) | Update-manifest and plugin signature verification (via `ed25519-dalek`) |
| [FIPS 180-4 — SHA-256](https://csrc.nist.gov/pubs/fips/180-4/upd1/final) | Evidence hashes, report fingerprints, artifact hashes |
| [ISO 32000-1 / PDF 1.7](https://www.iso.org/standard/51502.html) | PDF structure produced by `printpdf` and Chromium |
| [ECMA-376 Office Open XML](https://ecma-international.org/publications-and-standards/standards/ecma-376/) | XLSX workbook structure (via `rust_xlsxwriter`) |
| [SQLite documentation](https://sqlite.org/docs.html) | Schema, migrations, foreign keys, WAL behaviour |
| [BCP 47 / RFC 5646](https://www.rfc-editor.org/rfc/rfc5646) | Locale tags, `zh-Hant` → `zh-TW` negotiation |
| [UAX #9 — Unicode Bidirectional Algorithm](https://www.unicode.org/reports/tr9/) | `<bdi>` isolation and RTL layout decisions |
| [llama.cpp server API](https://github.com/ggml-org/llama.cpp/tree/master/examples/server) | OpenAI-compatible `/v1/chat/completions` request shape |
| [OpenSSL `pkeyutl`](https://docs.openssl.org/master/man1/openssl-pkeyutl/) | Documented offline key generation and manifest signing procedure |

## Platform interfaces

| Reference | Used for |
|---|---|
| [Linux procfs](https://docs.kernel.org/filesystems/proc.html) | CPU, memory, kernel and load parsing |
| [Linux hwmon sysfs](https://docs.kernel.org/hwmon/sysfs-interface.html) | Temperature sensors, sentinel detection |
| [Linux EDAC](https://docs.kernel.org/driver-api/edac.html) | ECC correctable/uncorrectable counters |
| [Linux cpufreq](https://docs.kernel.org/admin-guide/pm/cpufreq.html) | Per-core frequency, governor, driver, policy caps |
| [smartmontools](https://www.smartmontools.org/) | `smartctl --json` field names for ATA and NVMe |

## Accessibility and interface

| Reference | Used for |
|---|---|
| [WCAG 2.2](https://www.w3.org/TR/WCAG22/) | Contrast targets (1.4.3, 1.4.11), focus visibility, reduced motion, reflow |
| [ARIA Authoring Practices](https://www.w3.org/WAI/ARIA/apg/) | `aria-current`, `role="alert"`, labelled controls |
| [Project Fluent guide](https://projectfluent.org/fluent/guide/) | Message syntax, argument-free key design, locale bundles |
| [glassy-dashboard on 21st.dev](https://21st.dev/@automateflows/components/glassy-dashboard) | Visual direction for the glassmorphic console; no code copied |

## Tooling

| Reference | Used for |
|---|---|
| [Rust 2024 edition guide](https://doc.rust-lang.org/edition-guide/rust-2024/) | Edition, let-chains, lint configuration |
| [Cargo workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html) | 18-member workspace, shared dependencies and lints |
| [cargo-deny](https://embarkstudios.github.io/cargo-deny/) | Advisory, licence and source policy in `deny.toml` |
| [Chromium headless](https://developer.chrome.com/docs/chromium/headless) | Bilingual PDF printing and deterministic screenshots |

## What these references do not establish

- A standard does not prove this implementation is correct; the tests in
  `docs/testing/TEST_STRATEGY.md` are the evidence.
- The 21st.dev page is inspiration, not a specification; the layout, palette
  and components in this repository were written for DeviceLab.
- No patent or prior-art search was performed for `docs/INVENTION_DISCLOSURE.md`.
  Statements there are limited to what this codebase does.
