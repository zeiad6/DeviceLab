# Research and dependency decisions

This file records the decisions that shape the product, what was considered,
why the chosen option won, and what would make the team revisit it. Versions
are the ones in the committed `Cargo.lock`; the workspace MSRV is 1.89 and the
edition is 2024.

## 1. One Rust workspace, no runtime beside it

**Decision.** Keep a single Rust workspace (21 members) and ship one binary.
The console is embedded with `include_str!` and served by the same process.

**Alternatives.** Tauri or Electron with a React console; a separate Node
server; a native Slint UI.

**Why.** The product reads privileged system interfaces and must run on a
machine with no network and no Node runtime. A Tauri/Electron shell adds a
second toolchain, a webview dependency, a larger attack surface and a second
update channel. The existing axum server already provides the API the console
needs, and the strict CSP is easier to keep when the UI is one reviewed file.

**Cost.** The console is three embedded files (`index.html`, `app.css`,
`app.js`) rather than one, so changing an asset means rebuilding the binary.
In exchange the CSP carries no inline exemption and needs none; stored report
HTML, which is data rather than shipped code, is served under a separate
`sandbox` policy.

**Revisit when.** The UI needs offline assets large enough that embedding
becomes unwieldy, or a signed desktop shell becomes a product requirement.

## 2. `rusqlite` with the bundled SQLite

**Decision.** `rusqlite 0.43` with `features = ["bundled"]`.

**Why.** The binary must work on a host without `libsqlite3-dev`, and the report
schema is versioned by the project (v1→v2 migration is tested). Bundling removes
an ABI negotiation from the support matrix. The cost is a C compiler at build
time (`gcc`), which the README states.

**Alternative rejected.** `sqlx` would add an async runtime and compile-time
query checking but also a heavier dependency tree for a single-file local DB.

## 3. `reqwest` with rustls, no OpenSSL

**Decision.** `reqwest 0.12`, `default-features = false`, `rustls-tls`, `json`,
`stream`.

**Why.** The update downloader and the optional model client must work on
minimal Linux images. rustls removes the OpenSSL system dependency and the
version-skew class of failures. Certificate roots come from `webpki-roots`
(CDLA-Permissive-2.0, allow-listed in `deny.toml`).

**Trade-off.** No system trust store integration; an operator with a private CA
must use the loopback exception or a future `--ca` option. Documented.

## 4. Ed25519 via `ed25519-dalek 3`

**Decision.** Detached Ed25519 signatures over exact manifest bytes, verified
with `verify_strict`.

**Why.** Small keys, deterministic signatures, a mature Rust implementation, and
an easy independent check with OpenSSL. The signature is over bytes, not a
re-serialised structure, so JSON formatting cannot invalidate a release.

**What it does not solve.** Key custody. The trust root is a JSON file with
`public_key: null`; the product fails closed rather than shipping a placeholder
key. Rotating the key is a trust-root change, documented in
[UPDATE_SYSTEM.md](UPDATE_SYSTEM.md).

## 5. One downloader for weights and releases

**Decision.** `crates/downloader` is used by both `ai pull` and
`update download`. It writes `<file>.part`, resumes with a `Range` request,
hashes the complete file, renames only on a full match, and deletes on a
mismatch.

**Why.** Two download paths would drift: one would get resume, the other would
get hash checks, and one would eventually trust a length it did not verify.
One implementation means one set of tests and one policy.

**Policy detail.** HTTPS is required, except for loopback origins so tests and
local mirrors can exercise the production path. The exception is explicit in
code and tested; it is not a silent fallback.

## 6. `flate2` + `tar` with explicit extraction guards

**Decision.** Extract a gzipped tar with `flate2 1` and `tar 0.4`, refusing
absolute paths, traversal, links, devices/fifos, more than 4,096 entries, more
than 512 MiB expanded, and archives without a `devicelab` file at the root.

**Why.** The portable install path must not become a zip-slip primitive. A
library does not enforce product policy; the guards live in `install.rs` and are
covered by tests, including a traversal archive and a link entry.

**Alternative rejected.** `.tar.zst` would be smaller but adds a non-Rust or
heavy dependency for a marginal gain on a 5 MB artifact.

## 7. `llama-server` as a supervised child, not an embedded runtime

**Decision.** `ai serve` starts the operator's `llama-server`, waits for
`/health`, writes both streams to one log, and kills the child on drop. No
`llama.cpp` FFI, no `bindgen`, no `unsafe`.

**Why.** Embedding an inference runtime would add a large C++ build, a second
licence surface and `unsafe` code to a crate that forbids it. The OpenAI-
compatible HTTP boundary is stable and lets an operator use a newer llama.cpp
without rebuilding DeviceLab.

**Cost.** The operator must supply the binary and choose the model. The manifest
pins file size and SHA-256 so the choice is verifiable, and non-Apache weights
require `--accept-license`.

**Model choice.** The default is Qwen2.5 1.5B Instruct Q4_K_M (Apache-2.0,
1,117,320,736 bytes) because it fits a 4 GB host and covers Arabic. The 3B entry
is optional for 6 GB hosts; its Qwen Research License is not Apache-2.0, so the
licence gate is mandatory rather than advisory.

## 8. `chrono` stays, with one documented advisory

**Decision.** Keep `chrono 0.4` for serialised RFC3339 timestamps. Ignore
RUSTSEC-2026-0543 in both `deny.toml` and `.cargo/audit.toml`.

**Why.** The advisory says the crate is unmaintained as a whole; there is no
known vulnerability and no maintained replacement release. Replacing it with
`time` or `jiff` changes the serialised timestamp type and therefore the report
contract, which is a release-level change. The ignore is one entry with a
comment, reviewed in `SECURITY_AUDIT.md` (F13).

**Revisit when.** A maintained fork appears, or the report format gets a major
version bump for another reason.

## 9. A deterministic fallback is mandatory

**Decision.** Every AI composition has a rules-based fallback; a missing or
invalid model never fails the command.

**Why.** The product must work offline and the evidence package is the source of
truth. A model is an explanation layer; if it is absent, the report still needs
a narrative. The fallback is not a degraded mode to hide: `source`, `attempts`,
`model` and warnings are serialised so a reader knows exactly what wrote the
text.

**Residual risk.** The validator checks structure, ids, percentages and repair
verdict; it cannot detect prose that is misleading while using only true facts.

## 10. Linux-only packaging in 0.3.0

**Decision.** Ship `.tar.gz`, `.deb`, `.rpm` and an SBOM for Linux. Do not ship
`.msi`, `.dmg`, AppImage (tool absent) or a mobile app.

**Why.** Packaging is a platform claim. The Windows and macOS providers are
fixture-tested but have never run on real hardware, so an installer would imply
support that does not exist. The AppImage script exists, but a script that has
never produced an image is not an artifact.

**Revisit when.** A provider has a recorded run on real hardware and a signed
package can be verified there.

## 11. Brand assets are generated, not hand-edited

**Decision.** `scripts/brand/build-brand-assets.py` builds every asset from one
geometry and IBM Plex Mono outlines; committed SVGs contain paths only. A
mark-drift guard checks that regenerating does not change the mark.

**Why.** Text converted to outlines at build time renders identically on
machines without the font, and one geometry prevents the icon, wordmark and
favicon from drifting apart. IBM Plex Mono is OFL; the raster and SVG outputs
carry ZeidexSoft attribution in `assets/branding/README.md` and
`docs/BRAND_GUIDELINES.md`.

## Dependency decisions at a glance

| Crate | Version | Role | Licence | Note |
|---|---|---|---|---|
| `axum` | 0.8 | console API | MIT | no default features beyond http1/json/tokio/query |
| `tokio` | 1 | async runtime | MIT | signal + process for the supervisor |
| `rusqlite` | 0.43 | SQLite | MIT | bundled C SQLite |
| `reqwest` | 0.12 | HTTP | MIT/Apache-2.0 | rustls, no OpenSSL |
| `ed25519-dalek` | 3 | signatures | BSD-3-Clause | strict verification |
| `sha2` | 0.10 | hashes | MIT/Apache-2.0 | evidence, artifacts, models |
| `flate2` | 1 | gzip | MIT/Apache-2.0 | release archive |
| `tar` | 0.4 | archive | MIT/Apache-2.0 | guarded extraction |
| `semver` | 1 | versions | MIT/Apache-2.0 | channels and floors |
| `printpdf` | 0.13 | native PDF | MIT | Chromium preferred for shaped scripts |
| `rust_xlsxwriter` | 0.105 | XLSX | MIT/Apache-2.0 | five sheets |
| `chrono` | 0.4 | timestamps | MIT/Apache-2.0 | RUSTSEC-2026-0543 ignored, documented |

`cargo deny check` enforces the allow-list (MIT, Apache-2.0, BSD-2/3, ISC,
Unicode-3.0, Zlib, MPL-2.0, CDLA-Permissive-2.0). A new dependency with another
licence fails CI rather than being merged quietly.
