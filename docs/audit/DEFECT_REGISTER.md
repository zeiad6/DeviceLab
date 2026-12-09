# Defect register

This register records defects investigated during this audit, including what was reproduced, what was corrected, and what remains open. Existing documented limitations are not silently relabelled as defects. Severity uses `CRITICAL`, `HIGH`, `MEDIUM`, `LOW`, `TECHNICAL_DEBT`. Verification status is explicit.

## Fixed findings

| ID | Severity | Component / file | Reproduction | Root cause | Correction | Tests | Verification evidence |
|---|---|---|---|---|---|---|---|
| `AUD-001` | LOW | `adapters/linux/src/lib.rs`, `parse_asound_cards` documentation | Run `cargo doc --workspace --no-deps --locked`. Baseline emits `unresolved link to must_use` at line 889. | A `#[must_use]` attribute was accidentally appended to the doc comment as `.#[must_use]`, leaving no attribute on the function and making rustdoc interpret `must_use` as an intra-doc link. | Separate the doc comment and put `#[must_use]` on the `pub fn`. No runtime behavior changed. | Existing `asound_cards_are_parsed` test; `cargo test --workspace --locked`; `cargo doc`. | `cargo doc --workspace --no-deps --locked` exits 0 with no warning; full tests required for final verification. |
| `AUD-002` | MEDIUM | `.github/workflows/ci.yml`, package verification | On GitHub Actions, `Verify packages` failed on `dpkg-deb -c ... | grep -q`. | With `pipefail`, `grep -q` exits after a match and can close producer output early; producer receives `SIGPIPE`. | Replace `grep -q` with `grep ... >/dev/null`, reading all input; keep checksums, SBOM and all package checks. This change was already on `main` at starting commit `9018fe8`. | Remote `Linux packages and SBOM`; local package listing checks. | Main `CI` run `48140764495`, `Linux packages and SBOM`, `Verify packages`, success. |

### Additional verified console, security, CSV and rendering defects corrected

| ID | Severity | Component | Reproduction / verification | Root cause | Correction | Regression evidence |
|---|---|---|---|---|---|---|
| `AUD-003` | MEDIUM | `app.js`, rendering | Click Refresh/Retry; Benchmarks produced duplicate listeners + renders. | `[data-view]` navigation captured `data-action`; duplicate refresh listeners. | Ignore `data-action` for navigation; single retry/refresh; Benchmarks shares one refresh. | Playwright one `/api/summary` + one `/api/benchmarks`; full tests. |
| `AUD-004` | MEDIUM | Skip link | Activate on Diagnostic; route resets Overview. | `href="#view"` collided with hash router. | Prevent default; focus `main`; leave hash/view unchanged; localize. | Playwright unchanged hash + `document.activeElement===main`. |
| `AUD-005` | HIGH | Keyboard focus | Render replaced active DOM; search caret moved to end; rail focus lost. | Whole `main` + rail re-render without snapshot. | Shared focus snapshot/restore; rail restore; clamp selection; preserve value/caret. | Playwright keyboard/component/search checks. |
| `AUD-006` | HIGH | Async rendering | Slow old run/report/locale responses overwrite newer selection. | No request sequencing/current-selection checks after await; shared mutations. | Render token + diagnostic/report request checks; check selected ID; stale returns; locale request sequence; guarded Overview mutation. | Source test + render-token checks; final full tests. |
| `AUD-007` | MEDIUM | i18n / labels | Wrong Duration key = Estimated; Arabic query only English; wrong About keys; stale `ov-absent`. | Reused translation keys; incomplete filters. | `ov-duration`, correct `ov-product`,`ov-api`,`ov-developer`,`ov-licence`; Arabic key + `name_ar` + localized component matching; clear-filter; corrections. EN/AR keys added. | i18n full set; Playwright Arabic query. |
| `AUD-008` | MEDIUM | Semantics / RTL | `role=button` rows hid table; no `<bdi>`; unsafe class tokens; RTL tracking; broken `:root` + select mirror. | Incomplete rendered semantics + CSS. | Real result `<button>`, `scope`, captions; `<bdi>`; `safeClassToken`; logical + `[dir=rtl]`; full-hash content; `inert`. | Axe scans all seven views dark/light/Arabic; keyboard drawer; RTL widths. |
| `AUD-009` | MEDIUM | Modal / reduced motion / print | Background focus; duplicate `.channel`; smooth scroll under reduced motion; clipped print. | Incomplete drawer isolation + print/motion rules. | Document keydown, `inert`, restoration; native `.channel`; reduced check; print rules. | Playwright `inert`, Escape, restore; source + responsive checks. |
| `AUD-010` | MEDIUM | `Languages` / boot | Header-only failed/empty; swallowed errors; Retry unbound; duplicate listeners. | `loadLocaleIndex` returned nothing; boot bypassed `bindView`; repeated event registration. | Boolean + preserved error; explicit empty/error; `renderBootError` + retry; guard `chrome/router/locale`; `renderLanguages` state. | Source + Languages tests; boot retry checks pending final. |
| `AUD-011` | HIGH | API Host / Origin | Attacker `Host`, evil `Origin`, invalid origin accepted. | Only socket bind checked; no request Host/Origin validation. | Exact loopback `Host` + bound-address allowlist; same-origin checks when `Origin` present; `403`. | Unit allowlist tests; live `curl` valid `200`, bad Host `403`, bad Origin `403`. |
| `AUD-012` | HIGH | CSV | `=`, `+`, `-`, `@`, tab/CR + whitespace formula injection. | CSV quoting only, no formula neutralization. | Prefix `'` for dangerous triggers; preserve ordinary numeric negatives; retain CSV quoting. | Unit payloads + `=1,2`; full tests. |
| `AUD-013` | LOW | Console contrast / `dl` / component name | Axe `color-contrast`, `dlitem`, `label-content-name-mismatch`. | `--faint`,`--muted`,`--copper` contrast; `dt`/`dd` without `dl`; visible vs accessible name. | Contrast-safe tokens; `<dl>`; result button background; accessible name includes visible short + full + status. | Axe zero violations tested states; one `incomplete` per page. |
| `AUD-014` | LOW | Screenshot capture / docs | Wrong `#runs`,`#catalogue`, etc.; stale UI audit. | Script + docs referenced old 0.2 routes/views. | Correct `#/...`, add Benchmarks + Diagnostic; recapture; rewrite current verified limitations. | 12 real PNGs at 1440×940; `scripts/check-docs`. |

## Pre-existing known limitations, not newly introduced

- No production update key / pinned public half; `trust.json` has `public_key: null`.
- Windows/macOS providers are fixture-tested only; no real hardware, native installers, or platform verification.
- Android/iOS, bootable environment, AppImage, static musl, container image, hosted updates, delta updates: not implemented.
- Plugin verification exists; plugin execution/sandbox is not implemented.
- Fuzzing targets, independent review, fuzzing, reference-hardware matrix, reproducibility of rebuilt Rust binary: not verified/not implemented.
- Linux sensor coverage remains partial (VRAM, refresh rate, NVMe error-log decoding, per-slot RAM, SMART permissions/device access, EDAC/block access, battery, display and other sources).
- SQLite is not encrypted; evidence/audit chains detect silent edits but not full rewrite; report fingerprint is integrity, not publisher authenticity.
- 16 locales have key coverage; only English and Arabic reviewed; 14 drafts await native review.
- Model prose quality is not benchmarked; AI is optional; local model weights/runtime are not bundled; no cloud-free claim removal because local-first defaults already exist.
- Console accessibility scans, screen-reader session, responsive screenshots, user studies remain incomplete; existing screenshots are real but limited.
- Full list: `docs/KNOWN-LIMITATIONS.md`; requirement status: `docs/REQUIREMENTS_TRACEABILITY.md`.
- One accepted unmaintained dependency: `chrono` (`RUSTSEC-2026-0543`); documented exception, not a claim of vulnerability.
