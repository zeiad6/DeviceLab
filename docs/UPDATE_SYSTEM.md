# Update system

DeviceLab verifies signed update manifests. It does **not** download, install
or replace a running binary — that step belongs to the package format and to
the operator. This document states exactly what is implemented, how trust is
established, and what is deliberately absent.

## What ships

| Capability | State | Evidence |
|---|---|---|
| Ed25519 signature over the exact manifest bytes | Implemented | `crates/update-engine`, 12 tests |
| Detached signature file (hex) | Implemented | `devicelab update verify` |
| Strict manifest schema validation | Implemented | rejects schema ≠ 1, bad semver, bad hashes, HTTP URLs, duplicate entries, unreachable floors |
| Channel-aware version selection | Implemented | stable / beta / nightly ordering, no downgrades |
| `minimum_from` upgrade floor | Implemented | exit code 11 with the required base version |
| Artifact SHA-256 and byte-length check | Implemented | `devicelab update verify-artifact`, exit code 3 on mismatch |
| Embedded trust root | Implemented, **no key pinned** | `crates/update-engine/keys/trust.json` |
| HTTPS-only artifact URLs | Implemented | manifest validation |
| Download / install / rollback / signature generation in the product | **Not shipped** | use `curl` and the commands below; see [Non-goals](#non-goals) |

## Trust model

The update path has two independent checks:

1. **Manifest authenticity.** A detached Ed25519 signature over the exact bytes
   of the manifest file. The CLI reads the file, verifies the signature, and
   only then parses the JSON. A manifest that was modified after signing fails
   before the deserialiser sees it.
2. **Artifact integrity.** The signed manifest pins a SHA-256 hash and an exact
   byte length for each artifact. The hash catches a modified file; the length
   catches truncation and some malformed transfers early.

Neither check protects against a compromised release key. Key custody is the
root of trust: generate it offline, keep it offline, publish only the public
half.

### Channel rules

A client on a channel accepts releases at or below its own risk level:

| Client channel | Accepts |
|---|---|
| `stable` | stable |
| `beta` | stable, beta |
| `nightly` | stable, beta, nightly |

Within the accepted set, the highest semver wins. A prerelease is older than
its final release (`0.3.0-rc.1 < 0.3.0`), so a beta client is offered the final
build when it appears. `check` never proposes an older version than the one
installed.

`minimum_from` is a safety floor: a release that requires a newer base is
reported as blocked (exit 11) instead of being selected, because a direct jump
may skip a data or configuration migration.

## Manifest schema

```json
{
  "schema": 1,
  "updated": "2026-12-07",
  "releases": [
    {
      "version": "0.3.0",
      "channel": "stable",
      "platform": "linux-aarch64",
      "url": "https://updates.example/devicelab-0.3.0-linux-aarch64.tar.gz",
      "bytes": 18432000,
      "sha256": "00d143a5333b230d2e7db2c377f1d665448e1d4d320bc202652ac2965bbd0fea",
      "published": "2026-12-07",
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
- `url` must be absolute `https://`. Plain HTTP is rejected to prevent a
  downgrade of the transport before any hash is checked.
- The pair `(version, platform)` must be unique.
- Empty release lists are invalid: an update manifest that announces nothing
  cannot be distinguished from a tampered one.

Unknown fields are ignored, so a future manifest can add metadata without
breaking older clients. Adding a *release* still requires the schema to stay at
1; unknown fields do not change the meaning of the entries.

## CLI reference

All commands need a signature file containing the detached signature as hex
(whitespace and line breaks are tolerated).

```bash
# Verify a manifest and print what it covers
devicelab update verify update.json \
    --signature update.json.sig.hex \
    --key <64-hex-public-key>

# Is a newer build published for this platform?
devicelab update check update.json \
    --signature update.json.sig.hex \
    --key <hex> \
    --current 0.2.0 \
    --channel stable \
    --platform linux-aarch64

# Does the downloaded file match the signed entry?
devicelab update verify-artifact update.json \
    --signature update.json.sig.hex \
    --key <hex> \
    --version 0.3.0 \
    --file devicelab-0.3.0-linux-aarch64.tar.gz

# What does this build trust?
devicelab update trust
```

`--platform` defaults to the target the binary was compiled for
(`linux-aarch64`, `linux-x86_64`, `macos-aarch64`, …). `--key` defaults to the
key pinned in `crates/update-engine/keys/trust.json`.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | `verify`: signature valid; `check`: up to date; `verify-artifact`: file matches; `trust`: printed |
| 2 | usage error, including "no release key is pinned" and malformed version/channel |
| 3 | artifact does not match the signed size or hash |
| 10 | a newer release is available |
| 11 | a newer release exists but `minimum_from` blocks a direct upgrade |
| 1 | any other error (I/O, invalid manifest, bad signature) |

## Trust root and key management

`crates/update-engine/keys/trust.json` currently reads:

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
  in this project has ever signed a release.
- When the owner creates a key offline and pins its public half in that file,
  the existing commands start working for the official channel with no code
  change.

### Generating a release key (owner procedure)

Run this on an offline machine, not on the build host:

```bash
# Private key. Keep it offline; never commit it, never upload it.
openssl genpkey -algorithm ED25519 -out release-key.pem
chmod 600 release-key.pem

# Public half, to pin in trust.json and to publish alongside each release.
openssl pkey -in release-key.pem -pubout -out release-pub.pem

# Raw 32-byte public key as hex (the DER prefix is 12 bytes for Ed25519).
openssl pkey -in release-key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 64
```

Signing a manifest:

```bash
openssl pkeyutl -sign -rawin -inkey release-key.pem -in update.json -out update.json.sig
xxd -p -c 128 update.json.sig > update.json.sig.hex
```

Verification with OpenSSL, independent of DeviceLab:

```bash
openssl pkeyutl -verify -rawin -pubin -inkey release-pub.pem \
    -in update.json -sigfile update.json.sig
```

Key rotation is a trust-root change: bump `key_id`, pin the new public key in a
new binary, and publish the old key's retirement in the release notes. There is
no online revocation list in this version.

## Operational evidence

On 2026-12-07, on the aarch64 Linux development host, a manifest with two
stable releases (`0.2.1`, `0.3.0`) was signed with a throwaway OpenSSL Ed25519
key generated for this check. The key was not committed and is not a release
key. Results:

| Command | Result | Exit |
|---|---|---|
| `update verify` | `signature: valid`, key fingerprint `a592e19676ed4eaa`, two releases on `linux-aarch64` | 0 |
| `update check --current 0.2.0` | `update available`, latest `0.3.0` | 10 |
| `update check --current 0.3.0` | `up to date` | 0 |
| `update check --current 0.1.0` | `blocked: 0.3.0 requires at least 0.2.0` | 11 |
| `update verify-artifact` (matching file) | bytes and hash `OK` | 0 |
| `update verify-artifact` (same length, changed content) | hash `MISMATCH`, "DO NOT INSTALL" | 3 |
| `update check` without `--key` | "no release key is pinned in this build" | 2 |

The changed-content case is the important one: the file kept its length, so
only the SHA-256 comparison caught it.

## Threat model

| Threat | Mitigation | Residual risk |
|---|---|---|
| Manifest modified in transit or on a mirror | Ed25519 over exact bytes | A compromised release key defeats it |
| Manifest parsed before authenticity is known | CLI verifies bytes, then parses | None observed; tested |
| Artifact modified after publication | SHA-256 + length from the signed manifest | Same key compromise |
| Truncated or corrupt download | Exact byte length | None observed |
| Downgrade to an older signed release | `check` only selects versions strictly newer than installed | An operator can still install an older file manually |
| Rollback of the manifest itself | Not defended: there is no signed expiry or monotonic counter | A replayed old manifest can hide a newer release, but cannot force an install |
| HTTP downgrade of the artifact URL | Validation rejects non-HTTPS URLs | The downloader is the operator's tool; it must honour the URL |
| Key theft | Key never exists in the repository or CI | Custody is procedural, not enforced by code |
| Unsigned "official" release | Build has no pinned key, so official verification fails closed | None; the failure is explicit |

## Tests

`crates/update-engine` (12 tests):

- channel ordering and parsing; stable never accepts beta/nightly;
- signature round trip, tampered bytes, wrong key, malformed hex, wrong lengths;
- hex round trip and fingerprint stability;
- schema, empty manifest, bad semver, bad hash, insecure URL, zero length,
  duplicate entries, unreachable `minimum_from`;
- newest-release selection per channel/platform; missing platform;
- available / up-to-date / blocked / no-downgrade outcomes;
- artifact size and hash verification, including a same-length change;
- known SHA-256 vector (`abc`) and embedded trust-root state;
- end-to-end signed manifest driving selection.

`apps/cli` adds 6 tests: scriptable exit codes, channel gating, blocked jump,
tamper rejection, missing pinned key, artifact match and same-length tamper,
and the trust command. Workspace total: **215 tests, 0 failed**.

## Non-goals

These are not implemented, not stubbed, and not claimed:

- downloading an artifact or resuming an interrupted transfer;
- installing, replacing or rolling back a binary;
- generating or storing a release private key in the product;
- online revocation, key expiry or transparency logs;
- delta updates;
- a hosted update service.

The verifier is useful now for self-hosted channels and for auditing a release
an operator fetched with any tool. Automatic self-update would need a
platform-specific installer and a signing key the owner has not created yet;
pretending otherwise would be worse than the missing feature.
