# UI audit

Scope: the embedded operator console served by `devicelab serve`
(`crates/api-server/ui/index.html`, one self-contained file). This is an
internal audit with rendered evidence, not a third-party accessibility
certification.

## What the console is

A read-only dashboard over a local SQLite database. It has five views —
Dashboard (internals: `overview`), Reports, Diagnostic centre, Language and
About — a dark/light theme switch, and a language selector. Data comes from
eight JSON endpoints; the UI never writes to the database and never leaves the
machine.

The visual direction is a glassmorphic "technical laboratory": layered
translucent cards over a soft gradient, a teal accent, monospace identifiers,
and restrained motion. The reference was the glassy-dashboard pattern on
21st.dev; the layout, tokens and content are original to DeviceLab.

## Screens captured

Real captures from the running server, 1440×940, `deviceScaleFactor` 1. The
capture script forces `--force-prefers-reduced-motion` and
`--run-all-compositor-stages-before-draw`; without the second flag headless
Chromium catches the entrance animation at partial opacity and the screenshot
misrepresents the UI.

| File | View | Theme / locale |
|---|---|---|
| `dashboard-dark.png` | Dashboard | dark / en |
| `dashboard-light.png` | Dashboard | light / en |
| `dashboard-arabic.png` | Dashboard | dark / ar (RTL) |
| `dashboard-french.png` | Dashboard | light / fr |
| `dashboard-japanese.png` | Dashboard | dark / ja |
| `reports-dark.png` | Reports | dark / en |
| `catalogue-dark.png` | Diagnostic centre | dark / en |
| `catalogue-arabic.png` | Diagnostic centre | dark / ar (RTL) |
| `languages-dark.png` | Language | dark / en |
| `about-dark.png` | About | dark / en |

## Colour contrast

Computed with the WCAG 2.x relative-luminance formula against the page
background each token is used on. Normal text needs 4.5:1; large text and
non-text UI need 3:1.

| Token | Dark theme | Light theme |
|---|---|---|
| `--ink` on `--bg` | 17.28:1 | 15.74:1 |
| `--muted` on `--bg` | 9.45:1 | 7.14:1 |
| `--faint` on `--bg` | 6.26:1 | 5.02:1 |
| `--accent` on `--bg` (links) | 13.15:1 | 4.86:1 |
| `--accent-ink` on `--accent` (primary button) | 11.22:1 | 5.29:1 |
| `--amber` on `--bg` (warnings) | 12.53:1 | 4.55:1 |
| `--red` on `--bg` | 9.55:1 | 5.77:1 |
| `--green` on `--bg` | 12.35:1 | 4.79:1 |

The light accent was `#0d7c70` in the first pass and measured **4.48:1** on
`#eef1f4` — a real AA failure for link text, found during this audit. It is now
`#0c766a` (4.86:1 on the page background, 5.21:1 on the raised background).
The screenshots in this repository were re-captured after the change.

Amber at 4.55:1 passes but with little headroom. If the light background is
ever lightened, re-measure it.

## Localisation and RTL

- 16 locales in the selector, with native names and direction metadata from the
  API. All 16 carry the full 180-key set; English and Arabic are marked
  reviewed and the other 14 as draft until a native speaker signs off.
- Arabic switches `dir="rtl"` and `lang="ar"`; the layout mirrors because it
  uses logical properties (`inset-inline-start`, `margin-inline-start`,
  `border-start-start-radius`). Uppercase tracking is disabled in RTL, where it
  looks like broken spacing.
- Numeric and date output is wrapped in `<bdi>` so a value cannot reorder the
  surrounding sentence in RTL.
- Table headers, navigation, view subtitles, report labels and the language
  and theme controls are localised. Hardware identifiers and format names stay
  in English by design.

## Keyboard and semantics

| Check | State |
|---|---|
| Visible focus ring on every interactive element | `:focus-visible` 2 px accent, 2 px offset |
| Navigation exposes the current page | `aria-current="page"` updated on view change |
| Theme button announces its action | `aria-label` states the theme it switches to |
| Toasts are announced | `role="alert"` |
| Decorative icons hidden from assistive tech | `aria-hidden="true"` on marks, sparks, check glyph |
| Primary navigation labelled | `aria-label="Primary"` |
| Language selector labelled | `aria-label="Language"` |
| Reduced motion respected | all transitions disabled under `prefers-reduced-motion: reduce`, including the entrance animation |
| Content reflows | breakpoints at 1080 px and 860 px; the sidebar becomes a horizontal bar |
| No motion-only meaning | status is carried by text and colour, not animation |

## What was not verified

- **No screen-reader session.** NVDA, JAWS or VoiceOver was not run on this
  host. The ARIA above is a review, not a listening test.
- **No automated axe/Lighthouse run.** Contrast was computed from the actual
  tokens; structure was reviewed by hand.
- **No interaction automation.** Screenshots prove rendering of static views,
  not keyboard traversal or live updates. Clicking through was manual.
- **No user testing.** No operator used the console and reported confusion or
  delay.
- **One viewport.** 1440×940 captures; the 1080/860 breakpoints were not
  captured. Mobile use is not a target for this console.
- **Partial locales.** 13 languages show English for 71.0% of strings; the
  Language view states coverage, and the interface does not pretend otherwise.

## Known design trade-offs

- Glass effects use `backdrop-filter`; on very low-end GPUs this can cost
  frames. The reduced-motion and static-gradient fallbacks keep the page usable.
- The sidebar is fixed at 252 px. It is not collapsible; at narrow widths it
  moves to a horizontal strip rather than becoming a drawer.
- The console is read-only and has no authentication, so it binds to loopback
  only. Exposing it on a LAN would require an auth layer that does not exist.
- The console is three embedded files (`index.html`, `app.css`, `app.js`)
  spliced in with `include_str!`. That keeps the binary self-contained and
  avoids a bundler, at the cost of file-level modularity and a rebuild whenever
  an asset changes. Because the CSS and JS are external files, the CSP needs no
  `'unsafe-inline'` exemption for them; stored report HTML is served under a
  separate `sandbox` policy.
