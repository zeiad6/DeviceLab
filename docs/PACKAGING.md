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
omitted, normalises timestamps with `SOURCE_DATE_EPOCH` (last commit time by
default) and refuses to run when `dpkg-deb`, `rpmbuild`, `syft`, `sha256sum` or
the release binary is missing.

### What has actually been run

On 2026-12-08, on aarch64 Ubuntu 26.04 (PRoot on Android), the script produced:

| File | Bytes | SHA-256 |
|---|---|---|
| `devicelab-0.3.0-linux-aarch64.tar.gz` | 5,284,620 | `71c0241f5ba53f95a3ce816f24cc2ba95b28a43fa88902e86b6ff895692e22c9` |
| `devicelab_0.3.0-1_arm64.deb` | 4,322,564 | `a6e355f856f1b64b19c77d8e034435e789b8167ca2b7032ee2ada7b2a72aa038` |
| `devicelab-0.3.0-1.aarch64.rpm` | 4,322,801 | `07781f1e79861d47db6090533a999180db249c58d879f1fa742d4dd38a2704ac` |
| `devicelab-0.3.0.cdx.json` | 431,902 | `2e4a0a36f40bb0c62047902a857be5084beac4e1189c54e0dd96e60e8e82630e` |

`sha256sum --check SHA256SUMS` passes in `dist/`. `dpkg-deb -c` and `rpm -qlp`
confirmed `/usr/bin/devicelab`, the desktop entry and icons at 48/128/256/512
px; `tar -tzf` confirmed eight entries with the `devicelab` binary at the
archive root. The release binary is 10,574,304 bytes with SHA-256
`939ebd81d7869caded9889a40e34f3722e4437b656de3ac69eb4b478886c2fb0`.

The AppImage was skipped because `appimagetool` is not installed on this host;
CI builds it only when the tool is present, and no AppImage is claimed. The
same run used `SOURCE_DATE_EPOCH` from the last commit, so the archived mtimes
are not the wall clock.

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
`SHA256SUMS` is verified with `sha256sum --check`.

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
