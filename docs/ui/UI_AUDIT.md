# UI audit — DeviceLab 0.3.0

Date: 2026-12-08
Scope: embedded operator console `crates/api-server/ui/{index.html,app.css,app.js}`, served by `axum`; actual rendered Chromium checks. This is an internal audit, not independent accessibility certification or user testing.

## What the console is

A read-only local dashboard over SQLite. It has **seven views**:

1. `#/overview` — inspection overview, component map, result ledger, findings, inventory
2. `#/diagnostic` — full diagnostic record, filters, evidence, reports, run selection
3. `#/reports` — stored run report renditions, SHA-256/fingerprint, verification path
4. `#/catalogue` — test catalogue, component grouping, filters
5. `#/benchmarks` — real stored benchmark records, no synthetic normalization
6. `#/languages` — 16-locale key coverage, draft/reviewed status, direction
7. `#/about` — build, capabilities, platforms, limits, attribution

Data comes from local API endpoints. The UI does not write to the database or upload data. Simulated inspections are explicitly labelled; screenshots below show rendered stored/simulated records, not real-hardware validation.

**Design:** measurement-instrument console; graphite/panel surfaces; copper signal; precision mono readouts; hairline rules; restrained motion. No generic AI dashboard, invented measurements, remote assets, inline script/style, or fabricated screenshots. Three embedded files are compiled into the binary with `include_str!`; no frontend framework or bundler.

## Screenshots

Freshly captured from the running server, **1440×940**, `deviceScaleFactor=1`, real Chromium, `prefers-reduced-motion: reduce`, current app. `scripts/capture-ui.sh` records the reproducible capture commands. PNG existence, byte size and dimensions checked. Visual pixel inspection was not available in this environment; generated images are not claimed as manually inspected or real-hardware evidence.

| File | View | Theme / locale |
|---|---|---|
| `dashboard-dark.png` | Overview | dark / en |
| `dashboard-light.png` | Overview | light / en |
| `diagnostic-dark.png` | Diagnostic | dark / en |
| `reports-dark.png` | Reports | dark / en |
| `catalogue-dark.png` | Catalogue | dark / en |
| `catalogue-arabic.png` | Catalogue | dark / ar RTL |
| `benchmarks-dark.png` | Benchmarks | dark / en |
| `languages-dark.png` | Languages | dark / en |
| `about-dark.png` | About | dark / en |
| `dashboard-arabic.png` | Overview | dark / ar RTL |
| `dashboard-french.png` | Overview | light / fr |
| `dashboard-japanese.png` | Overview | dark / ja |

Reproduce with a persistent local DB and reports directory, then:

```bash
CHROME=/usr/local/bin/chromium BASE=http://127.0.0.1:7717 \
  OUT=docs/assets/screenshots scripts/capture-ui.sh
```

## Accessibility checks actually run

- `node --check crates/api-server/ui/app.js`.
- Playwright keyboard checks: skip link focus + unchanged hash/view; result button Enter; drawer Escape + focus restoration; `inert` on `.shell`; result semantics; component keydown not doubled; duplicate render prevention; one request per refresh.
- Playwright **Arabic RTL** checks at 1440, 1080, 860, 480 px: `dir="rtl"`, no page-level horizontal overflow, no clipped page controls; narrow navigation is a horizontally scrollable strip; `scrollIntoViewIfNeeded` reaches remaining views. Arabic displayed-name query matching verified.
- Both **dark and light**; English, Arabic, French, Japanese rendering; no unhandled console/page errors in tested runs.
- `@axe-core/cli` **4.14.1**, `axe-core` rendered scans, all seven views in **dark + light + Arabic**, reduced-motion page loads. Current verification: **zero `violations`**; each page retains one `incomplete` `color-contrast` item requiring manual review. Re-run scans were used after contrast, semantic-table, component-name, and layout fixes.
- Print CSS inspection: hidden drawer/toast/skip; no clipped result scroll; static table headers; visible reveal; `break-inside`. Print PDF output, screen-reader sessions, Lighthouse, user testing, full mobile landscape, and complete contrast/color review remain unverified.
- Rust `cargo test --workspace --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo fmt --all -- --check`, `cargo doc`, and `scripts/check-docs.py` results are recorded in release evidence only when the commands actually ran.

### Confirmed defects fixed in this audit

- duplicate render/request paths, including triple Benchmarks refresh; single retry/refresh render
- broken skip link; localized label; current view/hash preserved; main focus
- render-time focus loss; shared focus snapshot/restore; `renderRail` focus preservation; search value/caret/selection preservation
- stale async Diagnostic/Reports/Overview responses; render tokens; per-run checks; no unconditional detail reset
- locale request ordering; reapply theme/static labels; correct Duration vs Estimated time; Arabic query matching; clear-filter empty state
- actual vs estimated duration key; correct About labels; `ov-absent` accuracy
- `<bdi>` mixed-direction rendering; safe class tokens; table `scope`, captions, result-row semantics; full-hash accessible content
- modal `inert`, document Escape/Tab, focus filtering/restoration, native button keydown duplication
- reduced-motion `scrollIntoView`
- print clipping/overlays; `Languages` error/empty/retry; boot error Retry and listener idempotence
- contrast failures; `dlitem`; `label-content-name-mismatch`

### Still documented limitations

- No NVDA/JAWS/VoiceOver session; no independent WCAG conformance claim.
- Axe `incomplete` contrast checks require manual rendered review; other inaccessible/unreviewed paths remain.
- Narrow mobile is checked but is not the primary console target; no complete mobile/tablet screenshot matrix or landscape print review.
- 16 locales have key coverage infrastructure; only English/Arabic reviewed; 14 drafts await native-speaker review. Added console keys have English + Arabic reviewed insertions; other locales rely on documented English fallback.
- No claim that freshly generated PDF reports were visually reviewed; console screenshots are not report-PDF screenshots.
- Console has no authentication, loopback only; no remote/LAN exposure.

## Semantic / RTL details

- Visible `:focus-visible`; current `aria-current="page"`; localized landmarks/labels; status symbols + text, not color alone.
- Result `<tr>` retains table semantics; actual test name is a `<button>` inside the test cell; no `role="button"` on rows; `<th scope="col">`, captions, `scope="row"` where rendered; hints not hover-only.
- `<bdi dir="ltr">` for technical values; `<bdi dir="auto">` for prose; mixed-direction number/identifier CSS isolation.
- `dir="rtl"` / `lang="ar"`; logical CSS; mirrored select arrow; RTL `letter-spacing: normal; text-transform: none`; no forced LTR on whole sentences.
- Full shortened hash alternatives are visible to assistive technology; paths and identifiers preserve content.
- Reduced motion disables CSS and explicit smooth scrolling.
- Stored HTML reports are served under separate `sandbox` CSP; console strict CSP has no `unsafe-inline`.
