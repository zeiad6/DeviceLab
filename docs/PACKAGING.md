# Packaging

DeviceLab ships **Linux only** in `0.3.0`. Windows and macOS adapters exist and
compile, but they have not been run on real hardware, so no `.msi`, `.dmg` or
Homebrew formula is produced. Shipping an installer for an unverified provider
would be a claim the project cannot support.

## Artifacts

`scripts/package/package-linux.sh` turns an already-built
`target/release/devicelab` into five files under `dist/`:

| File | What it is |
|---|---|
| `devicelab-<version>-linux-<arch>.tar.gz` | Portable tree: binary, `LICENSE`, `NOTICE`, `README.md`, desktop entry, 256 px icon. This is the archive the updater installs. |
| `devicelab_<version>-1_<debarch>.deb` | Debian package for `apt`/`dpkg`. |
| `devicelab-<version>-1.<rpmarch>.rpm` | RPM built by `rpmbuild` from `packaging/linux/devicelab.spec`. |
| `devicelab-<version>.cdx.json` | CycloneDX SBOM produced by Syft from `Cargo.lock`, with the real package name and version. |
| `SHA256SUMS` | SHA-256 of every artifact the script wrote. A checksum, not a signature. |

```bash
cargo build --release --locked -p devicelab-cli --bin devicelab
scripts/package/package-linux.sh --version 0.3.0 --out dist
```

The script reads the version from `[workspace.package]` when `--version` is
omitted, exports `SOURCE_DATE_EPOCH` (last commit time by default) and refuses
to run when `dpkg-deb`, `rpmbuild`, `syft`, `sha256sum`, `install`, `python3` or
the release binary is missing.

### What has actually been run

On 2026-12-08, on aarch64 Ubuntu 26.04 (PRoot on Android) and at commit
`24f0538`, the script produced:

| File | Bytes | SHA-256 |
|---|---|---|
| `devicelab-0.3.0-linux-aarch64.tar.gz` | 5,287,794 | `21a1688004eee334a47b09cc737e04872cefebff2055b0bfb660fb588d274dc2` |
| `devicelab_0.3.0-1_arm64.deb` | 4,324,324 | `19219ef4597cb1904fe5a6612c5b4005eadf36fc883cfde7bb438d5d5da9ad63` |
| `devicelab-0.3.0-1.aarch64.rpm` | 4,323,873 | `ec82d477a3c2e4b932ce706119de626aad8039f53218f97064595e0c9a5dc157` |
| `devicelab-0.3.0.cdx.json` | 431,904 | `c391df193e0bc3ce1ce7ee0c40c034bc462aec580dd41c2fd6a1619a7f91474e` |

`sha256sum --check SHA256SUMS` passes in `dist/`. `dpkg-deb -c` and `rpm -qlp`
confirmed `/usr/bin/devicelab`, the desktop entry and icons (48/128/256/512 px
in the deb, 256 px in the rpm); the rpm also carries `README.md` and
`LICENSE`/`NOTICE` under `/usr/share/doc` and `/usr/share/licenses`;
`tar -tzf` confirmed eight entries with the `devicelab` binary at the archive
root. The release binary is 10,639,840 bytes with SHA-256
`5e9bcb95f814961df3d855238d84fa008c6732abf9b86769d1eebf17de6f3c7c`.

### Reproducibility

Two consecutive runs of the script on the same binary and commit produced all
five files byte-identical, exit 0 on each, and `sha256sum --check` passed. The
hashes in the table above are the output of both runs.

What makes it hold:

- `SOURCE_DATE_EPOCH` is exported before packaging (last commit time unless the
  caller overrides it). `dpkg-deb` and `rpmbuild` read it directly; for the
  `.deb` that is the whole mechanism.
- The rpm spec pins every buildroot mtime in `%install` and skips the
  post-install (brp) stage. rpm 6.0.1 has no
  `clamp_mtime_to_source_date_epoch` support — the macro is absent from the
  binary and changing it had no effect — and `%doc`/`%license` copy after
  `%install`, so the spec installs the documents explicitly. `BUILDTIME` is
  `SOURCE_DATE_EPOCH` and `BUILDHOST` is fixed to `reproducible`.
- Skipping brp also fixes a consistency defect: `brp-strip` used to rewrite the
  binary only to refresh its mtime (payload digest `428becb7…`), even though
  `Cargo.toml` sets `strip = "symbols"`. The rpm now carries the exact binary
  the tarball and deb carry (`5e9bcb95…`).
- syft's random `serialNumber`, wall-clock `metadata.timestamp` and root
  `bom-ref` are replaced with deterministic values: a UUIDv5 over the version
  and the `Cargo.lock` digest, the commit epoch, and a fixed root ref. Only
  those fields change; the rest of the document is byte-for-byte as syft wrote
  it, and the script fails if a field is not found exactly once.

This proves packaging reproducibility for one binary. It does not prove that a
rebuilt Rust binary is bit-identical; that separate check has not been done
(see `KNOWN-LIMITATIONS.md` #73).

The AppImage was skipped because `appimagetool` is not installed on this host;
CI builds it only when the tool is present, and no AppImage is claimed.

## The manifest and the signature

Packages are not a release until a manifest names them and a key signs it.

```bash
scripts/package/make-release-manifest.py \
  --dir dist --version 0.3.0 \
  --base-url https://updates.zeidexsoft.com/stable \
  --channel stable --out dist/update.json

scripts/package/make-release-manifest.py --help   # all options
```

The generator hashes the archives that will actually be published. It refuses a
non-semver version, a non-HTTPS base URL, an archive from another version, two
archives for one platform and an empty directory. The output is compact JSON so
the exact bytes can be signed.

Signing is an offline release step. The key file holds a 32-byte Ed25519 seed as
64 hex characters and is never written by DeviceLab:

```bash
devicelab update sign dist/update.json --key-file release.key
devicelab update verify dist/update.json --signature dist/update.json.sig \
  --key <public-key-hex>
```

`update sign` parses the manifest first, so a malformed manifest is not signed.
It prints the public key and its fingerprint; the private seed is read and
dropped. `update verify` re-checks the detached signature over the exact file
bytes before parsing.

Verified locally on 2026-12-08 with a throwaway seed: sign → `update verify`
reported `signature: valid`; `update check --current 0.1.0` returned exit 10
with the archive's real length and SHA-256; a tampered manifest failed.

## GitHub Actions

`.github/workflows/ci.yml` builds the deb, rpm, tarball and SBOM on every push,
checks their contents, writes a manifest from the artifacts and uploads them.
`SHA256SUMS` is verified with `sha256sum --check`. Every action reference is
pinned by a full commit SHA, the workflow token is read-only, and Syft is
pinned to v1.57.2, the version used for the recorded SBOM.

`.github/workflows/release.yml` is manual and has a different contract:

1. builds and packages `linux-x86_64` and `linux-aarch64` on native runners;
2. checks that the requested version equals `devicelab --version`;
3. generates the manifest from the built archives;
4. signs it with `RELEASE_SIGNING_KEY` and verifies the signature;
5. deletes the key file with `shred`/`rm` in a `trap`;
6. uploads the manifest, signature and public key as artifacts.

The job **fails when the secret is absent**. An unsigned artifact set is a build,
not a release. No workflow creates a GitHub release or publishes anywhere;
publication is a human decision after review. There is no production key pinned
in `crates/update-engine/keys/trust.json` yet — `public_key` is `null`, so the
official update channel fails closed until the owner pins one.

## Not packaged, and why

- **Windows**: no `.msi`/`.exe`; adapter fixture-tested only.
- **macOS**: no `.dmg`/Homebrew; adapter fixture-tested only.
- **Android/iOS**: no app exists.
- **AppImage**: script present (`scripts/package/build-appimage.sh`), tool
  absent here; not claimed.
- **Bootable ISO, containers, Flatpak, Snap**: out of scope for this release.
