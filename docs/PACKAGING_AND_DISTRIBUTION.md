# Packaging and distribution (0.2.0 record)

> **Superseded.** This document records the 0.2.0 build, which shipped no
> package. For 0.3.0 see [PACKAGING.md](PACKAGING.md): `.tar.gz`, `.deb`,
> `.rpm`, SBOM and checksums are built and inspected, and no artifact has been
> published or signed.

This document describes how DeviceLab was built for 0.2.0, what an artifact
contains, and what is deliberately not produced. No binary has been published.

## Build

```bash
# Reproducible dependency resolution: Cargo.lock is committed.
cargo build --release --locked -p devicelab-cli --bin devicelab
```

Measured on 2026-12-08, aarch64 Ubuntu 26.04 (PRoot), Rust 1.99.1:

| Property | Value |
|---|---|
| Output | `target/release/devicelab` |
| Version | `devicelab 0.2.0` |
| Size | 9,984,352 bytes (~9.5 MiB) |
| Format | ELF 64-bit LSB PIE, ARM aarch64 |
| Symbols | stripped |
| Linkage | dynamic: `libc`, `libm`, `libgcc_s`, loader `/lib/ld-linux-aarch64.so.1` |
| Build time | 10m 51s for the first clean build after the dependency upgrades on 3 cores; incremental rebuilds are 1–2 minutes |
| SHA-256 of this local build | `66205275d93562adfae8a79e138fde77de9dac54419bddcd5267153b37c4a3f0` |

That hash identifies one local build. It is **not** a published checksum and
must not be used to authenticate a download.

Release-mode smoke test with the same binary:

```bash
devicelab run --simulate healthy-laptop --mode standard \
    --out /tmp/opencode/release-e2e \
    --format json --format html --format pdf --format xlsx --format csv \
    --db /tmp/opencode/release-e2e/devicelab.db
devicelab verify /tmp/opencode/release-e2e/<id>.json
```

Result: exit 0, five files plus a 118,784-byte database, PDF reported as
"PDF document, version 1.4, 4 page(s)", XLSX as "Microsoft Excel 2007+", and
`verify` returned `VERIFIED` with a matching fingerprint and a 14-record
evidence chain.

## What is inside the binary

- The CLI and all engine crates.
- The 16-locale Fluent catalogue (`include_str!`).
- The console SPA and its CSS/JS (`include_str!`).
- The model manifest with null hashes.
- The update trust root with no pinned key.

No data files are required at runtime. Two optional external tools extend it:

| Tool | Needed for | Behaviour when absent |
|---|---|---|
| Chromium / `$DEVICELAB_CHROMIUM` | shaped Arabic PDF | native English PDF plus a recorded note |
| `smartctl` | storage SMART health | `NOT_AVAILABLE` with the reason |

A Chromium fallback also needs an Arabic-capable font installed (Noto Sans
Arabic was used here). Without it, Arabic glyphs render as boxes; the tool does
not bundle fonts.

## Artifact layout (proposed, not produced)

If a tarball is published, it should contain exactly:

```
devicelab-0.2.0-linux-aarch64/
├── devicelab                 # binary
├── LICENSE
├── NOTICE
├── COPYRIGHT
├── TRADEMARKS.md
├── README.md
└── SHA256SUMS
```

A signed update manifest entry then pins `bytes` and `sha256` of the archive,
and the detached Ed25519 signature covers the manifest. See
`docs/UPDATE_SYSTEM.md` for the exact commands and exit codes.

## Not produced

| Artifact | State | Why |
|---|---|---|
| `.deb` / `.rpm` | Not built | No packaging metadata, no maintainer scripts, no install test |
| AppImage / Flatpak / Snap | Not built | No desktop shell to package; the console is a browser UI |
| Static musl tarball | Not built | Only the glibc build was compiled and tested |
| Windows `.msi` / `.exe` | Not built | No Windows adapter or build host |
| macOS `.app` / `.dmg` | Not built | No macOS adapter or build host |
| Android APK / iOS app | Not built | No mobile adapters |
| Bootable ISO/USB image | Not built | No kernel/firmware image and no machine to boot-test it |
| Container image | Not built | No deployment target; the tool reads host hardware and would see the container |
| GitHub Release | Not created | No release key and no owner approval; source repository only |
| SBOM | Not generated | Planned; `cargo metadata`/CycloneDX integration not implemented |

The update verifier exists so that a self-hosted channel can be audited now.
It does not make the project's own releases signed: no release key exists.

## Distribution policy

1. **No publishing without the owner.** Creating a repository, release or
   package is a human decision, not an agent action.
2. **Checksums are not signatures.** Publish `SHA256SUMS` for convenience, but
   authenticity comes from the signed manifest.
3. **Sign offline.** The private key is generated and used on a machine that is
   not the build host; only the public key is committed.
4. **State the platform.** An aarch64 Linux binary is not a universal build.
   Download pages must name the target and the glibc requirement.
5. **Ship the legal files.** Apache-2.0 requires `LICENSE` and `NOTICE`;
   `TRADEMARKS.md` explains the name and logo policy.
6. **Do not ship model weights.** They have their own licences (Gemma in
   particular is not Apache-2.0) and are operator-supplied.
7. **Do not ship a database or reports.** They contain device identity.

## Reproducibility

Not verified. The build uses the committed `Cargo.lock` and a pinned toolchain
channel (`stable`), which removes dependency drift, but Rust embeds paths,
BuildID and possibly timestamps. Two clean builds were not compared. Until
that is done, treat the binary hash as an identifier, not a proof of
reproducibility.

`rust-toolchain.toml` pins the channel name, not a dated toolchain version.
For release builds, pin the exact version (for example
`1.99.1-aarch64-unknown-linux-gnu`) and record it in the release notes.

## Release checklist

- [ ] Owner approves the release and the distribution host.
- [ ] Exact toolchain version pinned and recorded.
- [ ] `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
      `cargo test --workspace` clean.
- [ ] Release build with `--locked`; smoke test all five report formats and
      `verify`.
- [ ] `SHA256SUMS` generated; manifest entries filled with real size and hash.
- [ ] Manifest signed offline; signature verified with an independent tool
      (`openssl pkeyutl -verify`).
- [ ] Public key pinned in `trust.json` in the next build; trust-root change
      reviewed.
- [ ] `cargo deny check` and secret scan observed green in CI.
- [ ] SBOM attached.
- [ ] Release notes list supported platforms and known limitations.
- [ ] No private key, database, report or device identity in the artifact.
