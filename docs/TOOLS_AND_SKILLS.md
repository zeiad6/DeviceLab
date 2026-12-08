# Tools and skills

The 0.3.0 work was run as one repository effort with a coordinator and seven
specialist workstreams. The workstreams are organizational: each one owns a
surface, a set of commands and the evidence that proves its claim. The evidence
column is the part that can be checked; no workstream is credited for reading
code alone.

## Coordinator

Owns scope, sequencing, the verification gate and the final report.

- Keeps the "no fake PASS" rule: a platform or locale is only claimed when a
  real command produced the result.
- Runs the gate after each change: `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets --locked -- -D warnings`,
  `cargo test --workspace --locked`.
- Refuses to publish outside the workspace. No repository was created, no
  visibility changed, no artifact uploaded from `/tmp`.
- Decides what is deferred and records it in
  [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md) instead of silently dropping it.

## 1. Repository audit and architecture

**Question:** what is real, what is a claim, and what breaks first?

- Read the crate graph, `Cargo.toml`, CI workflows and the 0.2.0 documentation.
- Reproduced the gaps: verify-only updates, unpinned model manifest, adapters
  that were enum values, unsigned release workflow, secret scan that skipped.
- Recorded findings in [audit/FULL_REPOSITORY_AUDIT.md](audit/FULL_REPOSITORY_AUDIT.md)
  with severity and resolution.

**Tools:** `cargo metadata`, `rg`, `git log`, `git diff`, `sqlite3` for the
error-memory check, `cargo tree` for dependency questions.

## 2. Diagnostics, evidence and reports

**Question:** does a verdict survive a hostile reader?

- Evidence chain: SHA-256 per record plus the previous hash; `verify`
  recomputes the report fingerprint and every payload hash.
- Scoring: health, coverage and confidence are separate; a critical FAIL caps
  the grade at 59, a critical WARNING at 79; coverage below 50% is provisional.
- Reports: JSON, HTML (RTL + QR), CSV, PDF (native, Chromium for shaped
  scripts) and XLSX with five sheets.

**Tools:** `cargo test -p devicelab-evidence-engine -p devicelab-scoring-engine
-p devicelab-reporting-engine`, a real simulated run, `devicelab verify`.

## 3. Platform adapters

**Question:** can a second and third OS be supported without pretending they
were tested on hardware?

- Added a shared HAL `exec` module: argv-only `CommandSpec`, timeout, 4 MiB
  output cap, fixture runner for tests.
- Windows provider reads fixed PowerShell/CIM queries, parses JSON, reports
  unsupported sensors as `NOT_AVAILABLE`.
- macOS provider reads `system_profiler`, `sysctl`, `pmset` and `ioreg`, with
  unit conversions handled explicitly (mAh→mWh at the reported mV,
  tenths-Kelvin, no invented manufacturer).
- Both are classified `IMPLEMENTED_NOT_VERIFIED`; no installer ships.

**Tools:** 18 Windows fixture tests, 15 macOS fixture tests, `cargo check`
locally; Windows/macOS compile checks in CI.

## 4. Instrument console and brand

**Question:** does it look like a lab instrument rather than a generic AI
dashboard, and does it still tell the truth when the database is empty?

- Seven hash-routed views, an interactive topology map, a detail drawer,
  i18n with RTL, light/dark themes, reduced-motion handling, print styles and a
  focus trap.
- Empty states say "no runs" instead of drawing a fake gauge.
- Brand kit generated from one geometry: `scripts/brand/build-brand-assets.py`,
  outlines only, mark-drift guard, `assets/branding/`, `docs/BRAND_GUIDELINES.md`.
- Screenshots are real captures of the served page against a four-run database,
  taken with Chromium and forced reduced motion by `scripts/capture-ui.sh`.

**Tools:** Chromium headless (`--headless=new`, `--force-prefers-reduced-motion`,
`--run-all-compositor-stages-before-draw`), FontTools, Pillow, `rsvg-convert`,
`fc-list`, contrast calculations from tokens.

## 5. AI and the local runtime

**Question:** can the explanation layer work offline without inventing facts?

- Closed evidence package, schema 1 narrative, id allow-lists, percentage
  allow-list, repair verdict equality, banned phrases on failure, deterministic
  fallback.
- Manifest schema 2 with two real pinned GGUF files; licence gate for the
  non-Apache entry.
- `crates/downloader` with `.part` resume and full-file hash; `ai pull` and
  `ai serve`; `llama-server` supervised on loopback with `/health` and a log
  tail on failure.
- Prompt bounded to five sections and 900 words; timeout raised to 900 s for
  CPU inference; transport errors carry their cause chain.

**Tools:** a real 1.0 GiB download (resumed from 84.6 MiB, hash matched), a real
`llama-server` v8681, `curl /health`, `ai compose` against a real report.

## 6. Release engineering and supply chain

**Question:** is there a path from source to a signed artifact, and does it
fail closed when the key is absent?

- `scripts/package/package-linux.sh`: tar.gz, deb, rpm, CycloneDX SBOM and
  `SHA256SUMS` from the real binary.
- `scripts/package/make-release-manifest.py`: hashes the artifacts that will be
  published; refuses non-HTTPS URLs, mismatched versions and duplicates.
- `devicelab update download/install/rollback/history`, archive guards and an
  atomic `install.json`.
- `devicelab update keygen` and `update sign`; release workflow signs with `RELEASE_SIGNING_KEY`,
  verifies the signature, writes the public key and removes the key file.
- CI: Linux validate, Windows/macOS compile check, package + SBOM job,
  dependency/licence audit, secret scan that actually scans. All GitHub Action
  references are pinned by full commit SHA, Syft is pinned to v1.57.2, and the
  workflow token is read-only.

**Tools:** `dpkg-deb`, `rpmbuild`, `syft`, `sha256sum`, `fakeroot`,
`mksquashfs`, `cargo deny`, `cargo audit`, GitHub Actions.

## 7. Documentation and traceability

**Question:** can a reader tell what is done, what is not, and how to check?

- `docs/REQUIREMENTS_TRACEABILITY.md` maps every requirement to a status and
  an evidence command.
- `docs/release/FINAL_IMPLEMENTATION_REPORT.md` is the release verdict.
- `docs/STATUS.md`, `docs/KNOWN-LIMITATIONS.md`, `docs/UPDATE_SYSTEM.md`,
  `docs/PACKAGING.md` and `docs/ai/AI_ARCHITECTURE.md` are written against the
  0.3.0 tree, not carried over from 0.2.0.
- `scripts/check-docs.py` runs in CI and checks links and the screenshot
  inventory.
- README is English-first with a separate Arabic README; both use real
  screenshots.

**Tools:** `scripts/check-docs.py`, `rg` for stale claims, `git diff` review.

## Rules that applied to every workstream

- **No invented value.** If a number was not produced by a command in this
  repository, it is not in a document.
- **Unsupported is not zero.** A sensor that cannot be read is
  `NOT_AVAILABLE` with the reason, never `0 errors` or a PASS.
- **Not verified is not supported.** Fixture tests prove a parser; they do not
  prove a platform. The label says which one it is.
- **Secrets stay out.** No key was committed; the throwaway signing key used
  for the local proof was deleted.
- **Fail closed.** A missing release key stops the official channel and the
  release workflow, with an explanation and an owner procedure.
