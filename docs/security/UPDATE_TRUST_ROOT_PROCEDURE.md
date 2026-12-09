# Production update trust root — owner procedure

Status: **`BLOCKED_WITH_REASON`**. `crates/update-engine/keys/trust.json`
currently contains `"public_key": null`, so the `devicelab-official-2026`
channel fails closed. This file is the procedure the owner follows once, to
change that. It is written to be executed by a person, not by an agent.

**No private key exists in this repository, none was generated while writing
this file, and none may be committed, printed to a log, or sent over a
channel.** If you follow the steps below and later find a seed file inside the
repository, treat it as compromised and rotate.

## What the key protects

- A signed manifest is verified **before** it is parsed: Ed25519 over the exact
  manifest bytes, then byte length + SHA-256 per artifact, then channel and
  `minimum_from` floors.
- With no pinned key the official channel refuses to install anything. That is
  the correct behaviour, and it is what this procedure fixes.
- The trust root is *not* authentication of the reports: report publisher
  signing is a separate envelope with its own key (see `docs/REPORTS.md`).
  **Use a different key for publishing reports than for update signing**, so
  that compromising one does not compromise the other.

## 1. Generate the key offline

Run this on a machine that is not your daily driver, with no network, and with
the output written to removable media you will keep offline. DeviceLab's own
generator draws its seed from the operating-system CSPRNG, writes it once with
mode `0600`, and refuses to overwrite an existing file:

```bash
devicelab update keygen --out /path/on/removable/media/release.seed
```

The command prints **only** the public key and its fingerprint, never the seed.
An equivalent OpenSSL path, if you prefer not to run DeviceLab on the offline
machine:

```bash
openssl genpkey -algorithm ed25519 -out release.seed.pem
openssl pkey -in release.seed.pem -pubout -out release.pub.pem
```

Verify the seed file's permissions before you move it, and confirm nothing was
copied anywhere else:

```bash
ls -l /path/on/removable/media/release.seed   # must be -rw------- (0600)
```

The key id is the first 16 hex characters of the SHA-256 of the public key.
Record it: you will need it to confirm the pinned key later.

## 2. Back up the seed, twice, offline

- Two copies on separate removable media, in separate physical locations.
- Neither copy ever touches a network-enabled machine, a phone, or a password
  manager's cloud sync.
- Write down, on paper: the key id, the creation date, and where each copy is.
  A paper note holding a fingerprint is not a secret; a paper note holding the
  seed is, and should be stored with the media.

If both copies are lost, the honest outcome is a new key id and a new
`key_id` in `trust.json`, with the old manifests still refused. That is why the
key id is part of the signed trust root rather than only the public half.

## 3. Pin the public half in the repository

Edit `crates/update-engine/keys/trust.json` and set `public_key` to the hex
public key the generator printed. Keep the schema and key id, and replace the
`notes` field so it records the date and the fact that the channel is now
pinned. A test in `crates/update-engine` asserts that the embedded trust root
stays `null` until it is deliberately changed — that test will fail the moment
you edit this file, which is the intended signal that the change is real and
not accidental.

```json
{
  "schema": 1,
  "key_id": "devicelab-official-2026",
  "public_key": "<the 64-hex-character public key>",
  "notes": "Official channel pinned by the owner on <date>; key id <fingerprint>."
}
```

Commit this change on its own, with a conventional-commit message such as
`feat(security): pin the official update key`. Do not commit the seed, the
private key, or any intermediate file.

Confirm the binary agrees with the file:

```bash
devicelab update trust
```

## 4. Provide the signing secret to CI, never to the repository

`release.yml` fails closed unless `RELEASE_SIGNING_KEY` is present. Set it as a
**repository or environment secret**, scoped as tightly as the GitHub
permissions model allows:

- Repository → Settings → Secrets and variables → Actions →
  `New repository secret`, named `RELEASE_SIGNING_KEY`, value the **seed hex**
  (or the seed file's contents, matching what `update sign` expects).
- Prefer a **GitHub Environment** (for example `release`) with required
  reviewers, so a run cannot publish without a human approval.
- Keep the workflow token's permissions minimal (`contents: read` plus the
  narrow write the release step needs). The existing workflow already runs
  `workflow_dispatch`-only, which keeps untrusted pull-request code away from
  secrets — do not change that to `pull_request_target`.

A secret that has been printed in a workflow log, echoed in a PR comment, or
pasted into an issue is compromised. Rotate it.

## 5. Rotation and revocation

The scheme has no online revocation today. The plan, and its honest limits:

| Event | Action |
|---|---|
| Routine rotation, e.g. annually | Generate a new key, pin the new public half, sign new manifests with the new key id. Keep the old key pinned so existing releases still verify, or publish a migration notice. |
| Suspected compromise | Generate a new key **offline**, pin it, publish a signed manifest under the new key id with a higher version, and revoke the old key id from `trust.json`. Until that manifest is published, the old channel is still trusted — that window is the scheme's real weakness, and it is documented in `docs/UPDATE_SYSTEM.md` rather than hidden. |
| Key lost | New key id, new pinned public half, old manifests stay refused. |

Rotation is not exercised by any test in this repository. That is stated, not
implied.

## 6. Publish a release, only after every gate passes

```bash
# 1. version consistency is checked by the workflow
# 2. release binaries built
# 3. packages built (.tar.gz, .deb, .rpm), SBOM + checksums
# 4. signed manifest generated with RELEASE_SIGNING_KEY
# 5. signature and artifact hashes verified
# 6. artifacts uploaded for review
# 7. publish the GitHub Release — this step is a human decision
```

Do not publish an unsigned artifact as a verified signed release, and do not
attach artifacts to a release while any critical gate is red. If the signing
job cannot run, the release does not happen: that is the fail-closed behaviour
the design intends.

## Checklist before you start

- [ ] Removable media ready, offline machine ready, network disabled.
- [ ] No seed or private key has ever been in this repository (`git log -S` for
      the old fingerprint is a reasonable check after rotation).
- [ ] The public key in `trust.json` matches the fingerprint printed by
      `keygen`, confirmed with `devicelab update trust`.
- [ ] `RELEASE_SIGNING_KEY` is set as a secret in a protected environment with
      required reviewers, and never appears in a log.
- [ ] Two offline backups of the seed exist in separate locations, recorded on
      paper with the key id and date.
- [ ] A different key is used for report publisher signing.
- [ ] `docs/KNOWN-LIMITATIONS.md` and `docs/STATUS.md` are updated to say the
      key is pinned, on the date it happened.