# DeviceLab brand guidelines

DeviceLab is presented as a laboratory instrument, not a software dashboard.
The identity is built from flat graphite or paper surfaces, hairline rules,
engraved mono lettering and one copper signal colour. Nothing glows, nothing
floats, and no value is decorative: every printed number in a product screen is
a real reading.

These rules cover the marks, palette, typography and files in
`assets/branding/`. The product name is always set in Latin as **DeviceLab**;
there is no Arabic logotype, and Arabic interface copy keeps the Latin name as
`ar.ftl` already does.

## 1. Mark

The mark is two bracket strokes (`D` and `L`) over a three-line graticule,
enclosed in a hairline frame. It reads as a calibration plate at 32 px and as a
technical drawing at 1024 px.

| File | Use |
|---|---|
| `mark.svg` | Console header and documents on dark surfaces |
| `mark-light.svg` | Documents and slides on paper surfaces |
| `mark-mono.svg` | One-colour print, stamps, engraving (`currentColor`) |
| `favicon.svg` | Browser tab; letters only, because the frame turns to noise below 24 px |
| `app-icon.svg` | Source for application icons (framed mark on the dark tile) |

The mark is drawn on a 32 × 32 grid. Do not redraw, re-weight or re-space it.
The build script fails if `mark.svg` no longer matches the geometry used by the
lockups.

## 2. Lockups

| File | Use |
|---|---|
| `logo-horizontal-dark.svg` | Dark backgrounds, ≥ 140 px wide on screen |
| `logo-horizontal-light.svg` | Paper backgrounds, ≥ 140 px wide on screen |
| `logo-stacked-dark.svg` | Square or narrow placements on dark, ≥ 90 px wide |
| `logo-stacked-light.svg` | Square or narrow placements on paper, ≥ 90 px wide |
| `og-image.svg` / `.png` / `.webp` | 1200 × 630 link previews and repository social image |

The wordmark is IBM Plex Mono Bold set in outlines with 0.14 em tracking
(horizontal) and 0.16 em (stacked). The descriptor is *Hardware diagnostics ·
Evidence first*. `ZEIDEXSOFT` is the maker's mark and is part of every lockup;
it may not be separated from the DeviceLab name.

**Clear space.** Keep at least half the mark height clear on every side of a
lockup. In the horizontal lockup the mark, rule and wordmark already include
this spacing.

**Minimum sizes.** Mark: 16 px on screen, 8 mm in print. Horizontal lockup:
140 px or 35 mm. Stacked lockup: 90 px or 25 mm. Below these sizes use the mark
alone.

## 3. Colour

The console tokens and the brand palette are the same values.

| Token | Dark | Light | Role |
|---|---|---|---|
| Background | `#0b0d0c` | `#edeae2` | Page ground |
| Panel | `#121615` | `#f6f3ec` | Raised plate |
| Ink | `#e9e4d8` | `#171a18` | Primary text |
| Muted | `#8b9087` | `#616862` | Secondary text |
| Faint | `#5f665e` | `#8b918a` | Non-text decoration only |
| Rule | `#242927` | `#cfc9bc` | Hairlines |
| Rule strong | `#333a36` | `#b6afa0` | Frame and section rules |
| Copper | `#d97d3f` | `#a8501f` | Signal: mark, accents, state of interest |
| Frame (mark) | `#6f766e` | `#b6afa0` | Mark enclosure |
| Ticks (mark) | `#8b9087` | `#6e756d` | Graticule |

Contrast, measured with WCAG 2.x relative luminance:

| Pair | Ratio | Verdict |
|---|---|---|
| Ink on dark background | 15.37:1 | AAA |
| Muted on dark background | 5.98:1 | AA |
| Copper on dark background | 6.46:1 | AA |
| Copper on dark panel | 6.04:1 | AA |
| Ink on paper | 14.59:1 | AAA |
| Muted on paper | 4.77:1 | AA |
| Copper on paper | 4.56:1 | AA |
| Faint on paper | 2.68:1 | Decoration only; never text |

Status colours belong to the product, not the brand: `#82c39a` pass,
`#d9ac51` warning, `#d96a60` fail, `#6f8085` idle, `#8fa9b6` informational
(dark theme), with the darker equivalents in the light theme.

## 4. Typography

**Brand and data.** IBM Plex Mono (SIL Open Font License) for the wordmark,
plate labels, command lines and numeric readouts. The generated SVGs contain
outlines, so no font is required to render them. When typesetting new brand
material, use IBM Plex Mono Medium or SemiBold; do not substitute a geometric
sans.

**Product UI.** Inter for interface text, IBM Plex Mono for readouts, and Noto
Sans Arabic for Arabic. Tabular numerals are mandatory for any column of
measurements.

**Rules.** Uppercase labels carry 0.16–0.32 em tracking. Body copy is never
uppercase. No gradient text, no outlined text, no drop shadows on type.

## 5. Imagery and layout

- Surfaces are flat. Hairlines are 1 px at 1× and stay hairlines at 2×.
- Corner ticks, rulers and graticules are functional decoration: they mark a
  measurement frame, and they never replace a real value.
- Screenshots used in documentation must come from a real run against the
  deterministic simulator or real hardware, with the status legend visible.
  Simulated runs are labelled as simulated.
- Do not place the mark over a photograph, a gradient or a busy screenshot. If
  a background is unavoidable, put the mark on a solid plate first.

## 6. Misuse

Do not:

- stretch, rotate, crop or recolour the mark, or change the copper to another
  hue;
- rebuild the wordmark in another typeface or reset it in mixed case
  (`Devicelab`, `DEVICE LAB`);
- place `logo-horizontal-dark` on mid-tone backgrounds where the ink falls
  below 4.5:1;
- use the mark as the icon of a modified build (see `TRADEMARKS.md`);
- add effects, bevels, glows or shadows to any lockup;
- separate `ZEIDEXSOFT` from the DeviceLab lockup in official material.

## 7. Icons and packaging

| File | Size | Use |
|---|---|---|
| `icon-16.png` … `icon-24.png` | 16, 24 | Simplified tab icon |
| `icon-32.png` … `icon-1024.png` | 32–1024 | Application icon, framed mark |
| `favicon.ico` | 16–256, 7 frames | Windows/browser fallback (mixed artwork) |
| `icon.icns` | 16–512 | macOS application bundle |
| `icon-512.png` | 512 | Linux `.desktop` icon and package metadata |

The `.ico` intentionally mixes the simplified 16/24 drawings with the framed
32–256 drawings; a single scaled bitmap is not legible at tab size.

## 8. Regenerating the assets

```bash
python3 scripts/brand/build-brand-assets.py
```

Requirements: IBM Plex Mono installed (or `DEVICELAB_FONT_DIR` set), Python
`fontTools` and `Pillow`, and `rsvg-convert`. The script converts all lettering
to outlines, renders every PNG from the SVG sources, builds the multi-frame
`.ico`, the `.icns` and the WebP preview, and refuses to run if `mark.svg`
drifted from the geometry used by the lockups. Review the rendered
`og-image.png` and one light/dark lockup after any change.

## 9. Legal

DeviceLab and ZeidexSoft are trademarks of ZeidexSoft. Apache-2.0 grants
copyright and patent rights, not trademark rights. Use of the marks is governed
by `TRADEMARKS.md`; attribution text is in `NOTICE` and `COPYRIGHT`.
