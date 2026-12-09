# Update system

DeviceLab has a complete portable update path: verify a signed manifest, check
whether a newer release exists, download the artifact with a resumable
hash-pinned fetch, install it under a versioned root, and roll back. The trust
root is fail-closed and no production key is pinned yet.

## What ships

| Capability | State | Evidence |
|---|---|---|
| Ed25519 signature over the exact manifest bytes | Implemented | `crates/update-engine` tests |
| Signature creation for a release step | Implemented | `devicelab update sign` (2 CLI tests) |
| Detached signature file (hex) | Implemented | `update verify` |
| Strict manifest schema validation | Implemented | rejects schema ≠ 1, bad semver, bad hashes, HTTP URLs, duplicate entries, unreachable floors |
| Channel-aware selection and `minimum_from` | Implemented | exit 10 available, 11 blocked |
| Artifact SHA-256 and byte-length check | Implemented | `update verify-artifact`, exit 3 on mismatch |
| Resumable download with a pinned hash | Implemented | `crates/downloader`, 9 tests; 3 update-engine tests over a loopback server |
| Portable install, versioned root, atomic pointer | Implemented | `crates/update-engine/src/install.rs`, 11 tests |
| Rollback and install history | Implemented | `update rollback`, `update history` |
| Embedded trust root | Implemented, **no key pinned** | `crates/update-engine/keys/trust.json` |
| Release workflow that signs and verifies | Implemented, requires `RELEASE_SIGNING_KEY` | `.github/workflows/release.yml` |
| Delta updates, hosted update service, revocation list | Not implemented | stated as non-goals |

## Trust model

Three independent checks:

1. **Manifest authenticity.** A detached Ed25519 signature over the exact bytes
   of the manifest file. The CLI reads the file, verifies the signature, and
   only then parses the JSON.
2. **Artifact integrity.** The signed manifest pins a SHA-256 hash and an exact
   byte length. The shared downloader writes `<file>.part`, resumes with a
   range request, hashes the complete file, and renames it into place only when
   both the length and the hash match. On mismatch it deletes the file instead
   of leaving corrupt bytes behind.
3. **Install integrity.** `install` hashes the archive against the signed entry
   again before touching the root, extracts it into `versions/<version>/`, and
   rewrites `install.json` atomically. The previous version stays on disk.

Neither check protects against a compromised release key. Key custody is the
root of trust: generate it offline, keep it offline, publish only the public
half.

### Channel rules

| Client channel | Accepts |
|---|---|
| `stable` | stable |
| `beta` | stable, beta |
| `nightly` | stable, beta, nightly |

Within the accepted set, the highest semver wins. A prerelease is older than
its final release (`0.3.0-rc.1 < 0.3.0`). `check` never proposes an older
version than the one installed.

`minimum_from` is a safety floor: a release that requires a newer base is
reported as blocked (exit 11) instead of being selected.

## Manifest schema

```json
{
  "schema": 1,
  "updated": "2026-12-08",
  "releases": [
    {
      "version": "0.3.0",
      "channel": "stable",
      "platform": "linux-aarch64",
      "url": "https://updates.example/devicelab-0.3.0-linux-aarch64.tar.gz",
      "bytes": 5234472,
      "sha256": "f7cba56b1c99eb965764566616e4f0da462ad06e5425a7cb8a63c3eeb7690b2a",
      "published": "2026-12-08",
      "minimum_from": "0.2.0",
      "notes": "Security fixes and the update verifier."
    }
  ]
}
```

Validation rules (all tested):

- `schema` must be exactly `1`; a newer schema is refused rather than guessed.
- `version` and `minimum_from` must be valid semver; the floor must be older
  than the release itself.
- `sha256` must be 64 hex characters and `bytes` must be non-zero.
- `url` must be absolute `https://`. Plain HTTP is rejected.
- The pair `(version, platform)` must be unique.
- Empty release lists are invalid.

Unknown fields are ignored. `scripts/package/make-release-manifest.py` builds
this file from artifacts that exist on disk: it reads each archive's real size
and SHA-256 and refuses a non-HTTPS base URL or an archive from another version.

## Portable archive contract

`install` accepts a gzipped tar containing regular files and directories with
plain relative paths. It refuses:

- absolute paths and `..` traversal;
- symlinks, hard links and device/fifo entries **inside the archive**;
- a destination path that passes through a **pre-existing** symlink in the
  install directory, so an archive cannot be made to write outside the install
  root through a link placed there earlier (this check was added on 2026-12-09;
  before it, only in-archive links were refused);
- more than 10,000 entries (`MAX_ENTRIES`) or more than 512 MiB of expanded
  content (`EXTRACT_LIMIT`) — an earlier revision of this file said 4,096
  entries, which never matched the code;
- an archive without a `devicelab` file at the root.

The release tarball from `scripts/package/package-linux.sh` follows this
contract. Distribution packages (`.deb`, `.rpm`) are owned by the package
manager and are not replaced by the portable installer.

## CLI reference

```bash
# Verify a manifest and print what it covers
devicelab update verify update.json --signature update.json.sig --key <hex>

# Is a newer build published for this platform?
devicelab update check update.json --signature update.json.sig --key <hex> \
    --current 0.2.0 --channel stable --platform linux-aarch64

# Does a downloaded file match the signed entry?
devicelab update verify-artifact update.json --signature update.json.sig \
    --key <hex> --version 0.3.0 --file devicelab-0.3.0-linux-aarch64.tar.gz

# Download it (resumable; progress on stderr)
devicelab update download update.json --signature update.json.sig --key <hex> \
    --version 0.3.0 --dir staging

# Install it into a portable root and show the result
devicelab update install update.json --signature update.json.sig --key <hex> \
    --version 0.3.0 --archive staging/devicelab-0.3.0-linux-aarch64.tar.gz \
    --root ~/.local/share/devicelab

# Go back one version, or inspect the history
devicelab update rollback --root ~/.local/share/devicelab
devicelab update history --root ~/.local/share/devicelab --json

# Offline release step: draw a new signing seed (owner-only, never printed)
devicelab update keygen --out release.seed

# Offline release step: sign a manifest with a 32-byte Ed25519 seed file
devicelab update sign update.json --key-file release.key

# What does this build trust?
devicelab update trust
```

`--platform` defaults to the target the binary was compiled for. `--key`
defaults to the key pinned in `crates/update-engine/keys/trust.json`.

Downgrade and reinstall require `--force`. Installing a version that is already
active is a no-op unless forced. `install.json` records the active version, the
previous version and an event for every install or rollback; a failed history
write restores the in-memory state so disk and memory cannot disagree.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | success (verify valid, check up to date, artifact matches, install/rollback done) |
| 2 | usage error, including "no release key is pinned" and malformed version/channel |
| 3 | artifact does not match the signed size or hash |
| 10 | a newer release is available |
| 11 | a newer release exists but `minimum_from` blocks a direct upgrade |
| 1 | any other error (I/O, invalid manifest, bad signature, refused archive) |

## Trust root and key management

`crates/update-engine/keys/trust.json` still reads:

```json
{
  "schema": 1,
  "key_id": "devicelab-official-2026",
  "public_key": null,
  "notes": "No official release key exists yet. …"
}
```

Consequences, stated plainly:

- This build cannot verify an "official" channel. `update` exits 2 with an
  explanation and tells the operator to pass `--key`.
- No private key exists in the repository, in CI, or on the build host. Nothing
  in this project has ever signed a production release.
- The release workflow signs only when `RELEASE_SIGNING_KEY` is configured as a
  repository secret; without it the job fails instead of producing an unsigned
  "release".
- When the owner creates a key offline and pins its public half in that file,
  the existing commands start working for the official channel with no code
  change.

### Generating a release key (owner procedure)

Run this on an offline machine, not on the build host:

```bash
# Draw a seed from the operating-system CSPRNG. The file is created with mode
# 0600, the command refuses to overwrite an existing path, and only the public
# key and fingerprint are printed.
devicelab update keygen --out release.seed
```

The seed file is the only copy of the private key. Move it to offline media,
never commit it, and never paste it into a ticket or chat. `update keygen` does
not print it, and a second run against the same path fails instead of
replacing it.

If you already hold an Ed25519 key in PEM form, convert the raw halves with
OpenSSL instead:

```bash
# Private key. Keep it offline; never commit it, never upload it.
openssl genpkey -algorithm ED25519 -out release-key.pem
chmod 600 release-key.pem

# Public half, to pin in trust.json and publish alongside each release.
openssl pkey -in release-key.pem -pubout -out release-pub.pem

# Raw 32-byte public key as hex (the DER prefix is 12 bytes for Ed25519).
openssl pkey -in release-key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 64

# Raw 32-byte private seed as hex, for `devicelab update sign --key-file`:
openssl pkey -in release-key.pem -outform DER | tail -c 32 | xxd -p -c 64
```

Signing with DeviceLab itself:

```bash
devicelab update sign update.json --key-file release.key
devicelab update verify update.json --signature update.json.sig --key <hex>
```

The sign command parses the manifest first, so a typo is not signed into a
release; it prints the public key and fingerprint and never prints the seed.

Verification with OpenSSL, independent of DeviceLab:

```bash
openssl pkeyutl -verify -rawin -pubin -inkey release-pub.pem \
    -in update.json -sigfile update.json.sig
```

Key rotation is a trust-root change: bump `key_id`, pin the new public key in a
new binary, and publish the old key's retirement in the release notes. There is
no online revocation list.

## Operational evidence

On 2026-12-08, on the aarch64 Linux development host:

| Check | Result |
|---|---|
| `update keygen` | seed written at mode `0600` (65 bytes); public key `8ea8…924e`, fingerprint `75149e937a231bc3`; a second run on the same path exited 1 and left the file intact |
| `update sign` over a manifest generated from the packaged 5,284,620-byte tarball | wrote `update.json.sig`; `update verify` reported `signature: valid`, fingerprint `75149e937a231bc3` |
| `update verify-artifact` with that key | size `5284620` and SHA-256 `71c0241f…22c9` both `OK` |
| `update verify` with that public key | `signature: valid`, 1 release, platform `linux-aarch64`, channel `stable` |
| `update check --current 0.1.0` | `update available`, exit 10, archive size and SHA-256 printed |
| `update install` round trip (two versions, then rollback), in tests | active `0.4.0`, previous `0.3.0`; rollback restored `0.3.0` |
| Tampered artifact install attempt, in tests | `UpdateError::Install`, no `install.json` written |
| Real 1.0 GiB model download through the shared downloader | resumed from 84.6 MiB `.part`, matched its pinned SHA-256, landed at `/tmp/opencode/models` |
| `update check` without `--key` | "no release key is pinned in this build", exit 2 |

The throwaway signing key used for the local check was deleted; it is not a
release key and its public half is not pinned.

## Threat model

| Threat | Mitigation | Residual risk |
|---|---|---|
| Manifest modified in transit or on a mirror | Ed25519 over exact bytes | A compromised release key defeats it |
| Manifest parsed before authenticity is known | CLI verifies bytes, then parses | None observed; tested |
| Artifact modified after publication | SHA-256 + length from the signed manifest | Same key compromise |
| Truncated or corrupt download | Exact byte length + full-file hash before rename | None observed |
| Archive escape during install | traversal/absolute/link/device/expansion guards | None observed; tested |
| Downgrade to an older signed release | `check` only selects newer; install requires `--force` | An operator can still force an older file |
| Rollback of the manifest itself | Not defended: no signed expiry or monotonic counter | A replayed old manifest can hide a newer release, but cannot force an install |
| HTTP downgrade of the artifact URL | Manifest validation rejects non-HTTPS; downloader only relaxes this for loopback fixtures | A local mirror must use HTTPS or loopback |
| Key theft | Key never exists in the repository or CI; the workflow deletes it after signing | Custody is procedural, not enforced by code |
| Unsigned "official" release | No pinned key and the release job fails without the secret | None; the failure is explicit |

## Tests

`crates/downloader` (9 tests): range resume, hash mismatch, length mismatch,
`.part` cleanup, HTTPS-only policy except loopback, progress accounting.

`crates/update-engine` covers manifest validation, signature round trips, bad
keys, channel ordering, floors, artifact hashing, download over a loopback
server (resume and reject), archive extraction guards and the install/rollback
history.

`apps/cli` covers all commands, including a full install → history → rollback
round trip, a tampered artifact refusal, signing and wrong-length key refusal.
See [STATUS.md](STATUS.md) for the run totals.

## Non-goals

These are not implemented, not stubbed, and not claimed:

- delta updates and a hosted update service;
- online revocation, key expiry or transparency logs;
- replacing a package-manager-owned `.deb`/`.rpm` installation;
- a Windows or macOS updater (their providers are not validated);
- generating or storing a release private key in the product.

The release key is the owner's to create and custody; the code and the workflow
are ready for it, and fail closed until it exists.
