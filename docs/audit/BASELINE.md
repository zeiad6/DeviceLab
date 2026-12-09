# Baseline verification

Starting commit: `9018fe8b6411ba9ce501c8373d96e7248574ecf7`
Starting branch: `main`, verified against `origin/main`
Working branch: `engineering/devicelab-complete-audit`
Snapshot date: 2026-12-08
Repository version: **0.3.0** (no version change requested or made)
Host: aarch64 Ubuntu 26.04 PRoot container; Rust 1.99.1; Chromium headless available in repository evidence; no production hardware or separate operating-system hosts.

Only changes made after baseline are listed separately in [DEFECT_REGISTER.md](DEFECT_REGISTER.md). Pre-existing changes were not present; `git status --porcelain` was empty on `main`.

## Baseline commands and actual results

| Command | Result |
|---|---|
| `git fetch origin main && git pull --ff-only origin main` | `main` up to date at `9018fe8`. |
| `cargo metadata --locked --format-version 1` | Exit 0; 21 workspace members; output saved outside the repository. |
| `cargo fmt --all -- --check` | Exit 0. |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Exit 0. |
| `cargo test --workspace --locked` | Exit 0; **311 passed, 0 failed, 0 ignored** across 22 test binaries; 21 doc-test targets with 0 tests. |
| `cargo build --workspace --locked` | Exit 0. |
| `cargo doc --workspace --no-deps --locked` | Exit 0; **one `rustdoc::broken_intra_doc_links` warning** at `adapters/linux/src/lib.rs:889`. Corrected after baseline. |
| `python3 scripts/check-docs.py` | Exit 0; 31 docs, relative links and screenshot inventory validated. |
| `cargo build --release --locked -p devicelab-cli --bin devicelab` | Exit 0. |
| `scripts/package/package-linux.sh --out /tmp/opencode/devicelab-baseline/dist` | Exit 0; `.tar.gz`, `.deb`, `.rpm`, CycloneDX SBOM, `SHA256SUMS`. `AppImage skipped: appimagetool is not installed`. |

## GitHub baseline on `9018fe8`

- `CI`: **success** — https://github.com/zeiad6/DeviceLab/actions/runs/48140764495
- `Security`: **success** — https://github.com/zeiad6/DeviceLab/actions/runs/48140764218
- `Docs`: **success** — https://github.com/zeiad6/DeviceLab/actions/runs/48140764050
- `AI`: **success** — https://github.com/zeiad6/DeviceLab/actions/runs/48140764604
- GitHub reports non-blocking **Node.js 20 deprecation** annotations for pinned actions; this was observed, not rewritten or hidden.

## Release and repository state

- No tags or GitHub Releases returned by `git tag` / `gh release list`.
- Open pull request #2 is a Dependabot GitHub Actions update; it was not modified.
- `docs/STATUS.md`, `docs/KNOWN-LIMITATIONS.md`, `docs/REQUIREMENTS_TRACEABILITY.md`, `docs/release/FINAL_IMPLEMENTATION_REPORT.md`, and `docs/audit/FULL_REPOSITORY_AUDIT.md` contain earlier verified evidence; they were read before changes.
- `appimagetool`, `actionlint`, `cargo-deny`, `cargo-fuzz`, and `trufflehog` are not installed locally; their CI equivalents or previously recorded evidence is not treated as a new local run.
- Packaging baseline tested a fixed binary, not a rebuild-and-compare.
- Real Windows, macOS, Android, iOS, boot, production-key, reference-hardware, independent-review and public-release verification remains unavailable.

## Skills discovered for this mission

Used `@find-skills`, `@rust-best-practices`, `@error-memory`, and the specialist agent `code-reviewer`, `security`, and `frontend`. `@find-skills` queries covered Rust, GitHub Actions hardening, accessibility, fuzzing, supply chain, local inference, release engineering, documentation, UI, and platform engineering. No unknown skill was installed; verified ecosystem options, where found, are recommendations only unless explicitly selected.

## Unexecuted checks

- Fuzz smoke tests: no `cargo-fuzz` target exists and no `cargo-fuzz` binary was available.
- Full rebuilt-binary reproducibility: packaging reproducibility for a fixed binary was recorded in existing evidence, not re-proved here.
- Real hardware, native Windows/macOS, Android/iOS, bootable environment, production signing, independent security review, and release publication.
- `cargo test --all-features` was not substituted for the requested `cargo test --workspace --locked`; no workspace feature matrix was requested.
